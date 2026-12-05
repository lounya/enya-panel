# NEXG SE profile proof - hardware run

Date: 2026-12-04
Device: NEXG SE System, ENYA_NEXG_SE, firmware V0.0.5, boot V1.0.0, app V1.0.4,
device id BD60122496C8544B.
Software: branch `feat/factory-presets`, base 495925b plus commit `dcd4dcb`
(normalization code). The final hardware write run used the same restore path
before the review follow-up; the follow-up added catalog validation, UI/test
fixes, and docs, and did not change the tone/name write path. The proof used
a temporary uncommitted `nexg_se/0.hardware_verified = true`; the final commit
flips the flag after the baseline read-back passed.

## Result

The full hardware proof passed all write/read-back phases:

- per-slot mutate/restore for all 20 slots: 20/20 ok;
- bank 1 batch restore: 5/5 ok;
- all-20 batch restore: 20/20 ok;
- final read-only check of all 20 slots after the batch: 20/20 ok.

Every final tone matched the catalog with the documented normalizations:
slot 3:2 `dry.level = 100`, slot 2:0 name `R B`. Info identity/version,
global settings (battery excluded), mixer, and the advertised BLE name were
unchanged. After the guitar woke, the baseline selection was restored and
read back as bank 0, presets `[0, 0, 0, 0]`, matching the pre-run capture. A
final read-only 20-slot check on the current binary (with the review
follow-up) passed 20/20, and the baseline was restored again.

## Run history

1. First run (2026-12-04, dry.level): failed at Photo 175. Raw `0x0016` 175
   echoed 100; the firmware clamp was proven and the user chose to normalize
   to 100. The original 175 backup is provenance.
2. Second run (2026-12-04, name): failed at 2:0 `R&B`. Raw `0x0032` echoed
   `R B`; the firmware sanitizer was proven and the user chose to normalize
   to `R B`.
3. Final run (2026-12-04): all 20 slots, bank 1, and all 20 passed; final
   read-only check passed. The guitar slept before the post-check baseline
   restore; after it woke, the baseline read-back matched bank 0,
   `[0, 0, 0, 0]`, and a final current-binary 20-slot check passed.

Code states: run 1 is base 495925b; run 2 adds the `dry.level` normalization;
run 3 adds the name normalization; all normalization code is committed as
`dcd4dcb`. The review follow-up added catalog validation, UI/test fixes, and
documentation; it did not change the restore write path. The baseline
read-back ran on the current binary.

## Provenance

- Catalog source sha256:
  `29e9590e78112000a52170268f0accee5a18a9352acaa587159b3b975acc22d3`.
- Catalog device fields match `factory-presets-meta.json`:
  ENYA_NEXG_SE, V0.0.5, V1.0.0, V1.0.4, BD60122496C8544B, captured_at
  2026-12-03T08:10:55Z.
- Slot 3:2 backup `nexg-se-proof-backup-3-2.json`, sha256
  `751765187001c1da285d6c6d526be4d65e98f31014281f018990e304d61f3a3c`.
  The backup name is Photo and its tone deep-equals catalog slot 3:2,
  including all 11 blocks and `dry.level = 175`.

## Baseline

- `enya scan --json`: NEXG SE System supported.
- `enya info --json`: ENYA_NEXG_SE, V0.0.5, boot V1.0.0, app V1.0.4,
  device id BD60122496C8544B, run mode A.
- `enya get preset.tone_set --json`: bank 0, presets [0, 0, 0, 0].
- `enya get settings.global --json` and `enya get mixer.console --json`
  captured before any write.

## Raw select and rename

All frames below were sent with `enya-probe` directly to NEXG SE System.

Select 3:2:

```text
tx: aa55000700310300000002c2
rx: aa55000720310300000002a2
frame: opcode=0x2031 payload=0300000002
```

Read-back: bank 3, presets [0, 0, 0, 2].

Rename to the temporary name:

```text
tx: aa55001500320003025a5a534550524f4f4600000000000000e1
rx: aa55001520320003025a5a534550524f4f4600000000000000c1
frame: opcode=0x2032 payload=0003025a5a534550524f4f4600000000000000
```

Read-back: name ZZSEPROOF.

Rename back to Photo:

