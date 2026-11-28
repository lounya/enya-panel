# NEXG2 effect persistence across a power cycle

- Model: Enya NEXG SE, advertised as `NEXG2 System`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-28
- Preset: bank 0, preset 0, `Dread`
- Battery: `3` before the cycle, `2` after
- `active_state`: `1` before and after
- `tone_set`: `{"bank":0,"presets":[0,0,2,0]}` before and after

The test wrote one field in each of the seven effect blocks, stopped the
daemon, power-cycled the guitar, reconnected, read the blocks back, and
restored the baseline. `missing` was empty before and after the cycle.

Snapshots:

- `/tmp/opencode/tails-persistence/state-before.json`
- `/tmp/opencode/tails-persistence/tone-before.json`
- `/tmp/opencode/tails-persistence/tone-written.json`
- `/tmp/opencode/tails-persistence/state-after.json`
- `/tmp/opencode/tails-persistence/tone-after.json`
- `/tmp/opencode/tails-persistence/tone-restored.json`

## Written fields and read-back

| Block | Field | Baseline | Written | After cycle | Restored |
|---|---|---|---|---|---|
| comp | attack | 200 | 199 | 199 | 200 |
| dist | gain | 100 | 99 | 99 | 100 |
| octave | dry | 100 | 99 | 99 | 100 |
| fx | depth | 13 | 14 | 14 | 13 |
| dry | level | 100 | 99 | 99 | 100 |
| delay | time | 500 | 501 | 501 | 500 |
| reverb | decay | 60 | 61 | 61 | 60 |

Every write returned the written value. After the cycle the seven blocks
matched `tone-written.json` exactly; no other field in those blocks changed.
After the restore the seven blocks matched `tone-before.json` exactly.

## Result

All seven effect blocks persisted across one power cycle: `comp`, `dist`,
`octave`, `fx`, `dry`, `delay` and `reverb`.

Only these seven blocks were tested. `guitar_eq`, `voice_eq`, `bt_eq` and
`voice_reverb` are outside this proof.

Global state is not part of this test. Master volume changed from `9` to `11`
and battery from `3` to `2` across the cycle; master was left at `11` because
it may reflect the physical volume control.
