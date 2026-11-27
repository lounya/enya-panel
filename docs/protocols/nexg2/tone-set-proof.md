# NEXG SE tone-set proof

Hardware-gated. Requires a powered NEXG SE and a free control connection. The official app must be disconnected: the guitar accepts one control connection at a time. Never send `0x0031` at `active_state = 0`.

## Setup

- Date: 2026-11-27
- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Backup: `/tmp/opencode/nexg2-prologue-20261127-092105`
- Pre-run active state: `1`
- Pre-run tone set: `bank=0 presets=[0,0,2,0]`

The pre-run state was already active, so no activation step was needed and `dump.json` is the baseline.

## Experiment

Command:

```
$ cargo run -p enya-probe -- experiment --name "NEXG2 System" tone-set
```

Output:

```
baseline: bank=0 presets=[0, 0, 2, 0]
no-mode change: matched
no-mode restore: matched
0x0023 mode 0: ack 0x2023
0x0023 mode 2: ack 0x2023
0x0023 mode 5: ack 0x2023
final_control = verified
no_mode_works: true
0x0023 mode 0 bank 0: worked=None delay_ms=None
0x0023 mode 0 bank 1: worked=None delay_ms=None
0x0023 mode 0 bank 2: worked=None delay_ms=None
0x0023 mode 0 bank 3: worked=None delay_ms=None
0x0023 mode 2 bank 0: worked=None delay_ms=None
0x0023 mode 2 bank 1: worked=None delay_ms=None
0x0023 mode 2 bank 2: worked=None delay_ms=None
0x0023 mode 2 bank 3: worked=None delay_ms=None
0x0023 mode 5 bank 0: worked=None delay_ms=None
0x0023 mode 5 bank 1: worked=None delay_ms=None
0x0023 mode 5 bank 2: worked=None delay_ms=None
0x0023 mode 5 bank 3: worked=None delay_ms=None
tone_mode: None
mode_settle_ms = 0
final_control = verified
```

## Interpretation

- The no-mode control changed the tone set and the `0x1031` read-back matched the change; the restore also matched. `0x0031` therefore works without a preceding `0x0023`.
- The firmware answered `0x0023` with `0x2023` for modes 0, 2 and 5, but the mode/bank table was skipped because the no-mode control already succeeded. The `worked=None` rows mean "not attempted", not "failed".
- The summary is `tone_mode = None` with `mode_settle_ms = 0`.
- The final control write matched the baseline and printed `final_control = verified`.

## Flag changes

- `set_tone_set`: `effect_verified = true`, `tone_mode = { kind = "none" }`, `mode_settle_ms = 0`.
- `set_tone_mode` was removed from `commands.toml`: the design says no mode spec is added when no mode is required. The synthetic codec tests stay.
- The service must not send `0x0023` before `0x0031` in this mode.

## Persistence

The experiment restored the baseline before disconnecting. After a physical power-cycle the guitar was scanned and dumped again:

```
$ cargo run -p enya-probe -- dump --name "NEXG2 System" --out "$BACKUP/dump-post-cycle.json"
```

The comparison of `active_state`, `tone_set`, `mixer` and `names` against `dump.json` is clean. The pre-run active state was `1`, so no deactivation restore was needed; the guitar was left active.

- `active_state`: `1`
- `tone_set`: `0:[0,0,2,0]`
- `mixer`: full 18-byte form, all channels `100`
- names: 20
