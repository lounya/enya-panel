# Stage 3 parity matrix

Target: Enya NEXG SE, advertised as `NEXG2 System`, profile `nexg2/0`,
firmware `V0.0.5`, boot `V1.0.0`, app `V1.0.4`.

Every adjustable setting except OTA and cloud is in scope. A write is enabled
only when its spec is `effect_verified = true` and the connected device reports
`device_name = ENYA_NEXG_SE`.

## Proven controls

The proof is command-level: each write command was verified on hardware by
changing one field, reading the full payload back and restoring the baseline.
Rows that share a write command share that proof; the untouched fields are
carried by the same verified payload.

| Feature | Read | Write | Proof | Capability ids | Screen |
|---|---|---|---|---|---|
| Master volume (`0..16`, integer readout) | `0x1021` | `0x0021` | `settings-tools-proof.md` | `global.master_volume` | Settings |
| Screen light | `0x1021` | `0x0021` | `settings-tools-proof.md` | `global.screen_light` | Settings |
| Auto power off (`0/30/60/120`) | `0x1021` | `0x0021` | `settings-tools-proof.md` | `global.auto_close_time` | Settings |
| Language | `0x1021` | `0x0021` | `settings-tools-proof.md` | `global.language` | Settings |
| Tuner sound | `0x1021` | `0x0021` | `settings-tools-proof.md` | `global.tuner_sound` | Settings |
| Lamp mode | `0x1022` | `0x0022` | `settings-tools-proof.md` | `lamp.mode` | Settings |
| Lamp RGB | `0x1022` | `0x0022` | `settings-tools-proof.md` | `lamp.red`, `lamp.green`, `lamp.blue` | Settings |
| Guitar EQ switch | `0x1011` | `0x0011` | `tone-write-proof.md` | `tone.eq.guitar.switch` | Tone |
| Guitar EQ bands | `0x1011` | `0x0011` | `tone-write-proof.md` | `tone.eq.guitar.band0..band9` | Tone |
| Guitar EQ level | `0x1011` | `0x0011` | `tone-write-proof.md` | `tone.eq.guitar.level` | Tone |
| Voice EQ switch | `0x1026` | `0x0026` | `settings-tools-proof.md` | `tone.eq.voice.switch` | Tone |
| Voice EQ bands | `0x1026` | `0x0026` | `settings-tools-proof.md` | `tone.eq.voice.band0..band9` | Tone |
| Voice EQ level | `0x1026` | `0x0026` | `settings-tools-proof.md` | `tone.eq.voice.level` | Tone |
| BT EQ switch | `0x1027` | `0x0027` | `settings-tools-proof.md` | `tone.eq.bluetooth.switch` | Tone |
| BT EQ bands | `0x1027` | `0x0027` | `settings-tools-proof.md` | `tone.eq.bluetooth.band0..band9` | Tone |
| BT EQ level | `0x1027` | `0x0027` | `settings-tools-proof.md` | `tone.eq.bluetooth.level` | Tone |
| Voice reverb switch | `0x1025` | `0x0025` | `settings-tools-proof.md` | `tone.eq.voice_reverb.switch` | Tone |
| Voice reverb level | `0x1025` | `0x0025` | `settings-tools-proof.md` | `tone.eq.voice_reverb.level` | Tone |
| Comp switch and fields | `0x1012` | `0x0012` | `tone-write-proof.md` | `tone.effects.comp.*` | Tone |
| Dist switch and fields | `0x1013` | `0x0013` | `distortion-proof.md` | `tone.effects.dist.*` | Tone |
| Octave switch and fields | `0x1014` | `0x0014` | `tone-write-proof.md` | `tone.effects.octave.*` | Tone |
| FX switch and fields | `0x1015` | `0x0015` | `tone-write-proof.md` | `tone.effects.fx.*` | Tone |
| Dry switch and level | `0x1016` | `0x0016` | `tone-write-proof.md` | `tone.effects.dry.*` | Tone |
| Delay switch and fields | `0x1017` | `0x0017` | `tone-write-proof.md` | `tone.effects.delay.*` | Tone |
| Reverb switch and fields | `0x1018` | `0x0018` | `tone-write-proof.md` | `tone.effects.reverb.*` | Tone |
| Clone EQ gains | `0x101A` | `0x001A` | `clone-eq-proof.md` | `tone.eq.clone.gain0..gain19` | Tone clone tab |

