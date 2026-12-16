# Hydrogen

A lightweight, self-hosted smart home platform. Local-first, one binary, a UI that feels like an app.

**Targets:** idle RSS under 50 MB on a Raspberry Pi 4 / Zero 2 W, cold start under 2 s, initial JS bundle under 150 KB gzipped.

## Layout

```
core/                     the `hydrogen` binary: state engine, persistence, API, MQTT broker, web UI
sdk/rust/                 Rust SDK for integrations
sdk/python/               Python SDK for integrations (no dependency on the core)
integrations/example/     tiny reference integration (a virtual lamp + sensor)
integrations/mqtt-discovery/  Zigbee2MQTT / Tasmota / ESPHome discovery bridge
web/                      SvelteKit frontend, compiled and embedded into the binary
docs/                     protocol and API docs
```

## Quick start

```sh
# build the frontend once (Node is only needed at build time)
cd web && pnpm install && pnpm build && cd ..

# run, with the Zigbee2MQTT/Tasmota/ESPHome bridge
cargo run --release -- --data ./data --integration mqtt-discovery
# open http://localhost:8123

# or try it with a virtual home
cargo run --release -- --data ./demo-data --demo
```

`hydrogen --help` lists all options. The embedded MQTT broker listens on 1883; its users are
in `data/mqtt_users.json` (see [protocol](docs/protocol.md#broker-access)).

## Architecture

- **Entities** belong to **Devices**; devices sit in **Areas** (rooms), areas on **Floors**.
  Entity kinds: `light`, `switch`, `sensor`, `binary_sensor`, `climate`, `cover`, `lock`, `media_player`, `camera`.
- **State engine**: an in-memory store plus a `tokio::broadcast` event bus. Current state is persisted to SQLite (WAL).
  History is kept raw for 7 days, as 5-minute averages for 90 days, and hourly forever.
- **Integrations** are separate processes that talk to the core over MQTT using the protocol in
  [`docs/protocol.md`](docs/protocol.md). A crashing integration can't take the core down.
- **API**: REST + WebSocket (state diffs, not snapshots), described by OpenAPI at `/api/openapi.json`.
  The UI uses only the public API.

## Development

```sh
cargo test --workspace
cd web && pnpm dev     # proxies /api to localhost:8123
```

## License

Apache-2.0
