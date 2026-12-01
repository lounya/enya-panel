# Library editor hardware proof

Date: 2026-12-01 (captures at 07:03-07:09 UTC).
Model: Enya NEXG SE, advertised name `NEXG2 System`, profile `nexg2/0`.
Firmware: `V0.0.5`, boot `V1.0.0`, device app `V1.0.4`, run mode `A`.
Device id: `hci0/dev_F8_42_86_79_D7_F0`.
Protocol id: `BD60122496C8544B`.
Build: branch `feat/library-tone-editor` at `8f91862`; the full gate was green before the run.
Database: throwaway SQLite at `/tmp/opencode/library-editor-hardware.hJ7NY8/library.sqlite3`. The captures are not committed.

## Scope

Tested: create a local library preset, edit its tone locally, push it to slot 1:2 (UI 2:3), listen to it, restore the slot name and tone from the baseline pull, restore the selected and active slots, and restart the real daemon.

Not tested here: the desktop UI itself; the shared editor's unit, Vitest, and Playwright coverage is the UI evidence. No desktop app or other client was open during the run, and `DEFAULT_SOCK` did not reappear.

## Baseline

```
tone_set: bank 1 presets [0, 0, 2, 0]
active slot: 1:0
names bank 1: Solo, Crunch, Riff, Country, Endless
```

Baseline pull id: `16490c59-935f-44c4-9fa5-6960a642c217`, `captured_at` `2026-12-01T07:03:29Z`, source `{device_id: "hci0/dev_F8_42_86_79_D7_F0", device_name: "NEXG2 System", bank: 1, preset: 2}`.

Tone capture:

```
4a4e7fe089f4ee442d018f2bad05fc42c95bfb3756572a88e14e744f080e698d  tone-slot.json
```

Worker before the proof: database `/home/lounya/.local/share/enya-panel/enya.sqlite3`, socket `/run/user/1000/enya-control.sock`, `worker-library-before.json` sha256 `f03196a207e37955c939c68533aea3e86d7cc2a6fb29d17c9a57065e653980dd`.

`scan.json` found exactly one supported guitar: `NEXG2 System`, `hci0/dev_F8_42_86_79_D7_F0`, rssi -58.

## Create, update, push

```
enya library create --name "Proof 100329" --json
enya library get 437c14db-f664-4c7e-9dbd-d946a002620b --json
enya library update 437c14db-f664-4c7e-9dbd-d946a002620b --tone edited.json --json
enya preset push --id 437c14db-f664-4c7e-9dbd-d946a002620b \
  --bank 1 --preset 2 --allow-destructive --json
```

Created id `437c14db-f664-4c7e-9dbd-d946a002620b`, name `Proof 100329`. The edited tone set `guitar_eq.switch = 1`, `reverb.switch = 1`, `reverb.level = 55`; the pushed result and the live `tone` read both returned those values. The slot name after push is `Proof 100329`.

The four automated checks passed: push result bank 1/preset 2/name, push result tone, live tone, and slot name.

## Listen

The slot was left on `Proof 100329` for the listening check. The user played the guitar and confirmed the tone was not quiet. This is the neutral-tone check from the plan.

## Restore

```
enya preset push --id 16490c59-935f-44c4-9fa5-6960a642c217 \
  --bank 1 --preset 2 --allow-destructive --json
enya tone --json
enya preset rename --bank 1 --preset 2 --name=Riff --allow-destructive
enya presets --json
enya preset select --bank 1 --preset 0
enya preset select --bank 1 --preset 0
enya get preset.tone_set --json
```

Restore result: bank 1, preset 2, name `Riff`. `tone-restored.json` sha256 `4a4e7fe089f4ee442d018f2bad05fc42c95bfb3756572a88e14e744f080e698d` equals `tone-slot.json`. `names-restored.json` sha256 `34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58` equals `names-before.json`. `tone-set-restored.json` sha256 `104070f945dfa8788c6c9624f788288edfff037381559851f72ad6f27c64d4de` equals `tone-set-before.json`. The active slot is back on 1:0. The normalized tone comparison and both `cmp` checks passed.

## Restore guard

The guard was armed before the baseline pull and stayed armed through the restore. It fired on the final environment check, not on a guitar restore:

```
restore-on-error.status: 1
restore-on-error.log: empty
restore-on-error.json: absent
tone-on-error.json: absent
```

Status 1 means all required guitar restorations passed, but the environment check failed. The failure was the `info --device` immediately after the test daemon stopped and the real worker restarted: it returned `daemon error DeviceNotFound: device not found` while the guitar was still re-advertising. The test database and `restore-on-error.manual` were left in place; the worker was restarted.

