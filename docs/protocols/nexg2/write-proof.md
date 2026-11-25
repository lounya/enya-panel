# NEXG SE write proof

Hardware-gated. Requires a powered NEXG SE and a free control connection. The official app must be disconnected: the guitar accepts one control connection at a time.

`enya-probe write-raw` bypasses the command safety checks. Use it only for protocol exploration on a device whose state you can restore. Prefer `enya-probe set` for commands that are already in `commands.toml`.

## Setup

- Date: 2026-11-25
- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- `get_active_state`: `1`

## Preset inventory

Read-only scan of four banks and five presets each. All names are factory names.

```
b0 p0: Dread      b0 p1: Auditorium  b0 p2: Jumbo    b0 p3: Finger  b0 p4: Jazz
b1 p0: Solo       b1 p1: Crunch      b1 p2: Riff     b1 p3: Country b1 p4: Endless
b2 p0: R&B        b2 p1: Depth       b2 p2: Wah      b2 p3: Breath  b2 p4: Reverse
b3 p0: Ambience   b3 p1: Funk        b3 p2: Photo    b3 p3: Up Down b3 p4: Pad
```

`get preset.tone_set` returned `bank: 0 presets: [0, 0, 2, 0]`.

## Raw write path

`enya-probe write-raw` sends one frame through the same nexg2 codec and reports every notification. A read-only `get_version` frame validated the path before any write:

```
$ ./target/debug/enya-probe write-raw --opcode 0x0000 --name "NEXG2 System" --wait-ms 2000
tx: aa5500020000fd
rx: aa5500392000454e59415f4e4558475f5345000000000000000000000000000000000000000056312e302e300056312e302e340056302e302e35004100df
frame: opcode=0x2000 payload=454e59415f4e4558475f5345000000000000000000000000000000000000000056312e302e300056312e302e340056302e302e35004100
```

## Tone name write

Opcode `0x0032`, payload `00 bank preset name[16]`. The device echoes the request as `0x2032`.

Changed bank 0 preset 0 from `Dread` to `ZZTEST`:

```
$ ./target/debug/enya-probe write-raw --opcode 0x0032 \
    --payload "00 00 00 5A 5A 54 45 53 54 00 00 00 00 00 00 00 00 00 00" \
    --name "NEXG2 System" --wait-ms 3000
tx: aa55001500320000005a5a5445535400000000000000000000c4
rx: aa55001520320000005a5a5445535400000000000000000000a4
frame: opcode=0x2032 payload=0000005a5a5445535400000000000000000000

$ ./target/debug/enya-probe get preset.tone_name --name "NEXG2 System" --bank 0 --preset 0
bank: 0 preset: 0 name: ZZTEST
```

Restored `Dread`:

```
$ ./target/debug/enya-probe write-raw --opcode 0x0032 \
    --payload "00 00 00 44 72 65 61 64 00 00 00 00 00 00 00 00 00 00 00" \
    --name "NEXG2 System" --wait-ms 3000
tx: aa550015003200000044726561640000000000000000000000d8
rx: aa550015203200000044726561640000000000000000000000b8
frame: opcode=0x2032 payload=00000044726561640000000000000000000000

$ ./target/debug/enya-probe get preset.tone_name --name "NEXG2 System" --bank 0 --preset 0
bank: 0 preset: 0 name: Dread
```

The integrated path also works after the write specs were added:

```
$ ./target/debug/enya-probe set preset.tone_name 0:0:ZZTEST --name "NEXG2 System" --allow-destructive
$ ./target/debug/enya-probe get preset.tone_name --name "NEXG2 System" --bank 0 --preset 0
bank: 0 preset: 0 name: ZZTEST
$ ./target/debug/enya-probe set preset.tone_name 0:0:Dread --name "NEXG2 System" --allow-destructive
$ ./target/debug/enya-probe get preset.tone_name --name "NEXG2 System" --bank 0 --preset 0
bank: 0 preset: 0 name: Dread
```

## Tone set write

Opcode `0x0031`, payload `bank preset0 preset1 preset2 preset3`. Sent the current state back, so the command was idempotent:

```
$ ./target/debug/enya-probe write-raw --opcode 0x0031 \
    --payload "00 00 00 02 00" --name "NEXG2 System" --wait-ms 3000
tx: aa55000700310000000200c5
rx: aa55000720310000000200a5
frame: opcode=0x2031 payload=0000000200

$ ./target/debug/enya-probe get preset.tone_set --name "NEXG2 System"
bank: 0 presets: [0, 0, 2, 0]
```

## What this proves

- The guitar accepts `0x0032` writes and persists the 16-byte preset name.
- The guitar accepts `0x0031` writes and keeps the tone set unchanged when sent the current values.
- The response opcodes are `0x2031` and `0x2032`; both echo the request payload.
- No tone parameters, firmware, or activation state were changed. The only mutation was the name of bank 0 preset 0, restored to `Dread` and verified by read-back.

## Activation gate

The app checks `deviceActiveState == "1"` before opening tone selection; otherwise it shows the activation dialog (`NEXG2ListLandActivity.java` around lines 218 and 235). This is app-side evidence only. The app can send `0x0004` with payload `00` (deactivate) and `01` (activate) via `T4/Q.java`, but the firmware enforcement and the recovery path are not proven. The destructive activation experiment is deferred until there is a written plan and an explicit approval; deactivation may require the official app and server to undo.
