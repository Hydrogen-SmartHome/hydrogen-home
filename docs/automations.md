# Automations

An automation is JSON: **triggers** start it, **conditions** must all hold, **actions** run in order.
The visual editor and the code editor edit the same JSON; Hydrogen stores it exactly as saved,
including keys it doesn't know, so switching between them never loses anything.

```json
{
  "name": "Hallway motion light",
  "mode": "restart",
  "triggers": [{"type": "state", "entity_id": "binary_sensor.hallway_motion", "to": "on"}],
  "conditions": [{"type": "sun", "after": "sunset", "before": "sunrise"}],
  "actions": [
    {"type": "call", "domain": "light", "service": "turn_on", "target": {"entity_id": "light.hallway"}, "data": {"brightness_pct": 40}},
    {"type": "wait", "entity_id": "binary_sensor.hallway_motion", "state": "off", "for_s": 300, "timeout_s": 3600},
    {"type": "call", "domain": "light", "service": "turn_off", "target": {"entity_id": "light.hallway"}}
  ]
}
```

## Triggers

| type | fields |
|------|--------|
| `state` | `entity_id`, optional `to`, `from`, `attribute`, `above`/`below` (fires on crossing), `for_s` (must hold) |
| `time` | `at` "HH:MM", optional `weekdays` ["mon", …] |
| `cron` | `expr` with seconds, e.g. "0 */15 * * * *" |
| `sun` | `event` sunrise/sunset, `offset_min` (negative = before) |
| `webhook` | `id`; call `POST /api/webhook/<id>` (no login; the id is the secret). The body is `trigger.data`. |
| `event` | `entity_id`, optional `event` (e.g. a button's "press") |

Transitions to or from `unavailable`/`unknown` don't fire triggers that leave `to` and `from` open.

## Conditions

`state` (`entity_id`, `state` value or list, optional `attribute`, `for_s`), `numeric` (`above`/`below`),
`time` (`after`/`before` "HH:MM", wraps midnight, `weekdays`), `sun` (`after`/`before`; sunset→sunrise means dark),
`presence` (`present`, optional `entity_id` list; defaults to all presence/occupancy sensors), and `and`/`or`/`not` with nested `conditions`.

## Actions

| type | fields |
|------|--------|
| `call` | `domain`, `service`, `target` {`entity_id`, `area_id`}, `data` |
| `delay` | `seconds` |
| `wait` | `entity_id`, `state`, optional `for_s`, `timeout_s`, `continue_on_timeout` (default true) |
| `notify` | `message`, optional `title`; shown in every open app |
| `scene` | `scene_id` |
| `condition` | `conditions`; stops the run if they don't hold |
| `lua` | `code` |

## Modes

`restart` (default: a new trigger cancels the running instance), `single` (ignore new triggers while running),
`queued` (run one after another), `parallel`.

## Lua

Scripts run in a fresh Lua 5.4 sandbox with only `table`, `string`, `math` and `utf8`; no files, OS or modules.
Each run is capped at 8 MB and 0.5 s.

```lua
local t = h2.state("sensor.living_room_temperature")      -- value
local b = h2.attr("light.desk", "brightness")              -- attribute
if t > 24 and h2.changed_ago("binary_sensor.window") > 600 then
  h2.call("cover.close", {entity_id = "cover.living_room_blinds"})
  h2.notify("Closing the blinds, it's " .. t .. "°", "Climate")
end
print(h2.trigger.type)                                      -- shows up in the run trace
return true                                                 -- return false to stop the run
```

Calls are queued and executed after the script returns. Every run's steps, errors and `print` output are
visible under "Recent runs" in the editor (`GET /api/automations/<id>/traces`).
