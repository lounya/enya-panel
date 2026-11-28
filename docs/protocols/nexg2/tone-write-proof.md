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
and `effect_verified = true`. The remaining tone writes (FX, delay, reverb)
were proven separately in the sections below.

## FX

Baseline `0x1015`:

```
00 00 0032 003C 000D 004B
```

Decoded: switch 0, type 0, pre_delay 50, level 60, depth 13, rate 75.

### Type cycle

The type-change writes used the service's zeroing payload for the target type.
Each write was accepted and echoed on `0x2015`.

| Transition | tx bytes | tx payload | read-back `0x1015` |
|---|---|---|---|
| 0 -> 1 | 8 | `00 01 0000 0000 0000` | `00 01 0000 0000 0000 0064` |
| 1 -> 2 | 8 | `00 02 0000 0000 0000` | `00 02 0000 0000 0000 0064` |
| 2 -> 3 | 10 | `00 03 0000 0000 0000 0000` | `00 03 0000 0000 0000 0000` |
| 3 -> 0 | 10 | `00 00 0000 0000 0000 0000` | `00 00 0000 0000 0000 0000` |

The type 1 and 2 responses are 10 bytes even though the write is 8 bytes; the
trailing `0x0064` is not part of the type 1/2 value slots. The read-back showed
zeros in the target slots, not the previous type's depth and rate, so the
device does not preserve per-type values and the Task 12 zeroing path stands.
The type 0 baseline was written back and read back unchanged.

### Depth per type

| Type | Write payload | Read-back | Restored |
|---|---|---|---|
| 0 | `00 00 0032 003C 000E 004B` | depth 14, rate 75 | `00 00 0032 003C 000D 004B` |
| 1 | `00 01 0001 0000 0000` | depth 1, rate 0 | `00 01 0000 0000 0000` |
| 2 | `00 02 0001 0000 0000` | depth 1, rate 0 | `00 02 0000 0000 0000` |
| 3 | `00 03 0000 0000 0001 0000` | depth 1 | `00 03 0000 0000 0000 0000` |

Types 1 and 2 accept the 8-byte form. The device echoes 10 bytes, but the
encoder's 8-byte payload is accepted and read back. Task 16 is not needed.

## Delay

Baseline `0x1017`:

```
00 00 01F4 0028 001E
```

Decoded: switch 0, type 0, time 500, feedback 40, level 30.

Write `0x0017`, time `500 -> 501`:

```
tx: aa55000a0017000001f50028001ea2
rx: aa55000a2017000001f50028001e82
```

Read-back `0x1017` returned time 501, feedback 40, level 30.

Restore `0x0017`:

```
tx: aa55000a0017000001f40028001ea3
rx: aa55000a2017000001f40028001e83
```

Read-back `0x1017` matched the baseline.

## Reverb

Baseline `0x1018`:

```
01 01 003C 0014 005A 001E 003C
```

Decoded: switch 1, type 1, decay 60, pre_delay 20, lp 90, hp 30, level 60.

Write `0x0018`, decay `60 -> 61`:

```
tx: aa55000e00180101003d0014005a001e003cd2
rx: aa55000e20180101003d0014005a001e003cb2
```

Read-back `0x1018` returned decay 61, pre_delay 20, lp 90, hp 30, level 60.

Restore `0x0018`:

```
tx: aa55000e00180101003c0014005a001e003cd3
rx: aa55000e20180101003c0014005a001e003cb3
```

Read-back `0x1018` matched the baseline.

## Raw FX frames

```
tx: aa55000a00150001000000000000df
rx: aa55000c20150001000000000000006459
tx: aa55000a00150002000000000000de
rx: aa55000c20150002000000000000006458
tx: aa55000c001500030000000000000000db
rx: aa55000c201500030000000000000000bb
tx: aa55000c001500000000000000000000de
rx: aa55000c201500000000000000000000be
tx: aa55000c001500000032003c000d004b18
rx: aa55000c201500000032003c000d004bf8
tx: aa55000c001500000032003c000e004b17
rx: aa55000c201500000032003c000e004bf7
tx: aa55000c001500000032003c000d004b18
rx: aa55000c201500000032003c000d004bf8
tx: aa55000a00150001000000000000df
rx: aa55000c20150001000000000000006459
tx: aa55000a00150001000100000000de
rx: aa55000c20150001000100000000006458
tx: aa55000a00150001000000000000df
rx: aa55000c20150001000000000000006459
tx: aa55000a00150002000000000000de
rx: aa55000c20150002000000000000006458
tx: aa55000a00150002000100000000dd
rx: aa55000c20150002000100000000006457
tx: aa55000a00150002000000000000de
rx: aa55000c20150002000000000000006458
tx: aa55000c001500030000000000000000db
rx: aa55000c201500030000000000000000bb
tx: aa55000c001500030000000000010000da
rx: aa55000c201500030000000000010000ba
tx: aa55000c001500030000000000000000db
rx: aa55000c201500030000000000000000bb
tx: aa55000c001500000032003c000d004b18
rx: aa55000c201500000032003c000d004bf8
```

`set_fx`, `set_delay` and `set_reverb` are `verified = true` and
`effect_verified = true`. Task 16 is not needed because the device accepts the
8-byte FX form for types 1 and 2.