```text
tx: aa550015003200030250686f746f0000000000000000000000a9
rx: aa550015203200030250686f746f000000000000000000000089
frame: opcode=0x2032 payload=00030250686f746f0000000000000000000000
```

Read-back: name Photo.

## Probe-level gate

- `device.version`: ENYA_NEXG_SE, V0.0.5, boot V1.0.0, app V1.0.4.
- `device.identity`: device id BD60122496C8544B.
- `device.active_state`: 1.

## Disabled-field persistence

With the temporary verified profile and the daemon running, slot 3:2 was
selected and four sentinels were written:

- `tone.effects.dry.level = 1`
- `tone.effects.comp.attack = 1`
- `tone.effects.delay.time = 1`
- `tone.effects.octave.wet = 1`

`enya tone --json` read back all four values as 1, so the device does persist
non-default values inside disabled blocks.

## Photo restore attempt

Command:

```text
time enya factory restore --bank 3 --preset 2 --allow-destructive --json
```

Output:

```text
restoring 1/1: Photo (4:3)
effect not applied: ToneBlock { block: "dry", reason: "mismatch" }: block dry (mismatch)

real    0m7,164s
```

The service reported `restored: []`, `failed.stage = slot`, bank 3, preset 2.
The block loop reached `dry` and stopped; `delay` and `reverb` were not
written. The name was not renamed. Timing is partial, not a full-slot time.

Read-back after the failure:

- `dry`: switch 1, level 100.
- `comp`: switch 0, attack 10, release 10, level 50, ratio 5, threshold 50.
- `delay`: switch 0, type 0, time 1, feedback 40, level 30.
- `octave`: switch 0, dry 100, wet 50.
- `reverb`: switch 1, type 0, decay 65, pre_delay 50, lp 80, hp 80, level 60.
- `fx`: switch 1, type 2, pre_delay 0, level 0, rate 9, depth 100, range 0,
  mix 0.

## Raw clamp check

To distinguish a service encoding bug from a device clamp, `0x0016` was sent
raw with level 175:

```text
tx: aa5500060016010000af33
rx: aa5500062016010000645e
frame: opcode=0x2016 payload=01000064
```

The echo is `0x0064`, so the device itself clamps 175 to 100 on `set_dry`,
not the service encoder.

## Recovery

A second `factory restore --bank 3 --preset 2 --allow-destructive` failed at
the same `dry` block. `tone.effects.delay.time` was restored manually to 500.
The resulting tone deep-equals the 3:2 backup except `dry.level`, which is
100 instead of 175:

```text
  "dry": {
-    "level": 100,
+    "level": 175,
     "switch": 1
  },
```

Name read-back is Photo and `preset.tone_set` selects bank 3, preset 2. The
slot is otherwise the factory Photo tone. The original 175 value is not
recoverable through `set_dry`.

## Safety statement

- No `0x0002` was sent.
- No global settings, mixer, lamp, or BLE name write was sent.
- The library was not touched; no factory preset was seeded into it.
- The first failed run's temporary `hardware_verified = true` override was
  reverted. The final run uses a new temporary override that is not
  committed; the committed flag stays `false` until the baseline read-back.
- `nexg2/0` remains verified; this proof did not re-test it.

## Official firmware availability (2026-12-04)

The earlier assumption that no firmware image is available was wrong. The
official ENYA MUSIC Global support page links a shared Dropbox "Firmware"
folder:

- support page: `https://enyamusicglobal.com/pages/support`
- folder: `https://www.dropbox.com/scl/fo/t00htzmj7mtcla2c88wj0/ANDwv5oyWgver1iwFP8GXFo?rlkey=c3jqopotstryg5ly3n1bd1vjs&st=kd7zg30z&dl=0`
- Mac package: `ENYA_IAP_NEXG_SE_V1.0.4.dmg`, sha256
  `fe0c8fae5a483ebbaff44bcbbd38abab69c0fef86bec245ee8c96ac3b71b981f`
- Windows package: `ENYA_IAP_NEXG SE_V1.0.2_20231211.exe` (older package
  version, not downloaded).

The Mac package contains:

- `firmware/NexgSE_App.bin`, 164528 bytes, sha256
  `53de061d05cae76e9e660c70a47e3e2a26bcc064cf1482a98768dd4e30889d44`
