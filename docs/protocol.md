# Integration protocol

Integrations are separate processes. They talk to the core over MQTT, so a crash in
an integration can never take the core down. Use the SDKs (`sdk/rust`, `sdk/python`);
this page is the contract they implement.

All payloads are JSON. `<name>` is the integration name (`[a-z0-9_-]{1,64}`).
Unique ids may not contain `/`, `+` or `#`.

| Topic | Direction | Retained | Payload |
|-------|-----------|----------|---------|
| `h2/<name>/status` | integration → core | yes, and the last will | `online` / `offline` (plain text) |
| `h2/<name>/discovery/<device_uid>` | integration → core | yes | Announcement; empty payload removes the device |
| `h2/<name>/state/<entity_uid>` | integration → core | yes | State report |
| `h2/<name>/event/<entity_uid>` | integration → core | no | `{"event": "press", "data": {}}` |
| `h2/<name>/command/<entity_uid>` | core → integration | no | Command |
| `h2/<name>/action` | core → integration | no | Action (see [Actions](#actions)) |
| `h2/<name>/result` | integration → core | no | `{"id": 7, "ok": true}` or `{"id": 7, "ok": false, "error": "..."}`, optionally with `"data"` |

## Lifecycle

1. Connect with last will `h2/<name>/status` = `offline` (retained).
2. Subscribe to `h2/<name>/command/+`.
3. Publish announcements and current states, then `online` to the status topic.
4. After every reconnect, repeat 2–3: the embedded broker restarts with the core and
   forgets retained messages.

When the status goes `offline` the core marks all of the integration's entities
`unavailable` and fails service calls to them immediately.

## Announcement

```json
{
  "device": {"unique_id": "plug-1", "name": "Desk Plug", "manufacturer": "Acme",
             "model": "P1", "sw_version": "1.2", "suggested_area": "Office"},
  "entities": [
    {"unique_id": "plug-1", "kind": "switch", "name": "Desk Plug", "device_class": "outlet"},
    {"unique_id": "plug-1-power", "kind": "sensor", "name": "Desk Plug Power",
     "device_class": "power", "unit": "W"}
  ]
}
```

`device` may be `null` for standalone entities. Optional entity fields: `object_id`
(preferred entity id suffix), `icon`, `device_class`, `unit`, `capabilities`.
Re-announcing updates technical fields; names, rooms and icons the user changed are kept.

### Entity kinds, states and capabilities

| Kind | State values | Capabilities | Common attributes |
|------|--------------|--------------|-------------------|
| `light` | `on`, `off` | `brightness: bool`, `color_temp_k: [min, max]`, `color: "hs"` | `brightness` 0–255, `color_temp_k`, `hs` [h 0–360, s 0–100], `color_mode` |
| `switch` | `on`, `off` | | `power_w` |
| `sensor` | number or string | | — (unit is on the entity) |
| `binary_sensor` | `on`, `off` | | |
| `climate` | `off`, `heat`, `cool`, `heat_cool`, `auto`, `dry`, `fan_only` | `modes`, `min_temp`, `max_temp`, `step` | `temperature`, `current_temperature`, `hvac_action` |
| `cover` | `open`, `closed`, `opening`, `closing`, `stopped` | `position: bool` | `position` 0–100 |
| `lock` | `locked`, `unlocked`, `locking`, `unlocking`, `jammed`, `open` | `open: bool` | |
| `media_player` | `off`, `on`, `idle`, `playing`, `paused`, `buffering` | `volume: bool`, `sources` | `volume` 0–1, `muted`, `source`, `title`, `artist` |
| `camera` | `idle`, `streaming`, `recording` | | `snapshot_url` |

Every kind may also report `unavailable` or `unknown`. Booleans are accepted for on/off
kinds, numeric strings become numbers for sensors. Values outside the list are rejected.

## State report

```json
{"state": "on", "attributes": {"brightness": 180}, "replace": false}
```

Attributes merge into the existing set (`null` deletes a key) unless `replace` is true.

## Command

```json
{"id": 42, "entity_id": "light.desk", "unique_id": "lamp-1", "service": "turn_on",
 "data": {"brightness": 128, "transition": 0.5}}
```

Reply on `h2/<name>/result` within 5 seconds. Acknowledge once the device accepted the
command; report the resulting state separately. The core resolves `toggle` and
`brightness_pct` before sending, so integrations only see:

| Kind | Services and data |
|------|-------------------|
| `light` | `turn_on` {`brightness`, `color_temp_k`, `hs`, `transition`}, `turn_off` {`transition`} |
| `switch` | `turn_on`, `turn_off` |
| `climate` | `set_temperature` {`temperature`}, `set_mode` {`mode`}, `turn_on`, `turn_off` |
| `cover` | `open`, `close`, `stop`, `set_position` {`position` 0–100} |
| `lock` | `lock`, `unlock`, `open` |
| `media_player` | `turn_on`, `turn_off`, `play`, `pause`, `stop`, `next`, `previous`, `set_volume` {`volume`}, `mute`, `select_source` {`source`} |
| `camera` | `snapshot` |

## Actions

Some requests aren't about one entity: open the Zigbee network for pairing, commission
a Matter device. Admins send them with `POST /api/integrations/<name>/actions/<action>`
and a body of `{"data": {...}, "timeout_s": 30}`. The core publishes

```json
{"id": 43, "action": "permit_join", "data": {"seconds": 120}}
```

on `h2/<name>/action` and waits up to `timeout_s` (1–300, default 30) for a result.
A result for an action may carry data, which the API returns as `{"result": ...}`:

```json
{"id": 43, "ok": true, "data": {"open_for": 120}}
```

Subscribe to `h2/<name>/action` alongside `h2/<name>/command/+`. In the Rust SDK an
action arrives as a `Command` whose `is_action()` is true (`service` holds the action
name); answer with `ok_with(data)`. In the Python SDK register `@h2.on_action`; return
the result data, or a future for asyncio code.

## Broker access

The embedded broker requires credentials from `<data>/mqtt_users.json`
(`{"user": "password"}`). The core's own user `hydrogen` is created on first start and
passed to supervised integrations through `H2_MQTT_HOST`, `H2_MQTT_PORT`, `H2_MQTT_USER`
and `H2_MQTT_PASSWORD`. Add users there for Zigbee2MQTT, Tasmota or ESPHome, or start with
`--mqtt-anonymous`. With `--mqtt-url` the core uses an external broker such as Mosquitto instead.

## MQTT discovery bridge

The bundled `mqtt-discovery` integration (`--integration mqtt-discovery`) reads the
`homeassistant/<component>/[<node>/]<object>/config` discovery convention used by
Zigbee2MQTT, Tasmota (SetOption19) and ESPHome, including abbreviated keys, `~` base
topics, availability topics and common value templates. Supported components: light
(JSON and default schema), switch, sensor, binary_sensor, cover, lock, climate.
Set `H2_DISCOVERY_PREFIX` to change the prefix, and `H2_DISCOVERY_HOST`/`PORT`/`USER`/`PASSWORD`
when the devices use a different broker than Hydrogen.

## LAN discovery

The bundled `lan` integration (`--integration lan`) finds devices with an open local API
and controls them directly. It needs no cloud accounts and no pairing. It browses mDNS on start, again
after 30 s, then every 5 minutes, and polls each device every 10 s.

| Device | Found via | Entities |
|--------|-----------|----------|
| Shelly Gen1 | `_http._tcp` (instance `shelly…`) | relays, dimmers and RGBW/bulbs, rollers, power meters |
| Shelly Gen2+ (Plus, Pro, Gen3) | `_shelly._tcp` | switches, lights, RGB/RGBW/CCT, covers, power, temperature, humidity |
| WLED | `_wled._tcp` | one colour light |
| Elgato Key Light, Ring Light, Light Strip | `_elg._tcp` | one light (colour temperature or colour) |

Devices keep their id when their IP address changes. After three failed polls in a row their
entities turn `unavailable` until the device answers again. Password-protected Shellys
are skipped with a warning.

| Variable | Default | |
|----------|---------|---|
| `H2_LAN_HOSTS` | | Comma-separated `host[:port]` to probe directly, for networks mDNS can't reach |
| `H2_LAN_MDNS` | on | `0` to only use `H2_LAN_HOSTS` |
| `H2_LAN_POLL_SECS` | 10 | |
| `H2_LAN_SCAN_SECS` | 300 | |

mDNS stays on the local network segment. In Docker use `--network host`. On macOS, the
first scan needs the binary to be allowed under Privacy & Security > Local Network.
