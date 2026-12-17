"""VeSync air fryer discovery and monitoring. The sole command ends a cook."""
import asyncio
import hashlib
import logging
import os
import time

from hydrogen_sdk import Device, Entity, Integration
from pyvesync import VeSync
from pyvesync.utils.errors import VeSyncLoginError

ACTIVE = {"cooking", "heating", "hold"}
ENDED = {"cookEnd", "completed"}
LABELS = {
    "cooking": "Cooking", "heating": "Preheating", "hold": "Waiting",
    "pullOut": "Drawer open", "standby": "Standby", "ready": "Ready to start",
    "cookStop": "Paused", "preheatStop": "Preheat paused", "preheatEnd": "Preheated",
    "cookEnd": "Finished", "completed": "Finished", "appointing": "Scheduled",
}
FIELDS = {"status": "Status", "target": "Target", "remaining": "Remaining", "drawer": "Drawer open"}


class Fryer:
    def __init__(self, hub, device):
        self.hub = hub
        self.device = device
        self.uid = hashlib.sha256(device.cid.encode()).hexdigest()[:16]
        self.baskets = [1, 2] if device.is_dual_chamber else [1]
        self.started = set()
        self.lock = asyncio.Lock()
        entities = []
        for i in self.baskets:
            for field, label in FIELDS.items():
                entities.append(Entity(
                    self.key(i, field), "binary_sensor" if field == "drawer" else "sensor",
                    f"{device.device_name} · Basket {i} · {label}",
                    unit={"target": "°C", "remaining": "s"}.get(field),
                    capabilities={"fryer": self.uid, "basket": i, "field": field,
                                  "model": device.device_type, "appliance": device.device_name},
                ))
        hub.announce(Device(self.uid, device.device_name, manufacturer="COSORI",
                            model=device.device_type), entities)

    def key(self, i, field):
        return f"{self.uid}_{i}_{field}"

    def offline(self):
        for i in self.baskets:
            for field in FIELDS:
                self.hub.set_state(self.key(i, field), "unavailable")

    async def poll(self):
        async with self.lock:
            await self.device.update()
            if self.device.state.connection_status == "offline":
                self.offline()
                return
            whole = self.device.work_chamber == 3
            for i in self.baskets:
                state = getattr(self.device, f"state_chamber_{i}")
                status = state.cook_status
                hidden = whole and i == 2
                if hidden:
                    self.started.discard(i)
                    status = None
                seconds = state.total_time_remaining if status else None
                temp = state.cook_set_temp if status and status != "standby" else None
                if temp is not None and state.temp_unit == "f":
                    temp = round((temp - 32) * 5 / 9)
                name = "Whole basket" if whole else f"Basket {i}"
                key = self.key(i, "status")
                self.hub.set_state(key, LABELS.get(status, "unavailable"), {
                    "basket_name": name, "hidden": hidden,
                    "running": status in ACTIVE,
                    "finish": int(time.time()) + seconds if status in ACTIVE and seconds is not None else None,
                })
                self.hub.set_state(self.key(i, "remaining"), seconds if seconds is not None else "unavailable")
                self.hub.set_state(self.key(i, "target"), temp if temp is not None else "unavailable")
                drawer = "on" if status == "pullOut" else "off"
                self.hub.set_state(self.key(i, "drawer"), drawer if status in LABELS else "unavailable")
                if status == "cooking":
                    self.started.add(i)
                elif status in ENDED and i in self.started:
                    self.started.remove(i)
                    self.hub.event(key, "cooking_finished", {"basket": name})
                elif status in {"standby", "ready"}:
                    self.started.discard(i)

    async def end(self, basket, whole):
        async with self.lock:
            await self.device.update()
            if (basket not in self.baskets or whole != (self.device.work_chamber == 3)
                    or (whole and basket != 1) or self.device.state.connection_status == "offline"
                    or getattr(self.device, f"state_chamber_{basket}").cook_status not in ACTIVE):
                raise ValueError("Basket changed or no longer cooking")
            if not await self.device.end(chamber=basket):
                raise ValueError("VeSync could not end cooking")
            self.started.discard(basket)
        await self.poll()


async def main():
    logging.getLogger("pyvesync").disabled = True
    hub = Integration.from_env("vesync")
    hub.announce(Device("account", "VeSync"), [Entity("account", "sensor", "VeSync connection")])
    hub.connect()
    loop = asyncio.get_running_loop()
    fryers = {}

    async def action(req):
        if req.action != "end_cooking" or req.data.get("id") not in fryers:
            raise ValueError("Unknown air fryer action")
        try:
            await asyncio.wait_for(fryers[req.data["id"]].end(req.data["basket"], req.data["whole"]), 20)
        except Exception:
            raise ValueError("Could not confirm stop. Check the appliance.") from None

    @hub.on_action
    def dispatch(req):
        return asyncio.run_coroutine_threadsafe(action(req), loop)

    while True:
        try:
            hub.set_state("account", "Signing in…")
            async with VeSync(os.environ["VESYNC_EMAIL"], os.environ["VESYNC_PASSWORD"],
                              country_code=os.getenv("VESYNC_COUNTRY", "DE").upper()) as client:
                if not await client.login():
                    raise VeSyncLoginError("Sign-in failed")
                while True:
                    await client.get_devices()
                    current = {}
                    for device in client.devices.air_fryers:
                        uid = hashlib.sha256(device.cid.encode()).hexdigest()[:16]
                        fryer = fryers.get(uid) or Fryer(hub, device)
                        fryer.device = device
                        current[uid] = fryer
                    for uid in fryers.keys() - current.keys():
                        fryers[uid].offline()
                    fryers = current
                    models = ", ".join(f.device.device_type for f in fryers.values())
                    hub.set_state("account", f"Connected · {models}" if models else "No supported air fryers found")
                    for _ in range(20):
                        for fryer in fryers.values():
                            try:
                                await asyncio.wait_for(fryer.poll(), 15)
                            except VeSyncLoginError:
                                raise
                            except Exception:
                                fryer.offline()
                        await asyncio.sleep(15)
                        if not fryers:
                            break
        except VeSyncLoginError:
            hub.set_state("account", "Sign-in failed. Check your email, password and country, then save again.")
            for fryer in fryers.values():
                fryer.offline()
            await asyncio.Event().wait()
        except Exception:
            hub.set_state("account", "VeSync unavailable. Retrying in one minute.")
            for fryer in fryers.values():
                fryer.offline()
            await asyncio.sleep(60)


if __name__ == "__main__":
    asyncio.run(main())