- `firmware/NexgSE_Drum_data.bin`, 3340744 bytes, sha256
  `1d002dbed676c9e4a8a36b296705fa5a654e1fa5c5a49509c3865831a11eafcb`
- `config.json` and the `ENYA_OTA_Upper` updater.

`config.json` names the device `ENYA_NEXG_SE`, uses USB HID VID `0x0483`
PID `0x5703`, and writes the app at `0x10000` and drum data at `0x100000`.
The update path is USB IAP, not BLE OTA. `NexgSE_App.bin` contains
`ENYA_NEXG_SE`, `V0.0.5`, `V1.0.0`, `V1.0.4`, and all 20 factory preset
names at file offset `0x1a894`. This matches the firmware generation and
versions reported by the guitar, so the captured `dry.level = 175` is
legitimate factory data and the clamp is firmware behavior.

The official image does not by itself provide a BLE write path for 175.
Reflashing the same V1.0.4 package may restore the lost factory preset if the
preset defaults are rewritten, but that is a hardware action with its own
risk and has not been attempted. Patching the firmware to lift the clamp is
out of scope and unsafe.

Next read-only step: locate the `0x0016` handler and the BLE command dispatch
table in `NexgSE_App.bin` to determine whether any factory or bulk preset
write command bypasses the clamp.

## Firmware analysis (2026-12-04, read-only)

`NexgSE_App.bin` was loaded into Ghidra 12.2 as `ARM:LE:32:Cortex` at
`0x60010000` and the BLE command surface was disassembled. The main
dispatcher is `FUN_60027580`. It handles opcodes `0x00`-`0x05`, `0x10`-`0x1a`,
`0x20`-`0x29`, `0x30`-`0x33`, and `0xff`.

Findings:

- `0x0002` is the factory reset. Case `2` calls `FUN_600226a4`, which erases
  the preset flash at `0x94000` (5 sectors), erases the settings sector at
  `0xA9000`, writes `0xa5a5` markers, and resets the MCU. It is correctly
  forbidden.
- `set_dry` (`0x0016`) has the layout `switch:u8, reserved:u8, level:u16 BE`.
  The handler for blocks `0x10`-`0x19` clamps every field to a per-block max
  table. For block `0x16` the table is at `0x60011838` and starts with
  `[1, 0, 100]`, so `level` is `min(value, 100)` in firmware. This is the
  observed clamp, not a service encoder bug.
- The preset store is memory at `0x800007de + bank * 0x456 + preset * 0xde`,
  with 4 banks of 5 slots. The live tone is at `0x80000700`, length `0xde`.
  `FUN_600224b0` loads a slot into the live tone. `FUN_60024490` copies the
  live tone back into the current slot, and is called when the selected
  preset changes (`0x0031`) and from the persist path.
- A second copy of all slots is written to internal flash at
  `0x94000 + slot * 0x400` by `FUN_60023ed4`. The app only writes this copy;
  it never reads it back. Reading it is left to the bootloader or a factory
  tool.
- There is no bulk or raw preset write command. Every BLE tone write goes
  through the same per-block max tables. The only undocumented opcode,
  `0x0033`, validates `bank`/`preset`, sets a dirty flag, and refreshes the
  DSP; it does not accept a tone blob.
- `NexgSE_App.bin` contains five default tone blobs at file offset `0x25b8`
  (runtime `0x600125b8`), `0xde` bytes each. They match bank 3's five presets
  (Ambience, Funk, Photo, Up Down, Pad), including Photo's `dry.level = 175`
  at blob offset `0x64`. The factory-reset initializer copies these five
  tones into all four banks. A factory reset therefore installs five
  repeated tones, not the captured 20-preset catalog, and would destroy the
  current factory content.

Conclusion: the official BLE surface has no write path that preserves
`dry.level = 175`. The only remaining non-BLE paths are a USB IAP write, an
SWD/debug write, or the destructive `0x0002` factory reset. The first two are
outside a BLE preset tool and carry hardware risk. The third is forbidden and
does not reproduce the catalog.

## Power-cycle recovery test (2026-12-04)

After the failed restore and the firmware analysis, the guitar was powered
off, restarted, and slot 3:2 was read again with raw frames:

