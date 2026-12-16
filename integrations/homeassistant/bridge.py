"""Bring the devices from an existing Home Assistant into Hydrogen.

Reads states over Home Assistant's REST API, keeps them in sync by polling, and
forwards Hydrogen commands as Home Assistant service calls. Rooms come from
Home Assistant areas, so devices land in the right room straight away.

Environment:
    HA_URL      e.g. http://192.168.1.10:8123
    HA_TOKEN    a long-lived access token (Home Assistant: Profile, Security)
    HA_ENTITIES optional comma-separated entity IDs or prefixes (light., sensor.kitchen_)
    HA_POLL     optional poll interval in seconds (default 2)
"""
from __future__ import annotations

import json
import logging
import os
import threading
import time
import urllib.error
import urllib.request
from typing import Any, Dict, List, Optional, Tuple

NAME = "homeassistant"
UNAVAILABLE = "unavailable"

# Home Assistant domain -> Hydrogen kind.
KINDS = {
    "light": "light",
    "switch": "switch",
    "input_boolean": "switch",
    "fan": "switch",
    "sensor": "sensor",
    "binary_sensor": "binary_sensor",
    "climate": "climate",
    "cover": "cover",
    "lock": "lock",
    "media_player": "media_player",
    "camera": "camera",
    "person": "binary_sensor",
}

# Sensors worth showing on a dashboard. Diagnostics (signal strength, uptime, ...) stay out.
SENSOR_CLASSES = {
    "temperature", "humidity", "power", "energy", "illuminance", "carbon_dioxide", "pm25", "pm10",
    "pressure", "battery", "aqi", "moisture", "gas", "volatile_organic_compounds", "water",
}

# Areas, devices and models in one request; the REST API has no registry endpoint.
REGISTRY_TEMPLATE = (
    "[{% for s in states %}"
    "{% set d = device_id(s.entity_id) %}"
    "{{ {'e': s.entity_id, 'area': area_name(s.entity_id), 'd': d,"
    " 'dn': (device_attr(d, 'name_by_user') or device_attr(d, 'name')) if d else none,"
    " 'mf': device_attr(d, 'manufacturer') if d else none,"
    " 'md': device_attr(d, 'model') if d else none,"
    " 'sw': device_attr(d, 'sw_version') if d else none} | tojson }}"
    "{% if not loop.last %},{% endif %}{% endfor %}]"
)


def wanted(entity_id: str, attrs: Dict[str, Any], include: List[str]) -> bool:
    domain = entity_id.split(".", 1)[0]
    if domain not in KINDS:
        return False
    if include:
        return any(entity_id == p or (p.endswith((".", "_")) and entity_id.startswith(p)) for p in include)
    if domain == "sensor":
        return attrs.get("device_class") in SENSOR_CLASSES
    return True


def _num(v: Any) -> Optional[float]:
    try:
        f = float(v)
    except (TypeError, ValueError):
        return None
    return f if f == f else None


def describe(entity_id: str, attrs: Dict[str, Any]) -> Dict[str, Any]:
    """The Hydrogen entity description for a Home Assistant entity."""
    domain = entity_id.split(".", 1)[0]
    kind = KINDS[domain]
    caps: Dict[str, Any] = {}
    device_class = attrs.get("device_class")
    if domain == "light":
        modes = set(attrs.get("supported_color_modes") or [])
        if modes - {"onoff"}:
            caps["brightness"] = True
        if "color_temp" in modes:
            lo = attrs.get("min_color_temp_kelvin") or 2000
            hi = attrs.get("max_color_temp_kelvin") or 6500
            caps["color_temp_k"] = [int(lo), int(hi)]
        if modes & {"hs", "xy", "rgb", "rgbw", "rgbww"}:
            caps["color"] = "hs"
    elif domain == "climate":
        caps["modes"] = [m for m in attrs.get("hvac_modes") or [] if m in ("off", "heat", "cool", "heat_cool", "auto", "dry", "fan_only")]
        for src, dst in (("min_temp", "min_temp"), ("max_temp", "max_temp"), ("target_temp_step", "step")):
            if _num(attrs.get(src)) is not None:
                caps[dst] = _num(attrs[src])
    elif domain == "cover":
        if int(attrs.get("supported_features") or 0) & 4:
            caps["position"] = True
    elif domain == "media_player":
        if attrs.get("volume_level") is not None:
            caps["volume"] = True
        if attrs.get("source_list"):
            caps["sources"] = list(attrs["source_list"])
    elif domain == "person":
        device_class = "presence"
    elif domain == "fan":
        device_class = "fan"
    return {
        "unique_id": entity_id,
        "kind": kind,
        "name": attrs.get("friendly_name") or entity_id,
        "device_class": device_class,
        "unit": attrs.get("unit_of_measurement"),
        "capabilities": caps or None,
    }