Persistence: all seven effect blocks (`comp`, `dist`, `octave`, `fx`, `dry`,
`delay`, `reverb`) survived one power cycle on 2026-11-28. See
`persistence-proof.md`.

## Read-only controls

| Feature | Read | Evidence | Capability ids | Screen |
|---|---|---|---|---|
| Battery | `0x1021` | hardware read | `global.battery` | Device, Settings |
| Guitar EQ type | `0x1011` | `app-labels.md` | `tone.eq.guitar.type` | Tone |
| Voice EQ type | `0x1026` | `app-labels.md` | `tone.eq.voice.type` | Tone |
| BT EQ type | `0x1027` | `app-labels.md` | `tone.eq.bluetooth.type` | Tone |
| Voice reverb type | `0x1025` | `app-labels.md` | `tone.eq.voice_reverb.type` | Tone |
| Clone frequencies | `0x101A` | `clone-eq-proof.md` | `tone.eq.clone.freq0..freq19` | Tone clone tab |
| Wireless footswitch and mic status | `0x1024` | stage 2 | `device.wireless_fs`, `device.wireless_mic` | Settings |

The EQ and voice-reverb `type` fields stay read-only because the official app
has no control that changes them, and the write path preserves the current
type when another field changes.

## Enums

| Feature | Values | Evidence |
|---|---|---|
| FX type | `0` Chorus, `1` Tremolo, `2` Wah, `3` Vibrato | `app-labels.md` |
| Delay type | `0` Pure, `1` Reverse | `app-labels.md` |
| Reverb type | `0` Hall, `1` Church | `app-labels.md` |
| Lamp mode | `0` Close, `1` Monochrome mode, `2` Gradient mode, `3` Breathing mode, `4` Breathe with Gradient mode | `app-labels.md` |
| Global language | `0` English, `1` Chinese | design |
| Global tuner sound | `0` Silent, `1` Beep, `2` Vocal | `app-labels.md` |
| Auto power off | `0` Off, `30`, `60`, `120` minutes | `app-labels.md`, `settings-tools-proof.md` |
| Drum style | `0..43`, labels pending | not applicable on NEXG SE |

## Unverified or excluded

| Feature | Command | Reason |
|---|---|---|
| Tools writes | `0x0028` | Not supported on the NEXG SE: the model has no drum machine or onboard looper. The official app sends the same 7-byte frame after `0x0023` `0200`, and modes `0`, `2` and `5` do not change the result. The Tools screen is hidden; `enya tools` stays for diagnostics. See `settings-tools-proof.md`. |
| Wireless pairing | `0x0024` | Not testable on this unit: no FS/mic is paired (`fs_status = 0`, `mic_status = 0`). The command stays `verified = false`, `effect_verified = false` and the control stays hidden. Revisit when an FS/mic is available. |
| Factory reset | `0x0002` | Excluded from v1 until a full backup and restore exists. |
| `set_active_state` | `0x0004` / `0x2004` | `effect_verified = true`, `verified = false` because the raw write-ack `0x2004` shape is not captured. Not exposed in the UI or API: activation is a prerequisite, and deactivation is destructive without a recovery plan. Revisit when the write-ack is isolated and a recovery plan exists. |
| Drum pad keys | `0x0028` with `board_key` 1/2/4/8 | Not supported on the NEXG SE for the same reason as tools writes. |
| Drum-style labels | none | Not applicable on the NEXG SE; the 44 names are only needed if tools support returns. |

## Payload notes

- FX types 1 and 2 use the 8-byte form. The device echoes 10 bytes, but accepts
  and applies the 8-byte payload. Task 16 is not needed.
- FX type changes send zeros in the new type's value slots. The hardware does
  not preserve per-type values, so the Task 12 zeroing path stands.
- Global writes send five bytes plus a zero battery byte. The read-back keeps
  the real battery.
- Tools BPM is a wire value: UI = wire + 40, range 0..220 wire.
- Clone EQ is 82 bytes: switch, type, 20 big-endian u16 frequencies, 20
  big-endian u16 gains.