```text
tx: aa55000700310300000002c2
rx: aa55000720310300000002a2
frame: opcode=0x2031 payload=0300000002

tx: aa5500021016d7
rx: aa5500062016010000645e
frame: opcode=0x2016 payload=01000064
```

`payload=01000064` is `switch=1, reserved=0, level=100`. The value survives a
power cycle, so the 100 is in non-volatile preset storage. The internal flash
copy at `0x94000` either was overwritten by the failed proof or is not
reloaded at boot. A power cycle does not recover the original 175.

The baseline was restored afterwards: `tone_set` is bank 0, presets
`[0, 0, 0, 0]`.

## Decision and implementation (2026-12-04)

The captured Photo preset cannot be restored exactly on this firmware through
the BLE write path. The user chose to keep `dry.level = 175` in the catalog as
provenance and normalize restore to the device limit of 100.

Implementation:

- `FactoryPreset::restore_tone()` clamps `dry.level` to 100 and leaves every
  other field unchanged.
- `factory_restore` uses the normalized tone for validation, the `0x0016`
  write payload, and the `Exact` pre/post comparisons. `FactoryRestoreResult`
  and `state.tone` contain the actual read-back, so 100 is returned.
- The catalog and `catalog_matches_source` are untouched. `preset_push` still
  rejects 175 through the UI manifest.
- Tests assert the catalog keeps 175, the `0x0016` wire level is 100, restore
  returns 100, and a canned read-back mismatch still fails.

This keeps `Exact` strict: it compares all applicable fields, but against the
tone the device can actually store. It does not skip fields or accept a
mismatch.

## Name clamp and normalization (2026-12-04)

The full 20-slot proof found a second firmware normalization. The catalog
slot 2:0 is named `R&B`. After the proof renamed the slot and restored it,
the device read back `R B` and `factory_restore` failed the `Exact` name check.
A raw `0x0032` write confirmed the device itself replaces `&`:

```text
tx: aa550015003200020052264200000000000000000000000000fc
rx: aa550015203200020052204200000000000000000000000000e2
frame: opcode=0x2032 payload=00020052204200000000000000000000000000
```

