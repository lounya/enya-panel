# Preset library hardware proof

Date: 2026-11-30 (captures at 00:42 UTC).
Model: Enya NEXG SE, advertised name `NEXG2 System`, profile `nexg2/0`.
Firmware: `V0.0.5`, boot `V1.0.0`, device app `V1.0.4`, run mode `A`.
Device id: `BD60122496C8544B`.
Build: branch `feat/preset-library` at `a6911b2`; the full gate was green before the run.
Database: throwaway SQLite at `/tmp/opencode/preset-library-hardware/library.sqlite3`. The captures are not committed.

## Scope

Tested: library pull of slots 1:0 and 1:2, push of 1:0 into 1:2 with all 11 tone blocks and the slot rename, a switch away and back, restore of 1:2, name restore, and the active slot restore.

Not tested here: import/export, rename/copy/delete, and degraded mode; the automated tests cover them.

## Baseline

```
tone_set: bank 1 presets [0, 0, 2, 0]
active slot: 1:0
names bank 1: Solo, Crunch, Riff, Country, Endless
```

Tone captures:

```
41e5566a79b5843d686591ec7a29789315219cc4a0920240de8f74db67145dc5  tone-1-0.json
adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3  tone-1-2.json
```

## Pull

```
enya preset pull --bank 1 --preset 0 --json
enya preset pull --bank 1 --preset 2 --json
enya library list --json
```

Ids: 1:0 `6ea9d2a2-2f93-4e11-b1e7-7ca0b81fb7bf`, 1:2 `34cf6de5-0ba7-46d8-a89a-50c55c079be8`.

The pulled tones diffed clean against `tone-1-0.json` and `tone-1-2.json`. `source` was `{device_id: "hci0/dev_F8_42_86_79_D7_F0", device_name: "NEXG2 System", bank: 1, preset: 0}` and `preset: 2`; `captured_at` was `2026-11-30T00:42:46Z` and `2026-11-30T00:42:48Z`.

## Push

```
enya preset push --id 6ea9d2a2-2f93-4e11-b1e7-7ca0b81fb7bf \
  --bank 1 --preset 2 --allow-destructive --json
```

Result: bank 1, preset 2, name `Solo`.

The returned tone matched `pull-1-0.json` for every guaranteed field: `switch` always, other fields only for enabled blocks, and the four read-only types compared against the 1:2 capture. The service read back all 11 blocks before returning. `push.json` sha256 `83c8e9976a87c367eb7932430ba69c6343a86aade0e4eeed951a4a037709c0d0`.

## Persistence

```
enya preset select --bank 1 --preset 1
enya preset select --bank 1 --preset 2
enya tone --json
enya presets --json
```

`tone-after-push.json` sha256 `41e5566a79b5843d686591ec7a29789315219cc4a0920240de8f74db67145dc5` equals the 1:0 capture, and the slot name is `Solo`. A push that only applied a live tone would fail this check.

## Restore

```
enya preset push --id 34cf6de5-0ba7-46d8-a89a-50c55c079be8 \
  --bank 1 --preset 2 --allow-destructive --json
enya tone --json
```

`tone-restored.json` sha256 `adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3` equals the 1:2 capture. The four read-only types match `target-types.json` (all three type files share sha256 `c06082c1f127428bc6a199bf062a771adf16657d0f69193ffe52c9020a0db2e9`). The restore result name is `Riff`.

The name probe was attempted as planned:

```
enya daemon stop
enya-probe set preset.tone_name '1:2:Riff' --name "NEXG2 System" --allow-destructive
```

It failed with `Ble(Transport("Not Connected"))` after the daemon stop. The restore push had already renamed the slot to the pulled library name `Riff`, so no probe write was needed. The test daemon was restarted on the throwaway database, and:

```
enya presets --json
```

produced bank 1 names identical to `names-before.json` (both sha256 `34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58`). The active slot was then restored:

```
enya preset select --bank 1 --preset 0
get preset.tone_set -> bank 1 presets [0, 0, 2, 0]
```

The ERR restore guard was armed before the push and never fired, so no automatic restore ran. `restore-on-error.json` is empty from the failed first attempt described below.

## Hardware finding and fix

The first push attempt, on the unfixed build, failed at the push with `plan error: link failed: link is busy`. The guard's automatic restore push failed the same way. The slot was intact: `tone-1-2-after-failure.json` sha256 `adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3` equals `tone-1-2.json`, and `names-after-failure.json` sha256 `34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58` equals `names-before.json`. No tone or name write happened.