def translate(entity_id: str, state: str, attrs: Dict[str, Any]) -> Tuple[Any, Dict[str, Any]]:
    """Home Assistant state -> (Hydrogen value, attributes)."""
    domain = entity_id.split(".", 1)[0]
    if state == UNAVAILABLE:
        return UNAVAILABLE, {}
    if state == "unknown":
        return None if domain == "sensor" else "unknown", {}
    a: Dict[str, Any] = {}
    value: Any = state
    if domain == "light":
        if attrs.get("brightness") is not None:
            a["brightness"] = int(attrs["brightness"])
        mode = attrs.get("color_mode")
        if mode == "color_temp" and attrs.get("color_temp_kelvin"):
            a["color_temp_k"] = int(attrs["color_temp_kelvin"])
            a["color_mode"] = "color_temp"
        elif attrs.get("hs_color") and mode not in (None, "onoff", "brightness", "color_temp"):
            h, s = attrs["hs_color"]
            a["hs"] = [round(h), round(s)]
            a["color_mode"] = "hs"
    elif domain == "sensor":
        n = _num(state)
        value = n if n is not None else state
    elif domain == "climate":
        value = state if state in ("off", "heat", "cool", "heat_cool", "auto", "dry", "fan_only") else "auto"
        for src, dst in (("current_temperature", "current_temperature"), ("temperature", "temperature"), ("hvac_action", "hvac_action")):
            if attrs.get(src) is not None:
                a[dst] = attrs[src]
    elif domain == "cover":
        if attrs.get("current_position") is not None:
            a["position"] = int(attrs["current_position"])
    elif domain == "lock":
        value = {"opening": "unlocking"}.get(state, state)
    elif domain == "media_player":
        value = {"standby": "off"}.get(state, state)
        for src, dst in (("volume_level", "volume"), ("is_volume_muted", "muted"), ("media_title", "title"),
                         ("media_artist", "artist"), ("source", "source")):
            if attrs.get(src) is not None:
                a[dst] = attrs[src]
    elif domain == "person":
        value = "on" if state == "home" else "off"
        a["location"] = state
    return value, a


def service_call(entity_id: str, service: str, data: Dict[str, Any]) -> Tuple[str, str, Dict[str, Any]]:
    """Hydrogen command -> (Home Assistant domain, service, data)."""
    domain = entity_id.split(".", 1)[0]
    body: Dict[str, Any] = {"entity_id": entity_id}
    if domain == "light" and service == "turn_on":
        if "brightness" in data:
            body["brightness"] = int(data["brightness"])
        if "color_temp_k" in data:
            body["color_temp_kelvin"] = int(data["color_temp_k"])
        if "hs" in data:
            body["hs_color"] = list(data["hs"])
        return domain, "turn_on", body
    if domain == "climate":
        if service == "set_temperature":
            return domain, "set_temperature", {**body, "temperature": data["temperature"]}
        if service == "set_mode":
            return domain, "set_hvac_mode", {**body, "hvac_mode": data["mode"]}
    if domain == "cover":
        mapped = {"open": "open_cover", "close": "close_cover", "stop": "stop_cover"}
        if service in mapped:
            return domain, mapped[service], body
        if service == "set_position":
            return domain, "set_cover_position", {**body, "position": int(data["position"])}
    if domain == "media_player":
        mapped = {"play": "media_play", "pause": "media_pause", "stop": "media_stop",
                  "next": "media_next_track", "previous": "media_previous_track"}
        if service in mapped:
            return domain, mapped[service], body
        if service == "set_volume":
            return domain, "volume_set", {**body, "volume_level": float(data["volume"])}
        if service == "mute":
            return domain, "volume_mute", {**body, "is_volume_muted": bool(data.get("muted", True))}
        if service == "select_source":
            return domain, "select_source", {**body, "source": data["source"]}
    if service in ("turn_on", "turn_off", "toggle", "lock", "unlock", "open"):
        return domain, service, body
    raise ValueError(f"{service} is not supported for {domain}")


class HomeAssistant:
    def __init__(self, url: str, token: str, timeout: float = 10) -> None:
        self.url = url.rstrip("/")
        self.headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
        self.timeout = timeout

    def _request(self, method: str, path: str, body: Any = None) -> Any:
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(self.url + path, data=data, method=method, headers=self.headers)
        with urllib.request.urlopen(req, timeout=self.timeout) as res:
            raw = res.read()
        return json.loads(raw) if raw else None

    def states(self) -> List[Dict[str, Any]]:
        return self._request("GET", "/api/states")

    def registry(self) -> List[Dict[str, Any]]:
        req = urllib.request.Request(self.url + "/api/template", method="POST", headers=self.headers,
                                     data=json.dumps({"template": REGISTRY_TEMPLATE}).encode())
        with urllib.request.urlopen(req, timeout=self.timeout * 3) as res:
            return json.loads(res.read())

    def call(self, domain: str, service: str, data: Dict[str, Any]) -> None:
        self._request("POST", f"/api/services/{domain}/{service}", data)


