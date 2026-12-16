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
integrations/lan/         finds Shelly, WLED and Elgato devices on the local network
web/                      SvelteKit frontend, compiled and embedded into the binary
docs/                     protocol and API docs
```

## Quick start

```sh
# build the frontend once (Node is only needed at build time)
cd web && pnpm install && pnpm build && cd ..

# run, with the Zigbee2MQTT/Tasmota/ESPHome bridge and local network discovery
cargo run --release -- --data ./data --integration mqtt-discovery --integration lan
# open http://localhost:8123

# or try it with a virtual home
cargo run --release -- --data ./demo-data --demo
```

`hydrogen --help` lists all options. The embedded MQTT broker listens on 1883; its users are
in `data/mqtt_users.json` (see [protocol](docs/protocol.md#broker-access)).

## Docker

```sh
docker build -t hydrogen .
docker run -d --name hydrogen -p 8123:8123 -p 1883:1883 -v hydrogen:/data --restart unless-stopped hydrogen
```

The image runs `mqtt-discovery` and `lan` by default. Device discovery uses mDNS, which doesn't cross
Docker's bridge network: run with `--network host` (and drop the `-p` flags), or list device addresses
in `H2_LAN_HOSTS` (see [LAN discovery](docs/protocol.md#lan-discovery)).

Multi-arch for Raspberry Pi: `docker buildx build --platform linux/amd64,linux/arm64,linux/arm/v7 -t hydrogen .`

## Measured

`scripts/bench.sh` starts the demo home with the embedded broker and the discovery bridge, idles 30 s and
reports memory. CI fails the build if the core's idle RSS goes over 50 MB.

| | |
|---|---|
| Idle RSS, core (demo home, broker, 20 automations) | 20 MB |
| Idle RSS, core + mqtt-discovery process | 27 MB |
| Startup to ready | ~20 ms |
| Binary (core, UI, integrations) | 5.7 MB |
| Initial JS, gzipped | 79 KB |

Measured on an arm64 Mac (`ps` RSS); see the Pi notes below.

## Backups

Settings → Backup → Download gives one `.h2backup` file (SQLite snapshot + MQTT users). Restoring checks the
file, keeps the old database as `hydrogen.before-restore-<time>.db` and restarts Hydrogen to apply it.
API: `GET /api/backup`, `POST /api/backup/restore`.

## Raspberry Pi

`scripts/bench.sh` runs on the Pi as is. Build there with `cargo build --release`, or use the arm64/armv7 image.
For a Pi Zero 2 W, `--threads 1` lowers memory further.

## Architecture

- **Entities** belong to **Devices**; devices sit in **Areas** (rooms), areas on **Floors**.
  Entity kinds: `light`, `switch`, `sensor`, `binary_sensor`, `climate`, `cover`, `lock`, `media_player`, `camera`.
- **State engine**: an in-memory store plus a `tokio::broadcast` event bus. Current state is persisted to SQLite (WAL).
  History is kept raw for 7 days, as 5-minute averages for 90 days, and hourly forever.
- **Integrations** are separate processes that talk to the core over MQTT using the protocol in
  [`docs/protocol.md`](docs/protocol.md). A crashing integration can't take the core down.
- **Automations**: trigger → condition → action as JSON, a visual sentence editor and a code editor, sandboxed Lua.
  See [`docs/automations.md`](docs/automations.md).
- **API**: REST + WebSocket (state diffs, not snapshots), described by OpenAPI at `/api/openapi.json`.
  The UI uses only the public API.

## Development

```sh
cargo test --workspace
cd web && pnpm dev            # proxies /api to localhost:8123
cd web && pnpm test:e2e       # Playwright, against target/release/hydrogen
python3 docs/gen_openapi.py docs/openapi.json   # regenerate the API spec
```

## License

Apache-2.0
