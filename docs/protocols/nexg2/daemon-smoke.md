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

### 2026-11-27, NEXG SE, firmware V0.0.5 - stage 2

Task 6 prologue and the stage 2 write smoke on the same unit. The official app was force-stopped and the phone Bluetooth was off. Fresh smoke backup: `/tmp/opencode/stage2-smoke-20261127-093641`; `dump.json` and `dump-verify.json` are byte-identical (20 names, tone set `0:[0,0,2,0]`, full 18-byte mixer, active state `1`).

```
$ ./target/debug/enya daemon start
started at /run/user/1000/enya-control.sock (pid 2358365)

$ ./target/debug/enya scan
hci0/dev_<redacted> NEXG2 System rssi -60

$ ./target/debug/enya info
firmware: V0.0.5 boot: V1.0.0 app: V1.0.4 name: ENYA_NEXG_SE run_mode: A
active_state: 1
device_id: <redacted> device_level: 1
battery: 4 master_volume: 7
```

Capability gates from `enya capabilities --json`:

- profile `nexg2/0`, `hardware_verified = true`
- `mixer.line_out` set: `effect_verified = true`
- `preset.grid` select and rename: `effect_verified = true`

Mixer write and restore:

```
$ ./target/debug/enya set mixer.line_out 51
value: 51

$ ./target/debug/enya state --json | jq '.data.state.mixer'
{
  "switch": 0,
  "type": 0,
  "gt_in": 0,
  "channels": {
    "line_out": 51,
    "line_in": 100,
    "otg": 100,
    "mic": 100,
    "hp": 100,
    "bt": 100,
    "gt": 100
  }
}

$ ./target/debug/enya set mixer.line_out 100
value: 100

$ ./target/debug/enya set mixer.switch off
value: off

$ ./target/debug/enya get mixer.console
switch: 0 type: 0 gt_in: 0 channels: line_out 100 line_in 100 otg 100 mic 100 hp 100 bt 100 gt 100
```

Preset rename and restore:

```
$ ./target/debug/enya preset rename --bank 0 --preset 0 --name ZZTEST --allow-destructive
bank: 0 preset: 0 name: ZZTEST

$ ./target/debug/enya presets --json | jq -r '.data.names[] | select(.bank==0 and .preset==0) | .name'
ZZTEST

$ ./target/debug/enya preset rename --bank 0 --preset 0 --name Dread --allow-destructive
bank: 0 preset: 0 name: Dread

$ ./target/debug/enya presets --json | jq -r '.data.names[] | select(.bank==0 and .preset==0) | .name'
Dread
```

Preset select and restore:

```
$ ./target/debug/enya preset select --bank 1 --preset 3
bank: 1 presets: [0, 3, 2, 0]

$ ./target/debug/enya get preset.tone_set --json
{"value":{"type":"tone_set","data":{"bank":1,"presets":[0,3,2,0]}}}

$ ./target/debug/enya preset select --bank 1 --preset 0
bank: 1 presets: [0, 0, 2, 0]

$ ./target/debug/enya preset select --bank 0 --preset 0
bank: 0 presets: [0, 0, 2, 0]
```

Restore verification:

- `enya state --json` before and after: diff clean.
- `enya presets --json` names before and after: diff clean.
- Fresh probe dump `dump-final.json` matches `dump.json` on `active_state`, `tone_set`, `mixer` and `names`.
- Daemon stopped.

Note: the plan's smoke snippet reads `.data.presets`; the actual presets payload uses `.data.names`, so the run used `.data.names` for the list read-back. The rename command response itself is the service read-back and returned the expected values. The prologue evidence is in `state-reads-proof.md`, `mixer-proof.md` and `tone-set-proof.md`.

Desktop manual smoke, 2026-11-27: the first run found that `mixer.switch`
did not stick because byte 0 of the 18-byte `0x0020` payload is a write
header, not the switch. After commit `2571518` moved the switch to
`0x1019`/`0x0019` and the user confirmed the desktop smoke, the final state
was restored and matched the desktop backup: `active_state = 1`, tone set
`0:[0,0,2,0]`, mixer switch `0`, all channels `100`, 20 names. Evidence:
`switch-proof.md`.