The echo changes `52 26 42` (`R&B`) to `52 20 42` (`R B`). The service encoder
is not involved: `encode_name` sends 0x26 unchanged. Escape forms do not work:
`A&&B` reads back `A  B` and `A\&B` also reads back `A  B`. Raw writes with
`. + @ # \` are replaced by spaces; alphanumerics, space, `-`, and `_` are
preserved. The sanitizer uses the conservative `[A-Za-z0-9 _-]` set; this is
a defensive policy, not a claim about every printable character. The captured
catalog has no other character outside that set.

The user chose to normalize the name the same way as `dry.level`. The catalog
keeps `R&B` as provenance; `FactoryPreset::restore_name()` maps unsupported
characters to spaces, and `factory_restore` uses `R B` for the `0x0032`
payload and the `Exact` name comparison. `FactoryRestoreResult.name` and
the desktop device preset list return the actual read-back, `R B`. Direct
`preset rename` is unchanged and still reports `EffectNotApplied` for `&`; it
does not silently rewrite a user-supplied name.

## Final hardware run (2026-12-04)

Script: `/tmp/opencode/factory-proof/final/full-proof.sh`, followed by
`final-check.sh`. The proof used the temporary `hardware_verified = true`
profile and the normalization code under review.

- Per-slot mutate/restore: 20/20 slots, `restore-<bank>-<preset>.json`
  reports `failed: null` and the expected name. Timings: min 8680 ms, max
  8906 ms, mean 8799.5 ms, total 175991 ms for 20 slots. Every slot stayed
  below the 600 s blocker.
- Bank 1 batch: `restore-bank-1.json` has 5 restored entries and
  `failed: null`; all five names and tones matched the normalized catalog.
- All-20 batch: `restore-all.json` has 20 restored entries and
  `failed: null`; the restored name list contains `R B` for 2:0 and `Photo`
  for 3:2. All 20 names and tones matched the normalized catalog.
- Timed idempotent batch re-runs on the current binary:
  `restore-bank-1-final.json` 5/5 in 46317 ms, `restore-all-final.json` 20/20
  in 190801 ms, both `failed: null`; followed by a 20/20 read-only check and
  a baseline restore that matched bank 0, `[0, 0, 0, 0]`.
- Final read-only check after the batch: 20/20 slots matched, including
  `3:2 dry.level = 100` and `2:0 name = R B`.
- Info identity/version, global settings (battery 4 -> 3 excluded), mixer,
  and the advertised BLE name matched the pre-run captures. `scan-after.json`
  was captured with the daemon stopped because `enya scan` refuses to run
  while connected; the NEXG SE entry is unchanged.
- Recovery was not needed in this run. The earlier failed 175 run and the
  failed 2:0 name run were recovered slot by slot; their artifacts are
  `recover-*.json` and the logs in `/tmp/opencode/factory-proof/final/`.

The full-proof script's `scan-after` step failed with `unavailable:
connected` before it reached the baseline restore. The final-check script
restored the baseline once and verified it, then ran the 20-slot read-only
check. The second baseline restore timed out when the guitar went to sleep.
After the guitar woke, `restore_baseline_selection` ran again and
`tone-set-after.json` matched `tone-set-before.json`: bank 0, presets
`[0, 0, 0, 0]`. A final read-only 20-slot check on the current binary passed
20/20, and the baseline was restored again. `hardware_verified = true` is
justified.

Safety: no `0x0002` was sent; no global, mixer, lamp, or BLE name write was
sent; the library was not touched. The only destructive writes were the 11
tone blocks and `0x0032` names for the 20 factory slots, plus the four
sentinel writes per slot.

## Task 11 checklist

- Date: 2026-12-04, final baseline read-back 2026-12-05.
- BLE name: `NEXG SE System`; model `ENYA_NEXG_SE`; firmware `V0.0.5`;
  boot `V1.0.0`; app `V1.0.4`; device id `BD60122496C8544B`. These match
  `factory-presets-meta.json`.
- Catalog source sha256:
  `29e9590e78112000a52170268f0accee5a18a9352acaa587159b3b975acc22d3`.
- Original 3:2 backup `nexg-se-proof-backup-3-2.json`, sha256
  `751765187001c1da285d6c6d526be4d65e98f31014281f018990e304d61f3a3c`,
  name `Photo`, `dry.level = 175`, deep-equals catalog slot 3:2.
- Clamped 3:2 backup `backup-3-2-clamped.json`, sha256
  `1a25d3a03ea99a9766a53c66c9aeec538dae78a610ef5c738b45a0a1750b081f`,
  deep-equals catalog slot 3:2 with `dry.level = 100`; name `Photo`.
- Photo restore output `restore-3-2.json`, sha256
  `e630eb2993e5e36a4f2cc1dc9d6b75a3c39b741792f79fd1c49d91be6e471e2d`,
  name `Photo`, `dry.level = 100`, `failed: null`.
- Raw select/rename frames, probe version/identity/active-state gate,
  sentinel writes, and read-backs are in the sections above.
- `Exact` result: all applicable fields matched. Disabled-block sentinels
  read back as `comp.attack = 10`, `delay.time = 500`, `octave.wet = 50`;
  `dry.level = 100`; `fx.type = 2`. Read-only types were 0
  (`guitar_eq`, `voice_eq`, `bt_eq`, `voice_reverb`); this is a pre-write
  guard, not a persistence proof.
- Timings: per-slot 8680-8906 ms, total 175991 ms for 20 slots; bank 1
  46317 ms; all 20 190801 ms. Every slot is far below the 600 s blocker.
- Failure recovery: not needed in the final run. The first 175 run and the
  2:0 name run were recovered slot by slot; their `recover-*.json` artifacts
  and logs are in `/tmp/opencode/factory-proof/final/`.
- Same physical device, command map, UUIDs, and chunk size as the existing
  `nexg2/0` proofs (`write-proof.md`, `tone-write-proof.md`,
  `preset-library-proof.md`, `state-reads-proof.md`).
- No `0x0002` was sent; no global, mixer, lamp, or BLE name write was sent;
  the library was not touched.
- The second-device mismatch path is covered by canned service tests only;
  no second physical device was available.
- Conclusion: the NEXG SE profile passes the pre-flip proof with the two
  documented normalizations (`dry.level` 100, 2:0 name `R B`), and
  `hardware_verified = true` is justified.
