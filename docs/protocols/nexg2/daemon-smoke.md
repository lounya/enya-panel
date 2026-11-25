# Daemon smoke test

Hardware-gated. Requires a powered NEXG SE, a working BlueZ adapter and the guitar visible to `enya scan`. Never substitute a different device and never fabricate output.

1. `cargo build --workspace`
2. `./target/debug/enya daemon start`
3. `./target/debug/enya scan`
4. `./target/debug/enya info`
5. `./target/debug/enya get mixer.console`
6. `./target/debug/enya get settings.global`
7. `./target/debug/enya daemon stop`

Record the exact output. If the guitar is not visible, record the blocker and stop.

## Hardware runs

### 2026-11-25, NEXG SE, firmware V0.0.5

The guitar advertises as `NEXG2 System` even though its model is NEXG SE; `get_version` returns `ENYA_NEXG_SE`. The official app resolves `NEXG2 System` to NEXG2, so the panel uses `nexg2/0` for parity. The `nexg_se/0`, `nexg2n/0` and `nexg2n/1` profiles cover the other nexg2 names.

Disconnect the official app before the run: the guitar accepts one control connection at a time. Unrelated scan results and the stable device identifiers are omitted below.

```
$ ./target/debug/enya daemon start
started at /run/user/1000/enya-control.sock (pid 228687)

$ ./target/debug/enya scan
hci0/dev_<redacted> NEXG2 System rssi -67

$ ./target/debug/enya info
firmware: V0.0.5 boot: V1.0.0 app: V1.0.4 name: ENYA_NEXG_SE run_mode: A
active_state: 1
device_id: <redacted> device_level: 1
battery: 4 master_volume: 5

$ ./target/debug/enya get mixer.console
switch: 0 kind: 0 gt_in: 0

$ ./target/debug/enya get settings.global
battery: 4 master_volume: 5

$ ./target/debug/enya daemon stop
stopped
```

Write proof for the same unit: `docs/protocols/nexg2/write-proof.md`.
