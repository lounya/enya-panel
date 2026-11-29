# NEXG2 app reset behavior

Source: Enya Music 4.3.1, package `com.enya.enyamusic.national`, decompiled
with jadx 1.5.7 from `enya-music-4-3-1.xapk`. Class and line references are
from that decompile.

## EQ initialization

`com.enya.enyamusic.device.view.NEXG2EqChildLandView.g()` sets
`setProgress1..10("12")`. The slider label is
`"db:" + (progress - 12) + " Hz:" + rate`, so `12` is the neutral 0 dB
position.

This runs when the view is initialized, before preset values arrive. It is a
UI neutral, not a factory preset value. Hardware baselines carry per-preset
values:

- guitar EQ `[10, 10, 10, 13, 8, 13, 10, 10, 9, 5]`, `tone-write-proof.md`;
- voice EQ `[7, 12, 13, 12, 10, 9, 10, 8, 9, 10]`, `settings-tools-proof.md`;
- BT EQ `[12; 10]`, `settings-tools-proof.md`.

Consequence: EQ reset must return the value before the change, not `12`.

## Global reset

`com.enya.enyamusic.device.view.NEXG2GlobalSetLandView.l()` shows the confirm
dialog (`nexg2_list_reset` = "Reset", `nexg2_list_reset_tip` = "Reset now?").
The confirm callback in `NEXG2ListLandActivity.d.b()` calls `z9().s()`;
`T4/Q.s()` sends an empty payload with the constant `C3651m0.f66698f0`.

The opcode constant was not resolved, and the effect was not hardware
verified. The app does not expose per-control factory values.

Consequence: per-control reset writes individual, already verified commands.
It does not send the app's global reset command.

## Global defaults

The only values that are stable across the recorded sessions are
`screen_light = 60`, `auto_close_time = 30`, `language = 0`,
`tuner_sound = 1`. `master_volume` varied (`5, 7, 8, 9, 10, 11, 16`), so it
has no documented default. These four values are treated as documented
defaults, not as a proven factory payload.
