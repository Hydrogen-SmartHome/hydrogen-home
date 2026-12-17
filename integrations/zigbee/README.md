# Zigbee USB coordinators

[Hydrogen](../../) &nbsp; | &nbsp; [Radio support](#coordinators) &nbsp; | &nbsp; [Pairing](#pairing) &nbsp; | &nbsp; [Admin API](#actions)

Pair Zigbee devices straight into Hydrogen with a USB coordinator. Runs on
[zigpy](https://github.com/zigpy/zigpy), the radio library behind Home Assistant's ZHA,
with its device quirks. If you already run Zigbee2MQTT, keep using it through the
`mqtt-discovery` integration. Both routes work side by side, but use one coordinator for each.

> [!NOTE]
> This was developed against zigpy's own device model with a simulated radio (see `tests/`). It has not yet been tried with real coordinators and devices, so start with a few lights and sensors and report what you find.

## Coordinators

| Radio | `ZIGBEE_RADIO` | Examples |
|-------|----------------|----------|
| Texas Instruments Z-Stack | `znp` (default) | Sonoff ZBDongle-P, SMLight SLZB-06, CC2652 sticks |
| Silicon Labs EZSP | `ezsp` | Sonoff ZBDongle-E, Home Assistant SkyConnect/Connect ZBT-1 |
| dresden elektronik | `deconz` | ConBee II/III, RaspBee |

Use the stable path from `/dev/serial/by-id/` so a reboot doesn't change it. In Docker,
pass the device through with `--device`.

## Install

```sh
python3.12 -m venv integrations/zigbee/.venv
integrations/zigbee/.venv/bin/pip install -r integrations/zigbee/requirements.txt -e sdk/python
```

Then open Settings › Add-ons, enter the serial port and turn Zigbee on. Hydrogen uses
the add-on's own `.venv` when it exists. The first start forms a new network and keeps
it in `integrations/zigbee/zigbee.db`, so include that file in your backups. Hydrogen's
own backup doesn't contain it.

## Pairing

Open **Add devices** (`/devices/add`) and choose *Start pairing*. The network accepts
new devices for three minutes, and the page shows each device as it joins and while it
is interviewed. Put the device in pairing mode as its manual describes (usually: power
it on, or hold its button until it blinks).

## What works

Devices are supported by what they offer, not by a model list:

| Zigbee cluster | Hydrogen entity |
|----------------|-----------------|
| On/Off with Level or Color, or a light device type | light: brightness, colour temperature (with the bulb's range), hue/saturation |
| On/Off | switch (outlet for plugs) |
| Temperature, Humidity, Pressure, Illuminance | sensor |
| Power configuration (battery devices) | battery % sensor |
| Occupancy | occupancy binary sensor |
| IAS zone | door/window, motion, water leak, smoke, gas binary sensor (enrolled automatically) |
| Metering, Electrical measurement | energy (kWh) and power (W) sensors, usable on the Energy page |

The bridge binds each cluster to the coordinator and asks for change reports. Mains
powered devices are also read every minute; after three failed reads in a row their
entities turn unavailable. Battery devices turn unavailable after 26 hours without a message.

## Actions

`POST /api/integrations/zigbee/actions/<action>` (admin):

| Action | Data | Result |
|--------|------|--------|
| `permit_join` | `{"seconds": 1-254}` (default 180) | `{"open_for": 180, "until": <ms>}` |
| `status` | | radio, channel, PAN id, pairing window, device count, devices still joining |
| `remove` | `{"ieee": "00:17:88:..."}` | the device is asked to leave and is forgotten |

## Tests

```sh
python3 -m unittest discover integrations/zigbee/tests          # mapping only
integrations/zigbee/.venv/bin/python -m unittest discover integrations/zigbee/tests   # with zigpy
```
