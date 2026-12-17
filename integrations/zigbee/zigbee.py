"""Zigbee for Hydrogen: drive a USB coordinator directly with zigpy.

Environment (set in Settings > Add-ons):
  ZIGBEE_DEVICE    serial port of the coordinator, e.g. /dev/ttyUSB0 or /dev/serial/by-id/...
  ZIGBEE_RADIO     znp (Texas Instruments, e.g. Sonoff ZBDongle-P), ezsp (Silicon Labs,
                   e.g. Sonoff ZBDongle-E, SkyConnect) or deconz (ConBee). Default znp.
  ZIGBEE_BAUDRATE  optional, default 115200
  ZIGBEE_DB        optional database path, default zigbee.db next to this file

Actions (POST /api/integrations/zigbee/actions/<action>):
  permit_join {"seconds": 1-254}   open the network for new devices
  status                           network, pairing window and devices still joining
  remove {"ieee": "..."}           ask a device to leave and forget it
"""

from __future__ import annotations

import asyncio
import importlib
import logging
import os
import signal
import sys
import time
from typing import Any, Dict, List, Optional, Tuple

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mapping as m  # noqa: E402
from hydrogen_sdk import Device, Entity, Integration  # noqa: E402

log = logging.getLogger("zigbee")

RADIOS = {
    "znp": "zigpy_znp.zigbee.application",
    "ezsp": "bellows.zigbee.application",
    "deconz": "zigpy_deconz.zigbee.application",
}
POLL_S = 60
BATTERY_STALE_S = 26 * 3600


def describe(device: Any, facts: Dict[int, Dict[str, Any]]) -> m.DeviceInfo:
    eps = []
    for ep_id, ep in device.endpoints.items():
        if ep_id == 0 or not hasattr(ep, "in_clusters"):
            continue
        eps.append(m.EndpointInfo(ep_id, int(ep.device_type or 0), sorted(ep.in_clusters), facts.get(ep_id, {})))
    mains = True
    nd = getattr(device, "node_desc", None)
    if nd is not None and hasattr(nd, "is_mains_powered"):
        mains = bool(nd.is_mains_powered)
    return m.DeviceInfo(str(device.ieee), device.manufacturer, device.model, eps, mains)


