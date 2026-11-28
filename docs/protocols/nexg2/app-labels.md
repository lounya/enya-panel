# NEXG2 app labels

Source: Enya Music 4.3.1, package `com.enya.enyamusic.national`, version 4.3.1. Class names below are the decompiled names from that APK.

## Enum sources

| Control | Wire value | Label | Resource string | Source |
|---|---|---|---|---|
| FX `type` | `0` | Chorus | `effect_mod_filter_chorus` | `ModFltViewHolder$ModeType` CHORUS |
| FX `type` | `1` | Tremolo | `effect_mod_filter_tremolo` | `ModFltViewHolder$ModeType` TREMOLO |
| FX `type` | `2` | Wah | `effect_mod_filter_wah` | `ModFltViewHolder$ModeType` WAH |
| FX `type` | `3` | Vibrato | `effect_mod_filter_vibrato` | `ModFltViewHolder$ModeType` VIBRATO |
| Delay `type` | `0` | Pure | `effect_delay_pure` | `DelayViewHolder$ModeType` PURE |
| Delay `type` | `1` | Reverse | `effect_delay_reverse` | `DelayViewHolder$ModeType` REVERSE |
| Reverb `type` | `0` | Hall | `effect_reverb_hall` | `ReverbViewHolder$ModeType` HALL |
| Reverb `type` | `1` | Church | `effect_reverb_church` | `ReverbViewHolder$ModeType` CHURCH |

The manifest carries the same values as string enum options, so a write sends the wire value unchanged:

- `capability.tone.fx.type.0..3`
- `capability.tone.delay.type.0..1`
- `capability.tone.reverb.type.0..1`

## Read-only by app design

`tone.eq.guitar.type`, `tone.eq.voice.type`, `tone.eq.bluetooth.type` and `tone.eq.voice_reverb.type` stay readouts in the manifest.

- `NEXG2EqChildLandView` sets the EQ type from the device payload. The view has no type selector, so the app never writes a different type.
- The voice-reverb bean is set from the device payload the same way. The app has no control that changes it.
- The write path preserves the current type when any other field in the block changes, so leaving these leaves read-only does not block EQ or voice-reverb edits.

## Tuner sound

| Wire value | Label | Resource string | Source |
|---|---|---|---|
| `0` | Silent | `nexg2_global_tuner_set_jy` | `NEXG2TunerLandSetView`, `tvTuner3` |
| `1` | Beep | `nexg2_global_tuner_set_fm` | `NEXG2TunerLandSetView`, `tvTuner1` |
| `2` | Vocal | `nexg2_global_tuner_set_rs` | `NEXG2TunerLandSetView`, `tvTuner2` |

The layout order is Beep, Vocal, Silent; the click handlers map them to 1, 2, 0.
Do not map by layout order.

## Lamp mode

| Wire value | Label | Resource string | Source |
|---|---|---|---|
| `0` | Close | none | `NEXGLampMode.CLOSE`, `nameRes = -1` |
| `1` | Monochrome mode | `mute_guitar_lamp_mode_danse` | `NEXGLampMode.DANSE` |
| `2` | Gradient mode | `mute_guitar_lamp_mode_jianbian` | `NEXGLampMode.JIANBIAN` |
| `3` | Breathing mode | `mute_guitar_lamp_mode_huxi` | `NEXGLampMode.HUXI` |
| `4` | Breathe with Gradient mode | `mute_guitar_lamp_mode_jianbianhuxi` | `NEXGLampMode.JIANBIAN_HUXI` |

## Auto power off

| Wire value | Meaning | Source |
|---|---|---|
| `0` | Off | `Nexg2AutoCloseLandView.n0()` sets 0 when the switch is off |
| `30` | 30 minutes | `n0()` maps option 1 to 30 |
| `60` | 60 minutes | `n0()` maps option 2 to 60 |
| `120` | 120 minutes | `n0()` maps option 3 to 120 |
