# NEXG SE activation experiment

Date: 2026-11-26 (run started 01:40 local; preflight 2026-11-25).
Model: Enya NEXG SE, advertised name `NEXG2 System`, profile `nexg2/0`.
Firmware: `V0.0.5`, boot `V1.0.0`, device app `V1.0.4`.
Phone app: Enya Music 4.3.1, force-stopped and phone Bluetooth off during the run.

## Question

Does the firmware reject a known write path while `active_state=0`, or is the app's activation gate the only gate?

## Scope

Tested: the preset-name write `0x0032`, payload `00 bank preset name[16]`.

Not tested: tone-set gate, tone upload/save, mixer, EQ, effects, looper, app selection UI.

The tone-set write `0x0031` was excluded from the gate conclusion. While `active_state=1`, changed values `[0, 1, 2, 0]` and `[0, 2, 2, 0]` were sent with both `set` and `write-raw`; the response and read-back stayed `[0, 0, 2, 0]`. The active positive control fails, so an inactive result could not be attributed to the activation gate. The `0x0031` setter needs more protocol work.

## Baseline

```
active_state: 1
bank: 0 presets: [0, 0, 2, 0]
bank: 0 preset: 0 name: Dread
```

All 20 preset names were backed up in `/tmp/opencode/nexg-se-presets-2026-11-25.txt`.

## Active control

```
set preset.tone_name 0:0:ZZTEST --allow-destructive  -> exit 0
get preset.tone_name --bank 0 --preset 0             -> name: ZZTEST
set preset.tone_name 0:0:Dread --allow-destructive   -> exit 0
get preset.tone_name --bank 0 --preset 0             -> name: Dread
```

The same `set`/`get` path is used for the inactive probe. The active control passes.

## Deactivation

```
set device.active_state off --allow-destructive  -> exit 0
get device.active_state                          -> active_state: 0
```

The `set_active_state` spec is experimental in `commands.toml`, `verified = false`.

## Responsiveness while inactive

```
get device.version                        -> firmware: V0.0.5 boot: V1.0.0 app: V1.0.4
get preset.tone_name --bank 0 --preset 0  -> name: Dread
```

Reads still work at `active_state=0`. The link is alive.

## Inactive name write

```
set preset.tone_name 0:0:ZZTEST --allow-destructive  -> exit 0
get preset.tone_name --bank 0 --preset 0             -> name: ZZTEST
```

Result: `accepted`. The firmware accepted and applied the name write while `active_state=0`.

## Reactivation and restore

```
set device.active_state on --allow-destructive  -> exit 0
get device.active_state                         -> active_state: 1
set preset.tone_name 0:0:Dread --allow-destructive -> exit 0
get preset.tone_name --bank 0 --preset 0        -> name: Dread
```

## Full verification

```
active_state: 1
bank: 0 presets: [0, 0, 2, 0]
all 20 preset names match the backup
```

## Post-reboot verification

Power-cycle, then:

```
active_state: 1
bank: 0 presets: [0, 0, 2, 0]
bank: 0 preset: 0 name: Dread
all 20 preset names match the backup
```

Persistence holds for the touched state.

## Decision

`app-only` for the preset-name path `0x0032`: the firmware does not gate this write on `active_state`.

The app's selection click is gated on the app side (`NEXG2ListLandActivity` inner class `c`, method `g` checks `deviceActiveState == "1"`), but other app paths (`c.a`, `c.e`) send `0x0031` without that check. The firmware gate for `0x0031`, tone upload/save, and the mixer remains open.

An `app-only` result is a legal-risk branch. Do not enable gated behavior by default based on this record.

## Notes

- The API path used `enya-probe set`/`get`, not `write-raw`. The one-shot `write-raw` path can shift notifications by one request after rapid reconnects (bluez-async 0.9.0); a power cycle clears it.
- Recovery was not needed. `active_state` ended at `1` and the name at `Dread`.
- The app's `v9()` sends `0x0004 00` for server status 1, 3, or 5, and `01` only for 4. The phone app was not used during the run.
- `set_active_state` stays `verified = false` in `commands.toml`: the `set` path used an ack response, and the raw 0x2004 response shape was not captured.