`restore-on-error.json` and `tone-on-error.json` are absent because the guard's guitar-restore block did not run: `RESTORED=1` was already set after the successful tone, name, and `tone_set` comparisons. The guard only had to restart the worker and check the environment. No ERR/INT/TERM/HUP signal was exercised; no signals were sent.

Manual re-check after the guitar re-advertised:

```
enya info --device hci0/dev_F8_42_86_79_D7_F0 --json
```

`info-after-manual.json` sha256 `2d9a3753162d41f0acdf126c9ba0d5a5981f07421f4d612a7b40389433b69396`; protocol id `BD60122496C8544B`, app `V1.0.4`. The worker was running on `/home/lounya/.local/share/enya-panel/enya.sqlite3` (pid 3607007); `worker-library-after.json` sha256 `f03196a207e37955c939c68533aea3e86d7cc2a6fb29d17c9a57065e653980dd` equals the before capture; `names-after-worker.json` sha256 `34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58` and `tone-set-after-worker.json` sha256 `104070f945dfa8788c6c9624f788288edfff037381559851f72ad6f27c64d4de` equal the before captures.

## Finding

The proof's final `info --device` runs immediately after the worker restart and can race the guitar's BLE re-advertisement. The guitar is restored correctly; the check is flaky, not the product. A future proof run should retry `info --device` for a few seconds before declaring the environment check failed. No code change was needed for this proof.

## Captures

`sha256sum` of the proof artifacts in the worktree root:

```
f03196a207e37955c939c68533aea3e86d7cc2a6fb29d17c9a57065e653980dd  worker-library-before.json
f03196a207e37955c939c68533aea3e86d7cc2a6fb29d17c9a57065e653980dd  worker-library-after.json
4a4e7fe089f4ee442d018f2bad05fc42c95bfb3756572a88e14e744f080e698d  tone-slot.json
4a4e7fe089f4ee442d018f2bad05fc42c95bfb3756572a88e14e744f080e698d  tone-restored.json
34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58  names-before.json
34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58  names-restored.json
34c005170f767b3c2abd4ecada97828e466d792dd44c80dae9ecc7491439cb58  names-after-worker.json
104070f945dfa8788c6c9624f788288edfff037381559851f72ad6f27c64d4de  tone-set-before.json
104070f945dfa8788c6c9624f788288edfff037381559851f72ad6f27c64d4de  tone-set-restored.json
104070f945dfa8788c6c9624f788288edfff037381559851f72ad6f27c64d4de  tone-set-after-worker.json
99ddd1a100e23d0090faa31f3fc93646e3d5bb7d75d0faeda4da4465875acbcd  created.json
2512396c9c8cfdc94e1ab41ae3b9c9afe4c5abbc945865e4797037257ae558f1  edited.json
2512396c9c8cfdc94e1ab41ae3b9c9afe4c5abbc945865e4797037257ae558f1  tone-after-push.json
b15d2b8f8ccc84509739b860244d46568e26b17deb8c2dc8b06f3714223e0e5a  updated.json
b4cbdc448ffeaad3df0322a66366d5ae8dcd838715a72d88c9d1d5b9616c038f  push.json
84ec67a64dbed7c67dba2c7052294f8683fedd2673d42786c77c589fa10fdf97  names-after-push.json
78a9474775de27655df30f3bb1f7f30bcc4e237991d095faa359766673863ae5  restore.json
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  restore-on-error.log
b712a47ecb849ae01c92c0fee0955553912d37e61f5e0f9faa3a7ccfbbc485f6  restore-on-error.manual
50effe222e8455b3dc2567b6e122785eed5af4a69a891c56bbd8a169d4ab305a  info-before.json
2d9a3753162d41f0acdf126c9ba0d5a5981f07421f4d612a7b40389433b69396  info-after-manual.json
bc50e22ecce2909b2c0393bd583d25f20fdab5ccd2f816d89221e4a947be00fe  worker-status-before.json
819cff84a8c1161f5aa42f00528c27644215147d91ba251f911f45f50cc80c12  worker-status-after.json
90d325c9500ad53627fd47397058e56f2f2dbb8dd97597232f1706359bbcf5d6  scan.json
```

`info-after.json` is empty because the first `info` failed; `info-after-manual.json` is the successful re-check. `tone-on-error.json` and `restore-on-error.json` are absent, as explained above. The test database and `restore-on-error.manual` remain at `/tmp/opencode/library-editor-hardware.hJ7NY8` for manual retry, per status 1.
