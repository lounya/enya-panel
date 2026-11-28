# Settings, lamp, tools, voice and BT proof

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-28

Global, lamp, voice reverb, voice EQ and BT EQ accepted their writes, were read
back, and were restored to the captured baseline. The tools write `0x0028` was
ignored by this firmware: every attempted payload was echoed with the unchanged
state. `set_tools` therefore stays unverified.

## Global settings

Baseline `0x1021`:

```
08 3C 1E 00 01 04
```

Decoded: master_volume 8, screen_light 60, auto_close 30, language 0,
tuner_sound 1, battery 4.

Write `0x0021`, master volume `8 -> 9`:

```
tx: aa5500080021093c1e00010072
rx: aa5500082021093c1e0001044e
```

The request byte 5 is `0x00`. The response and the `0x1021` read-back show
master volume 9 and battery 4 unchanged.

Restore `0x0021`:

```
tx: aa5500080021083c1e00010073
rx: aa5500082021083c1e0001044f
```

Read-back `0x1021` matched the baseline.

## Lamp

Baseline `0x1022`:

```
00 FF 4C 6C
```

Decoded: mode 0, red 255, green 76, blue 108.

Write `0x0022`, red `255 -> 254`:

```
tx: aa550006002200fe4c6c21
rx: aa550006202200fe4c6c01
```

Read-back `0x1022` returned red 254 with mode 0, green 76 and blue 108.

Restore `0x0022`:

```
tx: aa550006002200ff4c6c20
rx: aa550006202200ff4c6c00
```

Read-back `0x1022` matched the baseline.

## Voice reverb

Baseline `0x1025`:

```
01 00 0032
```

Decoded: switch 1, type 0, level 50.

Write `0x0025`, level `50 -> 49`:

```
tx: aa550006002501000031a2
rx: aa55000620250100003182
```

Read-back `0x1025` returned level 49 with switch 1 and type 0.

Restore `0x0025`:

```
tx: aa550006002501000032a1
rx: aa55000620250100003281
```

Read-back `0x1025` matched the baseline.

## Voice EQ

Baseline `0x1026`:

```
01 00 0007 000C 000D 000C 000A 0009 000A 0008 0009 000A 003C
```

Decoded: switch 1, type 0, bands `[7, 12, 13, 12, 10, 9, 10, 8, 9, 10]`,
level 60.

Write `0x0026`, band 0 `7 -> 8`:

```
tx: aa55001a002601000008000c000d000c000a0009000a00080009000a003c1d
rx: aa55001a202601000008000c000d000c000a0009000a00080009000a003cfd
```

Read-back `0x1026` returned band 0 8, all other bands unchanged, level 60.

Restore `0x0026`:

```
tx: aa55001a002601000007000c000d000c000a0009000a00080009000a003c1e
rx: aa55001a202601000007000c000d000c000a0009000a00080009000a003cfe
```

Read-back `0x1026` matched the baseline.

## BT EQ

Baseline `0x1027`:

```
01 00 000C 000C 000C 000C 000C 000C 000C 000C 000C 000C 003C
```

Decoded: switch 1, type 0, bands `[12; 10]`, level 60.

Write `0x0027`, band 0 `12 -> 13`:

```
tx: aa55001a00270100000d000c000c000c000c000c000c000c000c000c003c08
rx: aa55001a20270100000d000c000c000c000c000c000c000c000c000c003ce8
```

Read-back `0x1027` returned band 0 13, all other bands unchanged, level 60.

Restore `0x0027`:

```
tx: aa55001a00270100000c000c000c000c000c000c000c000c000c000c003c09
rx: aa55001a20270100000c000c000c000c000c000c000c000c000c000c003ce9
```

Read-back `0x1027` matched the baseline.

## Tools

Baseline `0x1028`:

```
01 01 00 50 0C 0E 00 00
```

Decoded: drum_follow 1, drum_switch 1, drum_style 0, bpm 80, loop_volume 12,
drum_volume 14, board_key 0, ft_status 0.

The following writes were sent to `0x0028`. Every response and read-back
returned the same baseline payload, so none of the changes applied.

| Intent | Write payload | Response |
|---|---|---|
| loop volume `12 -> 13`, 7 bytes | `01 01 00 50 0D 0E 00` | `01 01 00 50 0C 0E 00 00` |
| loop volume `12 -> 13`, 8 bytes | `01 01 00 50 0D 0E 00 00` | `01 01 00 50 0C 0E 00 00` |
| BPM wire `80 -> 81` | `01 01 00 51 0C 0E 00` | `01 01 00 50 0C 0E 00 00` |
| BPM wire `80 -> 0` | `01 01 00 00 0C 0E 00` | `01 01 00 50 0C 0E 00 00` |
| BPM wire `80 -> 220` | `01 01 00 DC 0C 0E 00` | `01 01 00 50 0C 0E 00 00` |
| drum switch `1 -> 0` | `01 00 00 50 0C 0E 00` | `01 01 00 50 0C 0E 00 00` |