Root cause: `LinkTask::begin_write` returns `Busy` while `worker_busy` is set. A response notification can complete a read before the worker's `Written` event clears that flag. `execute_write` retried `Busy` only for non-fresh-state plans, so the push's slot select and block writes failed. `Busy` is rejected before the frame is sent, and every fresh-state plan is a single write step, so a retry is safe.

Fix: `a6911b2` retries `Busy` until `DEFAULT_WRITE_TIMEOUT` (5 s) for every plan. Regression test: `execute_write_retries_busy_for_a_fresh_state_plan`. The successful run above is on that build.

## Rebased rerun

After the API version bump to 5, the same procedure was repeated on `b6d1d84` with a separate capture directory, `/tmp/opencode/preset-library-hardware-rebased`.

- Ids: 1:0 `49ba2711-4404-4b5d-9e11-cdb2632d20ec`, 1:2 `dbd93d34-2671-4932-bfea-b60cfa8c1bbe`; `captured_at` `2026-11-30T00:49:48Z` and `2026-11-30T00:49:50Z`.
- Push result: bank 1, preset 2, name `Solo`; the pushed tone matched the pulled 1:0 tone for guaranteed fields, and the switch-away/back check matched.
- Restore result: bank 1, preset 2, name `Riff`; the restored tone matched the 1:2 capture for guaranteed fields.
- The key files are byte-identical to the first run: `tone-1-0.json` and `tone-after-push.json` `41e5566a79b5843d686591ec7a29789315219cc4a0920240de8f74db67145dc5`; `tone-1-2.json` and `tone-restored.json` `adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3`; `push.json` `83c8e9976a87c367eb7932430ba69c6343a86aade0e4eeed951a4a037709c0d0`; `restore-1-2.json` `78a9474775de27655df30f3bb1f7f30bcc4e237991d095faa359766673863ae5`; `names-before.json` and `names-restored.json` `34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58`.
- The probe name restore failed again with `Ble(Transport("Not Connected"))` after the daemon stop. The restore push had already restored `Riff`; the names diff was clean, and the active slot was back on 1:0. The full checksum list for this run is in the rebased directory's `sha256.txt`.

## Captures

`sha256sum /tmp/opencode/preset-library-hardware/*.json`:

```
dd233e6378ccaae414e813ea3bdc7349e28b7171b8f932bb5fa2eacfba24e2b6  capabilities.json
63de6cb2099c2bf49a9b5ad05fac3c4b59fae6384f2338a8a4a2125909a911df  info.json
b5004be9e860bbf969e9351ee9c50042106be7b42b870dcaadf7d95e518c54e2  library-before-push.json
34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58  names-after-failure.json
9516059fa00e420d2d5d6596f80c212d7c782515238afc4be1b9406a75158440  names-after-push.json
34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58  names-before.json
34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58  names-restored.json
793ce5a68c2ccbb8257f492391a34334ec631ebc3e0c5e98c150e8efdc7e65a3  pull-1-0.json
0c95783c1b03eb458e9a2992a1de00e0ee9ad8efb05e28e334591b7a0d22ec62  pull-1-2.json
83c8e9976a87c367eb7932430ba69c6343a86aade0e4eeed951a4a037709c0d0  push.json
c06082c1f127428bc6a199bf062a771adf16657d0f69193ffe52c9020a0db2e9  push-types.json
78a9474775de27655df30f3bb1f7f30bcc4e237991d095faa359766673863ae5  restore-1-2.json
c06082c1f127428bc6a199bf062a771adf16657d0f69193ffe52c9020a0db2e9  restored-types.json
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  restore-on-error.json
1354f0be32ebd8ab4eccd5f182c1fdef6fec63ec68dee50ce7bce94d21a1a1fd  status.json
c06082c1f127428bc6a199bf062a771adf16657d0f69193ffe52c9020a0db2e9  target-types.json
41e5566a79b5843d686591ec7a29789315219cc4a0920240de8f74db67145dc5  tone-1-0.json
adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3  tone-1-2-after-failure.json
adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3  tone-1-2.json
41e5566a79b5843d686591ec7a29789315219cc4a0920240de8f74db67145dc5  tone-after-push.json
adc7bb195e4e80f9981882f56c5300b6aea9afc8566f2af6f8f861a751c343b3  tone-restored.json
104070f945dfa8788c6c9624f788288edfff037381559851f72ad6f27c64d4de  tone-set-before.json
```

`tone-1-2-after-failure.json`, `names-after-failure.json`, and `restore-on-error.json` are evidence from the failed first attempt; the rest are from the successful run.
