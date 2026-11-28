# Tone write proof

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-28

Four tone blocks were written with `enya-probe write-raw
--allow-destructive`, read back with the matching `0x10xx` read, and restored
to the captured baseline. Every write was echoed on the matching `0x20xx`
opcode.

## Guitar EQ

Baseline `0x1011`:

```
01 00 000A 000A 000A 000D 0008 000D 000A 000A 0009 0005 003C
```

Decoded: switch 1, type 0, bands `[10, 10, 10, 13, 8, 13, 10, 10, 9, 5]`,
level 60.

Write `0x0011`, band 0 `10 -> 11`:

```
tx: aa55001a00110100000b000a000a000d0008000d000a000a00090005003c34
rx: aa55001a20110100000b000a000a000d0008000d000a000a00090005003c14
```

Read-back `0x1011` returned the same payload: band 0 11, all other bands and
level 60 unchanged.

Restore `0x0011`:

```
tx: aa55001a00110100000a000a000a000d0008000d000a000a00090005003c35
rx: aa55001a20110100000a000a000a000d0008000d000a000a00090005003c15
```

Read-back `0x1011` matched the baseline.

## Compressor

Baseline `0x1012`:

```
00 00 000A 000A 0032 0005 0032
```

Decoded: switch 0, attack 10, release 10, level 50, ratio 5, threshold 50.

Write `0x0012`, attack `10 -> 11`:

```
tx: aa55000e00120000000b000a00320005003261
rx: aa55000e20120000000b000a00320005003241
```

Read-back `0x1012` returned attack 11, release 10, level 50, ratio 5 and
threshold 50.

Restore `0x0012`:

```
tx: aa55000e00120000000a000a00320005003262
rx: aa55000e20120000000a000a00320005003242
```

Read-back `0x1012` matched the baseline.

## Octave

Baseline `0x1014`:

```
00 00 0064 0032
```

Decoded: switch 0, dry 100, wet 50.

Write `0x0014`, dry `100 -> 99`:

```
tx: aa55000800140000006300324e
rx: aa55000820140000006300322e
```

Read-back `0x1014` returned dry 99 and wet 50.

Restore `0x0014`:

```
tx: aa55000800140000006400324d
rx: aa55000820140000006400322d
```

Read-back `0x1014` matched the baseline.

## Dry

Baseline `0x1016`:

```
01 00 0064
```

Decoded: switch 1, level 100.

Write `0x0016`, level `100 -> 99`:

```
tx: aa5500060016010000637f
rx: aa5500062016010000635f
```

Read-back `0x1016` returned level 99 with switch 1.

Restore `0x0016`:

```
tx: aa5500060016010000647e
rx: aa5500062016010000645e
```

Read-back `0x1016` matched the baseline.

## Result

`set_guitar_eq`, `set_comp`, `set_octave` and `set_dry` are `verified = true`
and `effect_verified = true`. The remaining tone writes stay unverified until
their own proof runs.