Example exchange:

```
tx: aa5500090028010100500d0e0061
rx: aa55000a2028010100500c0e000041
tx: aa5500021028c5
rx: aa55000a2028010100500c0e000041
```

The firmware accepts the frame without an error but does not apply it. A later
session decompiled Enya Music 4.3.1 and confirmed the app sends exactly this
frame: `NEXG2ToolsLandView.d()` builds the same 7-byte payload with board key
`00`, and the tools tab first sends `0x0023` with payload `0200`. The app's
frame builder `E.a` produces the same `AA55 + length + 0028 + payload +
checksum` frame.

Repeating the write after `0x0023` modes `0200`, `0500` and `0000` changed
nothing. `0x2023` always answered `0000`, and `0x1028` stayed at the baseline:

```
tx: aa55000400230200d6
rx: aa55000420230000b8
tx: aa5500090028010100500d0e0061
rx: aa55000a2028010100500c0e000041
```

The NEXG SE has no drum machine and no onboard looper. The published NEXG SE
feature table lists `Drum Machine = N` and `Onboard Looper = N`, while the
NEXG 2/2N table lists `Y`, and the SE manual has no drum or looper section.
The SE firmware package still ships `NexgSE_Drum_data.bin`; the shared image
may carry the sample bank even though the model exposes no drum controls. The
tools block is a shared-firmware read stub; the writes are ignored by design.
`set_tools` stays `verified = false` and `effect_verified = false`, the Tools
screen is hidden for the SE, and the CLI keeps `enya tools` for diagnostics.

## Tooling note

During the voice EQ exchange, `bluez-async` logged a D-Bus teardown panic in a
worker thread. The write, echo and read-back completed normally, and the next
exchanges were unaffected.

## Result

`set_global_settings`, `set_lamp`, `set_voice_reverb`, `set_voice_eq` and
`set_bt_eq` are `verified = true` and `effect_verified = true`. `set_tools`
remains unverified and is not supported by the NEXG SE hardware.

## Stage 3 tails: auto power off and master volume

Date: 2026-11-28. Model: Enya NEXG SE, firmware `V0.0.5`. Baseline and every
read-back below is the decoded global payload; the baseline envelope is the
full `enya get settings.global --json` output.

Baseline:

```json
{"type":"value","data":{"value":{"type":"global_settings","data":{"master_volume":9,"screen_light":60,"auto_close_time":30,"language":0,"tuner_sound":1,"battery":3}}}}
```

| Step | Written | Command result | Decoded read-back (master / screen / auto / lang / tuner / battery) |
|---|---|---|---|
| baseline | - | - | 9 / 60 / 30 / 0 / 1 / 3 |
| auto-close off | 0 | `value: 0` | 9 / 60 / 0 / 0 / 1 / 3 |
| auto-close restore | 30 | `value: 30` | 9 / 60 / 30 / 0 / 1 / 3 |
| auto-close 120 | 120 | `value: 120` | 9 / 60 / 120 / 0 / 1 / 3 |
| auto-close restore | 30 | `value: 30` | 9 / 60 / 30 / 0 / 1 / 3 |
| master 0 | 0 | `value: 0` | 0 / 60 / 30 / 0 / 1 / 3 |
| master 100 | 100 | `EffectNotApplied`: expected 100, actual 16 | 16 / 60 / 30 / 0 / 1 / 3 |
| master 16 | 16 | `value: 16` | 16 / 60 / 30 / 0 / 1 / 3 |
| master 17 | 17 | `EffectNotApplied`: expected 17, actual 16 | 16 / 60 / 30 / 0 / 1 / 3 |
| master restore | 9 | `value: 9` | 9 / 60 / 30 / 0 / 1 / 3 |
| auto-close 60 | 60 | `value: 60` | 11 / 60 / 60 / 0 / 1 / 2 |
| auto-close restore | 30 | `value: 30` | 11 / 60 / 30 / 0 / 1 / 2 |

The `60` rows were re-run after the power-cycle persistence test, hence
master `11` and battery `2`.

The accepted master volume maximum is `16`, not `100`. `100` and `17` both
clamp to `16`. The manifest max is lowered to `16`, and
`settings.master_volume` changes from `percent` to `integer` so the readout
does not claim a percentage of an assumed `0..100` scale.

Auto power off accepts `0`, `30`, `60` and `120`; no value was rejected or
clamped. Within each run, the other fields and battery stayed unchanged.