class Bridge:
    def __init__(self, hub, ha: HomeAssistant, include: List[str]) -> None:
        self.hub, self.ha, self.include = hub, ha, include
        self.announced: Dict[str, str] = {}  # entity_id -> description fingerprint
        self.seen: Dict[str, str] = {}  # entity_id -> last_updated
        self.registry: Dict[str, Dict[str, Any]] = {}
        self.registry_at: Optional[float] = None  # never loaded
        self.online = False

    def refresh_registry(self) -> None:
        try:
            self.registry = {r["e"]: r for r in self.ha.registry()}
        except (urllib.error.URLError, ValueError, OSError) as e:
            logging.warning("could not read Home Assistant areas: %s", e)
        self.registry_at = time.monotonic()

    def announce(self, entities: List[Dict[str, Any]]) -> None:
        """Announce entities, grouped by their Home Assistant device."""
        groups: Dict[str, List[Dict[str, Any]]] = {}
        for s in entities:
            reg = self.registry.get(s["entity_id"], {})
            groups.setdefault(reg.get("d") or "entity:" + s["entity_id"], []).append(s)
        from hydrogen_sdk import Device, Entity  # imported late so tests run without paho
        for key, members in groups.items():
            reg = self.registry.get(members[0]["entity_id"], {})
            descs = [describe(s["entity_id"], s.get("attributes") or {}) for s in members]
            area = next((self.registry.get(s["entity_id"], {}).get("area") for s in members
                         if self.registry.get(s["entity_id"], {}).get("area")), None)
            fp = json.dumps([descs, area, reg.get("dn")], sort_keys=True)
            if all(self.announced.get(d["unique_id"]) == fp for d in descs):
                continue
            device = Device(
                unique_id=key.replace("/", "_"),
                name=reg.get("dn") or descs[0]["name"],
                manufacturer=reg.get("mf"),
                model=reg.get("md"),
                sw_version=reg.get("sw"),
                suggested_area=area,
            )
            self.hub.announce(device, [Entity(**{k: v for k, v in d.items() if v is not None}) for d in descs])
            for d in descs:
                self.announced[d["unique_id"]] = fp

    def poll(self) -> None:
        try:
            states = self.ha.states()
        except urllib.error.HTTPError as e:
            if e.code == 401:
                logging.error("Home Assistant refused the access token")
            self.set_online(False)
            return
        except (urllib.error.URLError, ValueError, OSError) as e:
            logging.warning("Home Assistant unreachable: %s", e)
            self.set_online(False)
            return
        self.set_online(True)
        mine = [s for s in states if wanted(s["entity_id"], s.get("attributes") or {}, self.include)]
        new = [s for s in mine if s["entity_id"] not in self.announced]
        age = None if self.registry_at is None else time.monotonic() - self.registry_at
        stale = age is None or age > 300
        if stale or (new and age > 5):
            self.refresh_registry()
        if new or stale:
            self.announce(mine)
        for s in mine:
            eid = s["entity_id"]
            stamp = s.get("last_updated") or s.get("last_changed") or ""
            if self.seen.get(eid) == stamp:
                continue
            self.seen[eid] = stamp
            value, attrs = translate(eid, s["state"], s.get("attributes") or {})
            self.hub.set_state(eid, value, attrs)

    def set_online(self, online: bool) -> None:
        if online == self.online:
            return
        self.online = online
        if not online:
            for eid in self.announced:
                self.hub.set_state(eid, UNAVAILABLE)
            self.seen.clear()

    def command(self, cmd) -> None:
        domain, service, data = service_call(cmd.unique_id, cmd.service, cmd.data or {})
        try:
            self.ha.call(domain, service, data)
        except urllib.error.HTTPError as e:
            raise RuntimeError(f"Home Assistant said {e.code}: {e.read().decode(errors='replace')[:200]}") from None
        except (urllib.error.URLError, OSError) as e:
            raise RuntimeError(f"Home Assistant unreachable: {e}") from None
        # Pick up the result quickly instead of waiting for the next poll.
        threading.Timer(0.4, self.poll).start()


def parse_include(raw: str) -> List[str]:
    return [p.strip() for p in raw.split(",") if p.strip()]


def main() -> None:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s homeassistant: %(message)s")
    from hydrogen_sdk import Integration

    url, token = os.environ.get("HA_URL", "").strip(), os.environ.get("HA_TOKEN", "").strip()
    if not url or not token:
        raise SystemExit("HA_URL and HA_TOKEN are required")
    interval = max(1.0, float(os.environ.get("HA_POLL") or 2))
    hub = Integration.from_env(NAME)
    bridge = Bridge(hub, HomeAssistant(url, token), parse_include(os.environ.get("HA_ENTITIES", "")))
    lock = threading.Lock()
    inner = bridge.poll

    def poll() -> None:
        with lock:
            inner()

    bridge.poll = poll  # type: ignore[method-assign]  # serialise timer and loop polls
    hub.on_command(bridge.command)
    hub.connect()
    while True:
        poll()
        time.sleep(interval)


if __name__ == "__main__":
    main()
