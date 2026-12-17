"""Hydrogen integration SDK for Python.

An integration is a separate process that talks to the Hydrogen core over MQTT
(protocol: docs/protocol.md). This module handles the connection, last will,
re-announcing after reconnects and command acknowledgements.

    from hydrogen_sdk import Integration, Device, Entity

    h2 = Integration.from_env("my-plugs")

    @h2.on_command
    def handle(cmd):
        if cmd.service == "turn_on":
            h2.set_state(cmd.unique_id, "on")
            return  # returning normally acknowledges the command
        raise ValueError(f"unsupported service {cmd.service}")  # reported as a failure

    h2.announce(Device("plug-1", "Desk Plug"), [Entity("plug-1", "switch", "Desk Plug")])
    h2.set_state("plug-1", "off")
    h2.run_forever()

Actions are requests that aren't about one entity, such as "start pairing". Their
handler may return data for the caller:

    @h2.on_action
    def act(action):
        if action.action == "permit_join":
            return {"seconds": open_network(action.data.get("seconds", 60))}
        raise ValueError("unknown action")

Handlers run on the MQTT thread. For asyncio code, return the future from
``asyncio.run_coroutine_threadsafe(...)``; the reply is sent when it completes.
"""

from __future__ import annotations

import json
import os
import re
import threading
from dataclasses import asdict, dataclass, field
from typing import Any, Callable, Dict, List, Optional

import paho.mqtt.client as mqtt

__all__ = ["Integration", "Device", "Entity", "Command", "Action", "KINDS"]

KINDS = ("light", "switch", "sensor", "binary_sensor", "climate", "cover", "lock", "media_player", "camera")
_NAME = re.compile(r"^[a-z0-9_-]{1,64}$")


def _clean(d: dict) -> dict:
    return {k: v for k, v in d.items() if v is not None}


@dataclass
class Device:
    unique_id: str
    name: str
    manufacturer: Optional[str] = None
    model: Optional[str] = None
    sw_version: Optional[str] = None
    suggested_area: Optional[str] = None


@dataclass
class Entity:
    unique_id: str
    kind: str
    name: str
    object_id: Optional[str] = None
    icon: Optional[str] = None
    device_class: Optional[str] = None
    unit: Optional[str] = None
    capabilities: Optional[Dict[str, Any]] = None

    def __post_init__(self) -> None:
        if self.kind not in KINDS:
            raise ValueError(f"unknown kind {self.kind!r}; expected one of {KINDS}")
        if not self.unique_id or any(c in self.unique_id for c in "/+#"):
            raise ValueError(f"invalid unique_id {self.unique_id!r}")


@dataclass
class Command:
    id: int
    entity_id: str
    unique_id: str
    service: str
    data: Dict[str, Any] = field(default_factory=dict)


@dataclass
class Action:
    id: int
    action: str
    data: Dict[str, Any] = field(default_factory=dict)


