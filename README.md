# Enya Panel

[![CI](https://github.com/lounya/enya-panel/actions/workflows/ci.yml/badge.svg)](https://github.com/lounya/enya-panel/actions/workflows/ci.yml)

Linux control panel for the Enya NEXG SE guitar. Adjusts the sound over Bluetooth: tone, EQ, effects, mixer, presets, and instrument settings. Works offline, with no account and no cloud.

The project replaces the Enya Music mobile app for the part that controls the hardware. The preset library is stored locally, and the guitar remains the source of truth for the sound.

## Components

| Component | Purpose |
|---|---|
| `enya-panel` | desktop window built with Tauri 2 and Svelte 5 |
| `enya-daemon` | owns BLE, state, and SQLite, listens on a Unix socket |
| `enya` | CLI for diagnostics, scripts, and day-to-day control |

The GUI and CLI never talk to the guitar directly: both go through the daemon over a Unix socket. If the daemon is not running, the client starts it.

## Features

- tone: volume, EQ, clone EQ, compressor, octave, dry;
- effects: distortion, modulation, delay, reverb;
- mixer, master volume, auto power off;
- presets and banks: select, rename, pull into the library, push back to the guitar;
- local library: create, edit, rename, copy, delete, import, and export JSON;
- device, firmware, and battery information;
- English and Russian UI.

Reads, writes, and persistence across a power cycle were verified on a physical Enya NEXG SE.

## What it does not do

- no cloud, account, courses, streaming, or audio recording;
- no OTA firmware updates;
- no iOS or Android app;
- no support for other brands;
- NEXG2 and NEXG2N have profiles but have not been tested on hardware;
- wireless pairing and factory reset are not exposed in the UI;
- the NEXG SE has no drum machine or looper, so the Tools screen is hidden.

## Install

The package targets Fedora 45 x86_64. Build it first (see [Build from source](#build-from-source)), or download the rpm from the `v0.1.0` GitHub release. The package is unsigned, so `dnf` will warn about skipped OpenPGP checks.

From a release:

```bash
curl -LO https://github.com/lounya/enya-panel/releases/download/v0.1.0/enya-panel-0.1.0-1.fc45.x86_64.rpm
curl -LO https://github.com/lounya/enya-panel/releases/download/v0.1.0/SHA256SUMS
sha256sum -c SHA256SUMS
sudo dnf install ./enya-panel-0.1.0-1.fc45.x86_64.rpm
```

From a local build:

```bash
sudo dnf install ./target/rpm/RPMS/x86_64/enya-panel-0.1.0-1.fc45.x86_64.rpm
```

After installation:

- `Enya Panel` appears in the application menu;
- `enya`, `enya-daemon`, and `enya-panel` are installed in `/usr/bin`;
- the `enya-daemon.service` user unit is installed but disabled: the GUI starts the daemon itself.

Check the daemon:

```bash
enya daemon status
```

Data lives in `~/.local/share/enya-panel/enya.sqlite3`, and the socket is at `$XDG_RUNTIME_DIR/enya-control.sock`. Removing the package does not touch the data.

Stop the old daemon before upgrading the package:

```bash
enya daemon stop
```

If you enabled the unit manually, disable it before removing the package:

```bash
systemctl --user disable --now enya-daemon
```

If you already installed the local test build `0.1.0-2`, stop the daemon and disable the unit as described above, then remove the test package:

```bash
sudo dnf remove enya-panel
```

Then install the public `0.1.0-1`.

## Build from source

You need Rust 1.100 (pinned in `rust-toolchain.toml`), Node.js with npm, and the Tauri system libraries:

```bash
sudo dnf install rust cargo nodejs npm webkit2gtk4.1-devel gtk3-devel \
  librsvg2-devel openssl-devel rpm-build desktop-file-utils
```

Build the package:

```bash
bash scripts/build-rpm.sh
```

The default release number is 1; pass `RELEASE=<n>` only when rebuilding the same version.

The script builds the release binaries, runs the static checks, and writes the rpm to `target/rpm/RPMS/x86_64/`.

Run the app for development:

```bash
cargo run -p enya-cli -- daemon start
cd apps/desktop
npm ci
npx tauri dev
```

Checks:

| Command | What it checks |
|---|---|
| `bash scripts/check.sh` | Rust fmt, clippy, and tests; the desktop gate when `node_modules` is present |
| `bash scripts/check-desktop.sh` | API generation, svelte-check, vitest, vite build, and `cargo check` for Tauri |
| `bash scripts/check-packaging.sh` | versions, desktop file, unit, and spec |
| `bash scripts/build-rpm.sh` | builds the rpm |

## CLI

`enya` is a thin client for the same daemon. The main commands:

| Command | Purpose |
|---|---|
| `enya scan` | scan for the guitar over BLE |
| `enya info` | show model, firmware, and battery |
| `enya state` | read the current state |
| `enya tone` | read tone and effects |
| `enya presets` | list presets on the guitar |
| `enya preset select --bank 0 --preset 1` | switch to a preset |
| `enya preset pull --bank 0 --preset 1` | save a preset from the guitar into the library |
| `enya preset push --id <id> --bank 0 --preset 1 --allow-destructive` | write a preset from the library to the guitar |
| `enya library list` | list the local library |
| `enya set <id> <value>` | change a parameter |
| `enya daemon start\|status\|stop` | manage the daemon |

Potentially destructive commands (writing parameters, renaming, push) require an explicit `--allow-destructive`. The `--json` flag switches to machine-readable output.

## Architecture

```
enya-panel (GUI) ─┐
                  ├─ Unix socket, JSON ─ enya-daemon ─ BLE ─ Enya NEXG SE
enya (CLI) ───────┘                         │
                                            └─ SQLite: ~/.local/share/enya-panel/enya.sqlite3
```

| Crate | Role |
|---|---|
| `enya-core` | models, profiles, capabilities |
| `enya-protocol` | frames, command map, executor |
| `enya-ble-api`, `enya-ble` | BLE transport built on btleplug |
| `enya-service` | session, reads and writes, local library |
| `enya-daemon` | socket server and lifecycle |
| `enya-client` | API client and daemon auto-start |
| `enya-cli` | CLI |
| `enya-probe` | separate hardware probe tool, not shipped in the rpm |
| `enya-mock` | fake transport for tests |

The command map and hardware evidence live in [`docs/protocols`](docs/protocols/).

## Status

Version 0.1.0. One model is verified: the Enya NEXG SE. Other Enya families (Nova Go, NEXG, SP1, X3 Pro, Inspire, Cyber G, Sonic, XMARI) are planned.

The BLE protocol does not authenticate the connection. While the daemon holds the link, the guitar is busy, and any device in range could theoretically send commands. Do not leave the daemon connected when you do not need it.

Firmware activation is not handled here. If the guitar has never been activated, the official app may be needed once.

## License

MIT. Copyright (c) 2026 lounya. See [LICENSE](LICENSE) for the full text.

## Credits

The code in this repository was written with DeepSeek V4.1 Flash.
