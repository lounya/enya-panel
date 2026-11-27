# NEXG SE state reads proof

Hardware-gated. Requires a powered NEXG SE and a free control connection. The official app must be disconnected: the guitar accepts one control connection at a time.

## Setup

- Date: 2026-11-27
- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`, run mode `A`
- Device id: `BD60122496C8544B`, device level `1`
- Backup: `/tmp/opencode/nexg2-prologue-20261127-092105`
- Backup verified: `dump.json` and `dump-verify.json` are byte-identical; 20 names, tone set `0:[0,0,2,0]`, active state `1`, full 18-byte mixer.

Task 3 verified `get_version`, `get_tone_set` and the `get_tone_name` response layout from the stage 0b captures. This run adds raw read captures for the remaining six reads and a real `0x1032`/`0x2032` read for `get_tone_name`, so the design's verified-read list is satisfied at the end of this task.

## Raw reads

Command:

```
$ cargo run -p enya-probe -- experiment --name "NEXG2 System" state-reads
```

Output:

```
0x1021 -> rx: aa5500082021073c1e00010450
0x1021 -> opcode=0x2021 payload=073c1e000104
battery: 4 master_volume: 7
0x1005 -> rx: aa55000b200501bd60122496c8544b7e
0x1005 -> opcode=0x2005 payload=01bd60122496c8544b
device_id: BD60122496C8544B device_level: 1
0x1004 -> rx: aa550003200401d7
0x1004 -> opcode=0x2004 payload=01
active_state: 1
0x1029 -> rx: aa550003202900b3
0x1029 -> opcode=0x2029 payload=00
ResetStatus(0)
0x1024 -> rx: aa55000420240000b7
0x1024 -> opcode=0x2024 payload=0000
WirelessPair(WirelessPairState { fs_status: 0, mic_status: 0 })
0x1032 -> rx: aa550015203200000044726561640000000000000000000000b8
0x1032 -> opcode=0x2032 payload=00000044726561640000000000000000000000
ToneName(ToneNameState { bank: 0, preset: 0, name: "Dread" })
```

## Decoded payloads

| Read | Opcode | Payload | Decoded |
|---|---|---|---|
| `get_global_settings` | `0x2021` | `073c1e000104` | master volume `7`, screen light `0x3c`, auto close `0x1e`, language `0`, tuner sound `1`, battery `4` |
| `get_device_id` | `0x2005` | `01bd60122496c8544b` | level `1`, id `BD60122496C8544B` |
| `get_active_state` | `0x2004` | `01` | active |
| `get_reset_status` | `0x2029` | `00` | `ResetStatus(0)` |
| `get_wireless_pair` | `0x2024` | `0000` | FS `0`, mic `0` |
| `get_tone_name` | `0x2032` | `00000044726561640000000000000000000000` | bank `0`, preset `0`, name `Dread` |

`battery: 4` is the same level value the stage 0b daemon smoke recorded; it is the app's level field, not a percentage. All lengths match the command layouts, so no read stays unverified.

## Flag changes

- `get_active_state`, `get_device_id`, `get_global_settings`, `get_sound_console`, `get_reset_status`, `get_wireless_pair`: added the raw fixtures above and set `verified = true`.
- `get_sound_console`: the 18-byte read also expanded the response layout to the seven `u16_be` channels (see `mixer-proof.md`).
- `get_tone_name`: replaced the write-echo fixture with the raw `0x2032` read response.
- `nexg2/0.hardware_verified = true` in `models.toml`. The other profiles stay false.