class Integration:
    def __init__(self, name: str, host: str = "127.0.0.1", port: int = 1883,
                 username: Optional[str] = None, password: Optional[str] = None) -> None:
        if not _NAME.match(name):
            raise ValueError("integration name must match [a-z0-9_-]{1,64}")
        self.name = name
        self._host, self._port = host, port
        self._lock = threading.Lock()
        self._discovery: Dict[str, dict] = {}
        self._states: Dict[str, dict] = {}
        self._handler: Optional[Callable[[Command], Any]] = None
        self._action_handler: Optional[Callable[[Action], Any]] = None
        self._client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id=f"h2-{name}-{os.getpid()}")
        if username:
            self._client.username_pw_set(username, password)
        self._client.will_set(self._topic("status"), "offline", qos=1, retain=True)
        self._client.on_connect = self._on_connect
        self._client.on_message = self._on_message
        self._client.reconnect_delay_set(1, 30)

    @classmethod
    def from_env(cls, name: str) -> "Integration":
        """Read H2_MQTT_HOST/PORT/USER/PASSWORD (set by the core for supervised integrations)."""
        env = os.environ.get
        password = env("H2_MQTT_PASSWORD") or None
        user = env("H2_MQTT_USER") or ("hydrogen" if password else None)
        return cls(name, env("H2_MQTT_HOST") or "127.0.0.1", int(env("H2_MQTT_PORT") or 1883), user, password)

    # ---- connection ----

    def _topic(self, suffix: str) -> str:
        return f"h2/{self.name}/{suffix}"

    def _publish(self, suffix: str, payload: Any, retain: bool = True) -> None:
        body = payload if isinstance(payload, (str, bytes)) else json.dumps(payload)
        self._client.publish(self._topic(suffix), body, qos=1, retain=retain)

    def _on_connect(self, client, userdata, flags, reason_code, properties) -> None:
        if reason_code.is_failure:
            return
        client.subscribe(self._topic("command/+"), qos=1)
        client.subscribe(self._topic("action"), qos=1)
        with self._lock:
            discovery, states = dict(self._discovery), dict(self._states)
        for uid, payload in discovery.items():
            self._publish(f"discovery/{uid}", payload)
        for uid, payload in states.items():
            self._publish(f"state/{uid}", payload)
        self._publish("status", "online")

    def _on_message(self, client, userdata, msg) -> None:
        is_action = msg.topic == self._topic("action")
        try:
            raw = json.loads(msg.payload)
            if is_action:
                req: Any = Action(raw["id"], raw["action"], raw.get("data") or {})
            else:
                req = Command(raw["id"], raw["entity_id"], raw["unique_id"], raw["service"], raw.get("data") or {})
        except (ValueError, KeyError, TypeError):
            return
        handler = self._action_handler if is_action else self._handler
        if handler is None:
            self._reply(req.id, False, f"integration has no {'action' if is_action else 'command'} handler")
            return
        try:
            result = handler(req)
        except Exception as e:  # noqa: BLE001 - every failure is reported to the caller
            self._reply(req.id, False, str(e) or type(e).__name__)
            return
        self._finish(req.id, result)

    def _finish(self, req_id: int, result: Any) -> None:
        """Reply now, or once a returned future completes."""
        if hasattr(result, "add_done_callback"):
            def done(f: Any) -> None:
                try:
                    self._finish(req_id, f.result())
                except Exception as e:  # noqa: BLE001
                    self._reply(req_id, False, str(e) or type(e).__name__)
            result.add_done_callback(done)
            return
        self._reply(req_id, True, data=result)

    def _reply(self, cmd_id: int, ok: bool, error: Optional[str] = None, data: Any = None) -> None:
        self._publish("result", _clean({"id": cmd_id, "ok": ok, "error": error, "data": data}), retain=False)

    def connect(self) -> None:
        self._client.connect_async(self._host, self._port, keepalive=15)
        self._client.loop_start()

    def run_forever(self) -> None:
        """Connect (if needed) and block. Ctrl-C announces offline and exits."""
        if not self._client.is_connected():
            self._client.connect_async(self._host, self._port, keepalive=15)
        try:
            self._client.loop_forever(retry_first_connection=True)
        except KeyboardInterrupt:
            self.shutdown()

    def shutdown(self) -> None:
        self._publish("status", "offline")
        self._client.disconnect()
        self._client.loop_stop()

    # ---- API ----

    def on_command(self, fn: Callable[[Command], Any]) -> Callable[[Command], Any]:
        """Register the command handler. Return normally to acknowledge; raise to fail."""
        self._handler = fn
        return fn

    def on_action(self, fn: Callable[[Action], Any]) -> Callable[[Action], Any]:
        """Register the action handler. Its return value is sent back as result data."""
        self._action_handler = fn
        return fn

    def announce(self, device: Optional[Device], entities: List[Entity]) -> None:
        key = device.unique_id if device else f"_{entities[0].unique_id}"
        payload = {
            "device": _clean(asdict(device)) if device else None,
            "entities": [_clean(asdict(e)) for e in entities],
        }
        with self._lock:
            self._discovery[key] = payload
        self._publish(f"discovery/{key}", payload)

    def remove_device(self, device_uid: str) -> None:
        with self._lock:
            self._discovery.pop(device_uid, None)
        self._client.publish(self._topic(f"discovery/{device_uid}"), b"", qos=1, retain=True)

    def set_state(self, unique_id: str, value: Any, attributes: Optional[Dict[str, Any]] = None) -> None:
        """Report a state. Attributes merge into existing ones; None removes a key."""
        payload: Dict[str, Any] = {"state": value}
        if attributes is not None:
            payload["attributes"] = attributes
        with self._lock:
            cached = self._states.setdefault(unique_id, {"state": None, "attributes": {}})
            cached["state"] = value
            for k, v in (attributes or {}).items():
                if v is None:
                    cached["attributes"].pop(k, None)
                else:
                    cached["attributes"][k] = v
        self._publish(f"state/{unique_id}", payload)

    def event(self, unique_id: str, event: str, data: Optional[Dict[str, Any]] = None) -> None:
        """Fire a momentary event (button press, doorbell ring...)."""
        self._publish(f"event/{unique_id}", {"event": event, "data": data or {}}, retain=False)
