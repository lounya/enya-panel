# Stage 3 desktop smoke

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-28

The Tauri app was started with `npx tauri dev` and driven through the AT-SPI
accessibility tree. The Connect screen spawned the daemon at
`/run/user/1000/enya-control.sock`, scanned, found the single supported device
and auto-connected. The daemon reported the connected device as
`hci0/dev_F8_42_86_79_D7_F0`.

## Settings

The master volume slider moved `8 -> 9`. `enya state` then reported
`master_volume: 9` with `battery: 4` unchanged. The slider was moved back to 8
and `enya state` reported `master_volume: 8`. No other settings were touched.

## Tone

On the Guitar tab the Band 1 slider moved `10 -> 11`. `enya tone` then reported
`tone.guitar_eq.bands [11, 10, 10, 13, 8, 13, 10, 10, 9, 5]`. The slider was
moved back to 10 and `enya tone` reported
`tone.guitar_eq.bands [10, 10, 10, 13, 8, 13, 10, 10, 9, 5]`.

## Tools

At smoke time the Tools screen rendered Drum follow, Drum switch, Drum style,
Drum volume, BPM and Loop volume, and every one of them reported
`enabled=false` through AT-SPI. The later decompile and mode experiments showed
the NEXG SE has no drum machine or onboard looper and ignores every `0x0028`
write, so the Tools screen is now hidden for the SE. `enya tools` stayed at
`drum_follow 1`, `drum_switch 1`, `drum_style 0`, `bpm 80 (120 BPM)`,
`loop_volume 12`, `drum_volume 14` and remains available for diagnostics.

## Result

The Settings and Tone write paths work end to end through the desktop app, and
the read-back matches the hardware. Tools are not part of the SE feature set.
