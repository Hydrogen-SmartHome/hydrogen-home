# WebSocket API

`GET /api/ws`, authenticated like any other endpoint (session cookie or `Authorization: Bearer h2_...`).

## Server → client

| `t`           | Payload                                                         | When |
|---------------|-----------------------------------------------------------------|------|
| `hello`       | `version`                                                       | on connect |
| `snapshot`    | `states: {entity_id: State}`                                    | on connect, and again if the client fell too far behind |
| `s`           | `d: {entity_id: StateDiff \| null}`                             | state changes, coalesced every 50 ms; `null` = entity removed |
| `reg`         | `kind` (floor/area/device/entity/...), `id`, `removed`          | registry changed; refetch that object over REST |
| `event`       | `entity_id`, `event`, `data`                                    | momentary device events (button presses) |
| `integration` | `name`, `online`                                                | integration came up or went away |
| `result`      | `id`, `ok`, `results` or `error`                                | reply to a `call` |
| `pong`        | `id`                                                            | reply to a `ping` |

A full `State` is `{"v": value, "a": {attributes}, "c": last_changed_ms, "u": last_updated_ms}`.
A `StateDiff` carries only what changed: `v` and `c` when the value changed, `u` always,
`a` with changed or added attributes, `r` with removed attribute keys. Apply it by merging.

## Client → server

```json
{"t": "call", "id": 1, "domain": "light", "service": "turn_on",
 "target": {"entity_id": "light.kitchen"}, "data": {"brightness_pct": 60}}
{"t": "ping", "id": 2}
```

The `result` for a call arrives after every target integration acknowledged the command, or failed/timed out (5 s).
The resulting state change arrives separately as an `s` message, so a UI can update optimistically on send,
and roll back if the `result` is not ok.