class Bridge:
    def __init__(self, h2: Integration, app: Any, loop: asyncio.AbstractEventLoop, radio: str) -> None:
        self.h2, self.app, self.loop, self.radio = h2, app, loop, radio
        # ieee -> (info, plans)
        self.devices: Dict[str, Tuple[m.DeviceInfo, List[m.EntityPlan]]] = {}
        # entity uid -> (ieee, plan)
        self.entities: Dict[str, Tuple[str, m.EntityPlan]] = {}
        self.cache: Dict[str, Dict[str, Any]] = {}
        self.failures: Dict[str, int] = {}
        self.joining: Dict[str, Dict[str, Any]] = {}
        self.permit_until = 0.0
        self.unsubscribe: Dict[str, List[Any]] = {}

    # ---- zigpy application listener ----

    def device_joined(self, device: Any) -> None:
        log.info("device joined: %s", device.ieee)
        self.joining[str(device.ieee)] = {"ieee": str(device.ieee), "stage": "joined", "since": time.time()}

    def raw_device_initialized(self, device: Any) -> None:
        self.joining.setdefault(str(device.ieee), {"ieee": str(device.ieee), "since": time.time()})["stage"] = "interviewing"

    def device_initialized(self, device: Any) -> None:
        self.loop.create_task(self.setup(device))

    def device_removed(self, device: Any) -> None:
        ieee = str(device.ieee)
        log.info("device removed: %s", ieee)
        self.forget(ieee)
        self.h2.remove_device(m.device_uid(ieee))

    def device_left(self, device: Any) -> None:
        log.info("device left the network: %s", device.ieee)

    # ---- setup ----

    async def read(self, cluster: Any, attrs: List[int]) -> Dict[int, Any]:
        try:
            ok, _failed = await asyncio.wait_for(cluster.read_attributes(attrs, allow_cache=False), 10)
        except Exception as e:  # noqa: BLE001 - sleepy devices often don't answer
            log.debug("read %s on %s failed: %s", attrs, cluster, e)
            return {}
        out: Dict[int, Any] = {}
        for k, v in ok.items():
            key = k if isinstance(k, int) else getattr(k, "id", None)
            if key is None:
                try:
                    key = cluster.find_attribute(k).id
                except Exception:  # noqa: BLE001
                    continue
            out[int(key)] = v
        return out

    async def setup(self, device: Any) -> None:
        ieee = str(device.ieee)
        if device.nwk == 0x0000:
            return
        self.joining.pop(ieee, None)
        facts: Dict[int, Dict[str, Any]] = {}
        for ep_id, ep in device.endpoints.items():
            if ep_id == 0 or not hasattr(ep, "in_clusters"):
                continue
            for cid, attr, name in m.FACT_READS:
                if cid in ep.in_clusters:
                    got = await self.read(ep.in_clusters[cid], [attr])
                    if attr in got and got[attr] is not None:
                        facts.setdefault(ep_id, {})[name] = int(got[attr])
        info = describe(device, facts)
        plans = m.entities_for(info)
        if not plans:
            log.info("%s (%s) has no supported clusters", ieee, m.device_name(info))
            return
        uid = m.device_uid(ieee)
        self.forget(ieee)
        self.devices[ieee] = (info, plans)
        for p in plans:
            self.entities[f"{uid}-{p.key}"] = (ieee, p)
        self.h2.announce(
            Device(uid, m.device_name(info), manufacturer=info.manufacturer, model=info.model),
            [Entity(f"{uid}-{p.key}", p.kind, p.name, device_class=p.device_class, unit=p.unit, capabilities=p.capabilities) for p in plans],
        )
        log.info("set up %s: %s", m.device_name(info), ", ".join(p.key for p in plans))
        await self.subscribe(device, info)
        await self.refresh(device)

    def forget(self, ieee: str) -> None:
        for unsub in self.unsubscribe.pop(ieee, []):
            try:
                unsub()
            except Exception:  # noqa: BLE001
                pass
        uid = m.device_uid(ieee)
        for k in [k for k in self.entities if k.startswith(uid + "-")]:
            del self.entities[k]
        self.devices.pop(ieee, None)

    async def subscribe(self, device: Any, info: m.DeviceInfo) -> None:
        ieee = str(device.ieee)
        subs = self.unsubscribe.setdefault(ieee, [])
        for epi in info.endpoints:
            ep = device.endpoints[epi.id]
            for cid in epi.clusters:
                if cid not in m.INITIAL_READS:
                    continue
                cluster = ep.in_clusters[cid]
                subs.append(cluster.on_event("attribute_updated", lambda ev, ieee=ieee: self.on_attribute(ieee, ev.endpoint_id, ev.cluster_id, ev.attribute_id, ev.value)))
                if cid == m.IAS_ZONE:
                    listener = IasListener(self, ieee, epi.id)
                    cluster.add_listener(listener)
                    subs.append(lambda c=cluster, li=listener: c.remove_listener(li))
                    await self.enroll(cluster)
                # Ask the device to send changes to the coordinator. Best effort: some
                # devices are asleep or already bound.
                try:
                    await asyncio.wait_for(cluster.bind(), 10)
                    for attr in m.INITIAL_READS[cid][:1]:
                        await asyncio.wait_for(cluster.configure_reporting(attr, 1, 900, 1), 10)
                except Exception as e:  # noqa: BLE001
                    log.debug("binding %s on %s: %s", hex(cid), ieee, e)

    async def enroll(self, cluster: Any) -> None:
        """IAS sensors only report alarms once enrolled with the coordinator."""
        try:
            await cluster.write_attributes({"cie_addr": self.app.state.node_info.ieee})
            await cluster.enroll_response(enroll_response_code=0, zone_id=0)
        except Exception as e:  # noqa: BLE001
            log.debug("IAS enrollment: %s", e)

    async def refresh(self, device: Any) -> bool:
        """Read current values. Returns False if the device didn't answer."""
        ieee = str(device.ieee)
        if ieee not in self.devices:
            return True
        info, _plans = self.devices[ieee]
        answered = False
        for epi in info.endpoints:
            ep = device.endpoints[epi.id]
            for cid in epi.clusters:
                attrs = m.INITIAL_READS.get(cid)
                if not attrs:
                    continue
                got = await self.read(ep.in_clusters[cid], attrs)
                answered |= bool(got)
                for attr, value in got.items():
                    self.on_attribute(ieee, epi.id, cid, attr, value)
        return answered

    # ---- state ----

    def on_attribute(self, ieee: str, endpoint: Optional[int], cluster: int, attr: int, value: Any) -> None:
        entry = self.devices.get(ieee)
        if not entry:
            return
        info, plans = entry
        uid = m.device_uid(ieee)
        facts = next((e.facts for e in info.endpoints if e.id == endpoint), {})
        for p in plans:
            if p.endpoint != endpoint:
                continue
            key = f"{uid}-{p.key}"
            r = m.update(p, cluster, attr, getattr(value, "value", value) if not isinstance(value, (int, float, bool)) else value, facts, self.cache.setdefault(key, {}))
            if r is None:
                continue
            state, attrs = r
            if state is None:
                # Attributes only: keep the last known on/off state.
                state = self.cache[key].get("state", "on")
            self.cache[key]["state"] = state
            self.h2.set_state(key, state, attrs or None)

    # ---- commands and actions (called on the MQTT thread) ----

    def on_command(self, cmd: Any) -> Any:
        return asyncio.run_coroutine_threadsafe(self.command(cmd.unique_id, cmd.service, cmd.data or {}), self.loop)

    async def command(self, uid: str, service: str, data: Dict[str, Any]) -> None:
        if uid not in self.entities:
            raise ValueError("unknown entity")
        ieee, plan = self.entities[uid]
        device = self.app.get_device(ieee=self.eui(ieee))
        ep = device.endpoints[plan.endpoint]
        for call in m.plan_command(plan, service, data):
            cluster = ep.in_clusters.get(call.cluster)
            if cluster is None:
                raise ValueError(f"device has no cluster 0x{call.cluster:04X}")
            res = await asyncio.wait_for(getattr(cluster, call.command)(**call.args), 10)
            status = getattr(res, "status", None)
            if status is None and isinstance(res, (list, tuple)) and len(res) > 1:
                status = res[1]
            if status is not None and int(status) != 0:
                raise RuntimeError(f"{call.command} failed with status {status}")
        # Read back once the device settled (and a transition finished).
        delay = 0.4 + float(data.get("transition") or 0)
        self.loop.call_later(delay, lambda: self.loop.create_task(self.refresh(device)))

    def on_action(self, action: Any) -> Any:
        return asyncio.run_coroutine_threadsafe(self.action(action.action, action.data or {}), self.loop)

    async def action(self, name: str, data: Dict[str, Any]) -> Any:
        if name == "permit_join":
            seconds = max(1, min(254, int(data.get("seconds", 180))))
            await self.app.permit(seconds)
            self.permit_until = time.time() + seconds
            log.info("pairing open for %d s", seconds)
            return {"open_for": seconds, "until": int(self.permit_until * 1000)}
        if name == "status":
            ni = self.app.state.network_info
            now = time.time()
            return {
                "radio": self.radio,
                "channel": int(ni.channel) if ni.channel is not None else None,
                "pan_id": f"0x{int(ni.pan_id):04X}" if ni.pan_id is not None else None,
                "permit_until": int(self.permit_until * 1000) if self.permit_until > now else None,
                "devices": len(self.devices),
                "joining": [{**j, "since": int(j["since"] * 1000)} for j in self.joining.values() if now - j["since"] < 600],
            }
        if name == "remove":
            ieee = str(data.get("ieee", ""))
            await self.app.remove(self.eui(ieee))
            return {"removed": ieee}
        raise ValueError(f"unknown action {name}")

    @staticmethod
    def eui(ieee: str) -> Any:
        import zigpy.types as t

        return t.EUI64.convert(ieee)

    # ---- availability ----

    async def watch(self) -> None:
        """Poll mains-powered devices; mark devices that went quiet unavailable."""
        while True:
            await asyncio.sleep(POLL_S)
            for ieee, (info, plans) in list(self.devices.items()):
                try:
                    device = self.app.get_device(ieee=self.eui(ieee))
                except KeyError:
                    continue
                uid = m.device_uid(ieee)
                if info.power_source_mains:
                    ok = await self.refresh(device)
                    n = 0 if ok else self.failures.get(ieee, 0) + 1
                    self.failures[ieee] = n
                    gone = n >= 3
                else:
                    seen = getattr(device, "last_seen", None) or 0
                    seen = seen.timestamp() if hasattr(seen, "timestamp") else float(seen)
                    gone = seen > 0 and time.time() - seen > BATTERY_STALE_S
                if gone:
                    for p in plans:
                        key = f"{uid}-{p.key}"
                        if self.cache.get(key, {}).get("state") != "unavailable":
                            self.cache.setdefault(key, {})["state"] = "unavailable"
                            self.h2.set_state(key, "unavailable")


