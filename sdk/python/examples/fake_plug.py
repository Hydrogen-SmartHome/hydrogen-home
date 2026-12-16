"""A virtual smart plug with power metering. Run: H2_MQTT_PASSWORD=... python fake_plug.py"""

import random
import threading
import time

from hydrogen_sdk import Device, Entity, Integration

h2 = Integration.from_env("py-plug")
on = False


@h2.on_command
def handle(cmd):
    global on
    if cmd.service == "toggle":
        cmd.service = "turn_off" if on else "turn_on"
    if cmd.service not in ("turn_on", "turn_off"):
        raise ValueError(f"unsupported service {cmd.service}")
    on = cmd.service == "turn_on"
    h2.set_state("plug", "on" if on else "off", {"power_w": 60 if on else 0})


def meter():
    while True:
        time.sleep(30)
        if on:
            h2.set_state("plug", "on", {"power_w": round(58 + random.random() * 4, 1)})


h2.announce(Device("py-plug-1", "Python Plug", manufacturer="Hydrogen", suggested_area="Office"),
            [Entity("plug", "switch", "Python Plug", device_class="outlet")])
h2.set_state("plug", "off", {"power_w": 0})
threading.Thread(target=meter, daemon=True).start()
h2.run_forever()
