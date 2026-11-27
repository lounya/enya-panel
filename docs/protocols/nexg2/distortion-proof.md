# Distortion effect proof

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-27

The distortion block is read with `0x1013` and written with `0x0013`. The
payload is 10 bytes: `switch u8`, `type u8`, `level u16_be`, `gain u16_be`,
`tone u16_be`, `mix u16_be`. The write was accepted and read back; the change
survived a bank switch and was restored to the original payload.

## Official app

`NEXG2EffectLandView.u()` sends `0013` with `z(2, switch) + z(2, 0) +
z(4, level) + z(4, gain) + z(4, tone) + z(4, mix)`. The same view defines the
DIST knob maximums as `{100, 100, 100, 100}`, so `gain`, `tone`, `level` and
`mix` are 0..100. The UI setting array is `[switch, gain, tone, level, mix]`,
which is not the wire order.

`T4/k0.java` parses `0x2013` from the same wire order: `switch`, `type`,
`level`, `gain`, `tone`, `mix`.

## Hardware exchange

Baseline read on bank 0, preset 0 (`Dread`):

```
0x1013 -> 0x2013: 00 00 000A 001E 0032 0064
                  switch 0, type 0, level 10, gain 30, tone 50, mix 100
```

Only `gain` was changed, `30 -> 40`:

```
0x0013 <- 00 00 000A 0028 0032 0064
0x2013 -> 00 00 000A 0028 0032 0064
0x1013 -> 0x2013: 00 00 000A 0028 0032 0064
```

Preset scope check:

```
0x0031 <- 02 00 00 02 00        (bank 2, preset 2, "Wah")
0x1013 -> 00 00 000A 001E 0032 0064
0x0031 <- 00 00 00 02 00        (back to bank 0, preset 0)
0x1013 -> 00 00 000A 0028 0032 0064
```

The gain edit survived the bank switch and did not leak into the other preset.
A rock preset has different values, so the block is part of the preset, not a
global setting:

```
0x0031 <- 01 00 00 02 00        (bank 1, preset 0, "Solo")
0x1013 -> 01 00 0064 0041 0019 0064
          switch 1, type 0, level 100, gain 65, tone 25, mix 100
```

Restore and final read:

```
0x0013 <- 00 00 000A 001E 0032 0064
0x2013 -> 00 00 000A 001E 0032 0064
0x1013 -> 0x2013: 00 00 000A 001E 0032 0064
```

The 20 preset names, tone set `0:[0,0,2,0]`, active state and mixer state
matched the pre-test snapshot after the run. Only the battery level moved
(`3 -> 2`).

## Caveats

- The edit was made while the DIST switch was off. An audible change needs
  `switch = 1`; that path was not played through an amp in this run.
- Power-cycle persistence was not tested. The edit survived a bank switch
  while the guitar stayed powered.
- Only `0x1013`/`0x0013` was written. The other effect reads (`0x1011`,
  `0x1012`, `0x1014`..`0x1018`, `0x101A`) were captured read-only and are not
  decoded here.
- The commands are not yet wired into `commands.toml` or the service.

Raw transcripts: `/tmp/opencode/effect-dist-20261127-140304`.