class IasListener:
    """Alarm changes arrive as zone status change notifications, not attribute reports."""

    def __init__(self, bridge: Bridge, ieee: str, endpoint: int) -> None:
        self.bridge, self.ieee, self.endpoint = bridge, ieee, endpoint

    def cluster_command(self, tsn: int, command_id: int, args: Any) -> None:
        if command_id == 0 and args:
            self.bridge.on_attribute(self.ieee, self.endpoint, m.IAS_ZONE, 0x0002, int(args[0]))


async def run() -> None:
    path = os.environ.get("ZIGBEE_DEVICE", "").strip()
    radio = (os.environ.get("ZIGBEE_RADIO") or "znp").strip().lower()
    if not path:
        raise SystemExit("Set the coordinator's serial port (ZIGBEE_DEVICE)")
    if radio not in RADIOS:
        raise SystemExit(f"ZIGBEE_RADIO must be one of {', '.join(RADIOS)}")
    db = os.environ.get("ZIGBEE_DB") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "zigbee.db")
    try:
        import zhaquirks

        zhaquirks.setup()
    except ImportError:
        log.warning("zha-quirks is not installed; some devices will be missing features")
    app_cls = importlib.import_module(RADIOS[radio]).ControllerApplication
    device_cfg: Dict[str, Any] = {"path": path}
    if os.environ.get("ZIGBEE_BAUDRATE"):
        device_cfg["baudrate"] = int(os.environ["ZIGBEE_BAUDRATE"])
    log.info("starting %s coordinator on %s", radio, path)
    app = await app_cls.new({"device": device_cfg, "database_path": db}, auto_form=True)

    loop = asyncio.get_running_loop()
    h2 = Integration.from_env("zigbee")
    bridge = Bridge(h2, app, loop, radio)
    app.add_listener(bridge)
    h2.on_command(bridge.on_command)
    h2.on_action(bridge.on_action)
    h2.connect()
    for device in list(app.devices.values()):
        if device.nwk != 0x0000 and device.is_initialized:
            await bridge.setup(device)
    log.info("ready: %d devices, channel %s", len(bridge.devices), app.state.network_info.channel)

    stop = asyncio.Event()
    for sig in (signal.SIGINT, signal.SIGTERM):
        try:
            loop.add_signal_handler(sig, stop.set)
        except NotImplementedError:
            pass
    watcher = loop.create_task(bridge.watch())
    await stop.wait()
    watcher.cancel()
    h2.shutdown()
    await app.shutdown()


if __name__ == "__main__":
    logging.basicConfig(level=os.environ.get("H2_LOG", "INFO").upper() if os.environ.get("H2_LOG", "").upper() in ("DEBUG", "INFO", "WARNING") else "INFO", format="%(levelname)s %(name)s: %(message)s")
    asyncio.run(run())
