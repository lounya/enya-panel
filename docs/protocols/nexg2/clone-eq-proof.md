# Clone EQ proof

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-28

The clone block is read with `0x101A` and written with `0x001A`. The payload is
82 bytes: `switch u8`, `type u8`, 20 big-endian u16 frequencies, 20 big-endian
u16 gains.

## Baseline

Read `0x101A`:

```
0000001F002C003F0058007D00B400FA016301F402C603E8057807D00AF00FA015E01F402C243E8055F0000C000C000C000B000B000B000A000D000D000E000D000C000C000A000D000B000A0009000B000B
```

Decoded: switch 0, type 0.

Frequencies: `[31, 44, 63, 88, 125, 180, 250, 355, 500, 710, 1000, 1400,
2000, 2800, 4000, 5600, 8000, 11300, 16000, 22000]`.

Gains: `[12, 12, 12, 11, 11, 11, 10, 13, 13, 14, 13, 12, 12, 10, 13, 11, 10,
9, 11, 11]`.

## Write gain 0

Change gain 0 `12 -> 13` and send the full 82-byte payload:

```
tx: aa550054001a0000001f002c003f0058007d00b400fa016301f402c603e8057807d00af00fa015e01f402c243e8055f0000d000c000c000b000b000b000a000d000d000e000d000c000c000a000d000b000a0009000b000bec
rx: aa550054201a0000001f002c003f0058007d00b400fa016301f402c603e8057807d00af00fa015e01f402c243e8055f0000d000c000c000b000b000b000a000d000d000e000d000c000c000a000d000b000a0009000b000bcc
```

Read-back `0x101A` returned the same payload: gain 0 is 13, all other gains
and all 20 frequencies are unchanged.

## Restore

Write the baseline payload:

```
tx: aa550054001a0000001f002c003f0058007d00b400fa016301f402c603e8057807d00af00fa015e01f402c243e8055f0000c000c000c000b000b000b000a000d000d000e000d000c000c000a000d000b000a0009000b000bed
rx: aa550054201a0000001f002c003f0058007d00b400fa016301f402c603e8057807d00af00fa015e01f402c243e8055f0000c000c000c000b000b000b000a000d000d000e000d000c000c000a000d000b000a0009000b000bcd
```

Read-back `0x101A` matched the baseline.

## Result

`set_clone_eq` is `verified = true` and `effect_verified = true`.
