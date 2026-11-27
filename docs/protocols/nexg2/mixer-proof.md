# NEXG SE mixer proof

Hardware-gated. Requires a powered NEXG SE and a free control connection. The official app must be disconnected: the guitar accepts one control connection at a time.

## Setup

- Date: 2026-11-27
- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Backup: `/tmp/opencode/nexg2-prologue-20261127-092105`
- Pre-run mixer: `switch=0`, `kind=0`, `gt_in=0`, channels `line_out=100`, `line_in=100`, `otg=100`, `mic=100`, `hp=100`, `bt=100`, `gt=100`
- Pre-run active state: `1`

The `dump` read returned the full 18-byte form twice, so the experiment was not in the documented 4-byte short-form path.

## Experiment

Command:

```
$ cargo run -p enya-probe -- experiment --name "NEXG2 System" mixer
```

Output:

```
original: 000000000064006400640064006400640064
0x0020 write: 000000000063006400640064006400640064
0x0020 response: 000000000063006400640064006400640064
0x0020 quiet windows: no
result: preserve
0x0020 write pair clean: yes
restore pair clean: yes
```

## Interpretation

- The read is 18 bytes: `switch`, `kind`, `gt_in`, then seven `u16_be` channels at offsets 4, 6, 8, 10, 12, 14 and 16.
- The experiment changed `line_out` from `100` to `99`; all other bytes stayed unchanged.
- `0x0020` was answered with an 18-byte payload identical to the write, so both 2 s windows were not quiet.
- The two-read gate after the write returned the changed 18-byte payload, so the write was applied with `switch = 0`; the switch policy is `preserve`.
- The restore write was also followed by two identical reads matching the original payload.
- The `0x1020` read-back is authoritative; the `0x2020` echo is recorded but not treated as proof of the effect.

2026-11-27 follow-up: byte 0 of the 18-byte payload is a write header, not the
sound console switch. The switch is `0x1019`/`0x0019`; see
`switch-proof.md`. The channel layout and the two-read gate above are
unaffected.

## Flag changes

- `get_sound_console`: full 18-byte response layout (switch, kind, gt_in, seven `u16_be` channels), fixture `000000000064006400640064006400640064`, `verified = true`.
- `set_sound_console`: `effect_verified = true`, `switch_policy = "preserve"`, `response_opcode = 0x2020` with the same 18-byte field layout, `verified = false` (no write fixture from an ack alone).
- No mixer write is sent without the two-read gate.
