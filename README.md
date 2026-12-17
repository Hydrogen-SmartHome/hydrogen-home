<div align="center">

<img width="900" src="https://raw.githubusercontent.com/Hydrogen-SmartHome/.github/main/profile/assets/banner.svg" alt="Hydrogen">

**Run a smart home on your own hardware with a Rust server, web dashboard and MQTT broker in one binary.**

[![Build](https://img.shields.io/github/actions/workflow/status/Hydrogen-SmartHome/hydrogen-home/ci.yml?branch=main&labelColor=14006e&color=0046ff)](https://github.com/Hydrogen-SmartHome/hydrogen-home/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-ff9a1f?labelColor=14006e)](#license)

[Quick start](#quick-start) &nbsp; | &nbsp; [Docker](#docker) &nbsp; | &nbsp; [Add-ons](#local-add-ons) &nbsp; | &nbsp; [Architecture](#architecture) &nbsp; | &nbsp; [Development](#development) &nbsp; | &nbsp; [Guides](https://github.com/Hydrogen-SmartHome/hydrogen-docs)

</div>

![Demo dashboard with five rooms, a bedroom window left open and a light on in the living room](docs/images/home.png)

Open a room to control its devices. Choose **Edit** to drag room cards and favorites into place. Press <kbd>Ctrl</kbd> + <kbd>K</kbd> or <kbd>Cmd</kbd> + <kbd>K</kbd> to search.

## Quick start

Build the embedded dashboard once with Node.js 22 and pnpm. Run the server with stable Rust.

```sh
git clone https://github.com/Hydrogen-SmartHome/hydrogen-home.git
cd hydrogen-home
(cd web && pnpm install --frozen-lockfile && pnpm build)
cargo run --release -- --data ./demo-data --demo --bind 127.0.0.1:8123 --mqtt-bind 127.0.0.1:1883
```

Open [localhost:8123](http://localhost:8123) and create the first account. Stop the virtual home with <kbd>Ctrl</kbd> + <kbd>C</kbd> before starting your own home in a separate data directory.

```sh
cargo run --release -- --data ./data --integration mqtt-discovery --integration lan
```

`hydrogen --help` lists all options. The embedded MQTT broker listens on 1883. Its users are
in `data/mqtt_users.json` (see [protocol](docs/protocol.md#broker-access)).

| Connect | Method |
| --- | --- |
| Shelly, WLED and Elgato | [LAN discovery](docs/protocol.md#lan-discovery) |
| Zigbee2MQTT, Tasmota and ESPHome | MQTT discovery |
| Zigbee USB coordinator | [Direct pairing](integrations/zigbee/) |
| Apple Home and Siri | [HomeKit bridge](https://github.com/Hydrogen-SmartHome/hydrogen-addons/tree/main/addons/homekit) |
| Jellyfin and Audiobookshelf | [Playback controls and listening progress](https://github.com/Hydrogen-SmartHome/hydrogen-addons/tree/main/shared) |
| Bambu Lab | [Local print monitoring](https://github.com/Hydrogen-SmartHome/hydrogen-addons/tree/main/addons/bambulab) |
| PS4, Wii U and Samsung TV | [Living room remotes](docs/remotes.md) |
| Solar and battery monitoring | [Sigenergy](docs/sigenergy.md) |

## Docker

```sh
docker build -t hydrogen .
docker run -d --name hydrogen -p 8123:8123 -p 1883:1883 -v hydrogen:/data --restart unless-stopped hydrogen
```

The image runs `mqtt-discovery` and `lan` by default. Device discovery uses mDNS, which doesn't cross
Docker's bridge network: run with `--network host` (and drop the `-p` flags), or list device addresses
in `H2_LAN_HOSTS` (see [LAN discovery](docs/protocol.md#lan-discovery)).

Multi-arch for Raspberry Pi: `docker buildx build --platform linux/amd64,linux/arm64,linux/arm/v7 -t hydrogen .`

## Raspberry Pi

`scripts/bench.sh` runs on the Pi as is. Build there with `cargo build --release`, or use the arm64/armv7 image.
For a Pi Zero 2 W, `--threads 1` lowers memory further.

## Local add-ons

Browse and install [official add-ons](https://github.com/Hydrogen-SmartHome/hydrogen-addons) in Settings. Read the [documentation](https://github.com/Hydrogen-SmartHome/hydrogen-docs) or create a package from the [add-on template](https://github.com/Hydrogen-SmartHome/hydrogen-addon-template). See [GitHub marketplace setup and publishing](marketplace/README.md).

Admins can configure installed bridges in **Settings > Add-ons**. Choose **Set up**, enter connection details and select **Save and enable**. Use **Edit** to update a running bridge. Changing a server address or printer serial requires re-entering the credential. Disabling preserves settings. Credentials are stored in the Hydrogen database and may be included in backups. Protect both. See the [Apple Home setup guide](https://github.com/Hydrogen-SmartHome/hydrogen-addons/tree/main/addons/homekit) for pairing instructions.

<details>
<summary>Install a local process and define Settings fields</summary>

Hydrogen scans the integrations directory relative to its working directory on startup. Set H2_ADDONS_DIR to override this path. Install each trusted add-on and its dependencies in a separate subdirectory. Its name is the persistent ID and can contain ASCII letters, numbers, underscores and hyphens. For example, integrations/weather/addon.json could contain

```json
{
  "name": "Weather",
  "description": "Publish local weather readings to Hydrogen.",
  "command": "python3",
  "args": ["weather.py"]
}
```

Supply the script alongside the manifest and restart Hydrogen. The command runs directly in that directory with the server's OS permissions. Only install trusted code and protect the directory from unauthorized writes. Use a foreground process. To collect an API token in Settings, declare a manifest field such as `"fields": [{"key":"WEATHER_TOKEN","label":"API token","kind":"password","required":true}]`. Hydrogen passes the value to the process as an environment variable. Output goes to the server logs.

New add-ons start disabled. Hydrogen stores configured bridges in SQLite and remembers fieldless add-ons under its data directory and retries exited processes with delays from one to sixty seconds. Running indicates process status only. Disable an add-on before removing its directory, then restart Hydrogen.

</details>

## Backups

Settings > Backup > Download gives one `.h2backup` file (SQLite snapshot + MQTT users). Restoring checks the
file, keeps the old database as `hydrogen.before-restore-<time>.db` and restarts Hydrogen to apply it.
API: `GET /api/backup`, `POST /api/backup/restore`.

## Architecture

```mermaid
flowchart LR
  UI[Browser] <-->|REST and WebSocket| H[Hydrogen]
  H <--> DB[(SQLite)]
  H <--> M[MQTT broker]
  M <--> I[Integration processes]
  I <--> D[Devices]
```

- **Entities** belong to **Devices**; devices sit in **Areas** (rooms), areas on **Floors**.
  Entity kinds: `light`, `switch`, `sensor`, `binary_sensor`, `climate`, `cover`, `lock`, `media_player`, `camera`.
- **State engine**: an in-memory store plus a `tokio::broadcast` event bus. Current state is persisted to SQLite (WAL).
  History is kept raw for 7 days, as 5-minute averages for 90 days, and hourly forever.
- **SDK integrations** are separate processes that talk to the core over MQTT using the protocol in
  [`docs/protocol.md`](docs/protocol.md). These processes run independently of the server. Native add-ons such as Sigenergy run in the server.
- **Automations**: trigger > condition > action as JSON, a visual sentence editor and a code editor, sandboxed Lua.
  See [`docs/automations.md`](docs/automations.md).
- **API**: REST + WebSocket (state diffs, not snapshots), described by OpenAPI at `/api/openapi.json`.
  The UI uses only the public API.

## Measured

The targets for Raspberry Pi 4 and Zero 2 W are under 50 MB idle RSS, a cold start under two seconds and under 150 KB of gzipped initial JavaScript.

<details>
<summary>Historical arm64 Mac measurements and benchmark method</summary>

`scripts/bench.sh` starts the demo home with the embedded broker and the discovery bridge, idles 30 s and
reports memory. CI fails the build if the core's idle RSS goes over 50 MB.

| Metric | Recorded value |
|---|---|
| Idle RSS, core (demo home, broker, 20 automations) | 20 MB |
| Idle RSS, core + mqtt-discovery process | 27 MB |
| Startup to ready | ~20 ms |
| Binary (core, UI, integrations) | 5.7 MB |
| Initial JS, gzipped | 79 KB |

Measured on an arm64 Mac (`ps` RSS). These figures describe a previous build.

</details>

## Development

```sh
cargo test --workspace
(cd web && pnpm dev)            # proxies /api to localhost:8123
(cd web && pnpm test:e2e)       # Playwright, against target/release/hydrogen
python3 docs/gen_openapi.py docs/openapi.json   # regenerate the API spec
```

<details>
<summary>Repository layout</summary>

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

</details>

## License

Apache-2.0
