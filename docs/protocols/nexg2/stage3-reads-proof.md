# NEXG SE stage 3 read proof

Hardware-gated. Requires a powered NEXG SE and a free control connection. The official app must be disconnected: the guitar accepts one control connection at a time.

- Date: 2026-11-27
- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Firmware: V0.0.5
- Profile: `nexg2/0`
- Tool: `enya-probe write-raw --wait-ms 2500`
- Scope: read-only. No writes were sent.

## Raw reads

Baseline tone reads, bank 0 preset 0 (`Dread`), before the DIST experiment:

```
0x1011 -> tx: aa5500021011dc
          rx: aa55001a20110100000a000a000a000d0008000d000a000a00090005003c15

0x1012 -> tx: aa5500021012db
          rx: aa55000e20120000000a000a00320005003242

0x1013 -> tx: aa5500021013da
          rx: aa55000c20130000000a001e0032006402

0x1014 -> tx: aa5500021014d9
          rx: aa55000820140000006400322d

0x1015 -> tx: aa5500021015d8
          rx: aa55000c201500000032003c000d004bf8

0x1016 -> tx: aa5500021016d7
          rx: aa5500062016010000645e

0x1017 -> tx: aa5500021017d6
          rx: aa55000a2017000001f40028001e83

0x1018 -> tx: aa5500021018d5
          rx: aa55000e20180101003c0014005a001e003cb3

0x101A -> tx: aa550002101ad3
          rx: aa550054201a0000001f002c003f0058007d00b400fa016301f402c603e8057807d00af00fa015e01f402c243e8055f0000c000c000c000b000b000b000a000d000d000e000d000c000c000a000d000b000a0009000b000bcd
```

Device and settings reads:

```
0x1021 -> tx: aa5500021021cc
          rx: aa5500082021083c1e00010251

0x1022 -> tx: aa5500021022cb
          rx: aa550006202200ff4c6c00

0x1024 -> tx: aa5500021024c9
          rx: aa55000420240000b7

0x1025 -> tx: aa5500021025c8
          rx: aa55000620250100003281

0x1026 -> tx: aa5500021026c7
          rx: aa55001a202601000007000c000d000c000a0009000a00080009000a003cfe

0x1027 -> tx: aa5500021027c6
          rx: aa55001a20270100000c000c000c000c000c000c000c000c000c000c003ce9

0x1028 -> tx: aa5500021028c5
          rx: aa55000a2028010100500c0e000041

0x1029 -> tx: aa5500021029c4
          rx: aa550003202900b3
```

## Decoded payloads

### Tone

| Opcode | Payload | Decoded |
|---|---|---|
| `0x2011` | `01 00 000a 000a 000a 000d 0008 000d 000a 000a 0009 0005 003c` | switch `1`, type `0`, bands `10,10,10,13,8,13,10,10,9,5`, level `60` |
| `0x2012` | `00 00 000a 000a 0032 0005 0032` | switch `0`, attack `10`, release `10`, level `50`, ratio `5`, threshold `50` |
| `0x2013` | `00 00 000a 001e 0032 0064` | switch `0`, level `10`, gain `30`, tone `50`, mix `100` |
| `0x2014` | `00 00 0064 0032` | switch `0`, dry `100`, wet `50` |
| `0x2015` | `00 00 0032 003c 000d 004b` | switch `0`, type `0`, pre_delay `50`, level `60`, depth0 `13`, rate0 `75` |
| `0x2016` | `01 00 0064` | switch `1`, level `100` |
| `0x2017` | `00 00 01f4 0028 001e` | switch `0`, type `0`, time `500`, feedback `40`, level `30` |
| `0x2018` | `01 01 003c 0014 005a 001e 003c` | switch `1`, type `1`, decay `60`, pre_delay `20`, lp `90`, hp `30`, level `60` |
| `0x201A` | `00 00` + 20 freqs + 20 gains | switch `0`, type `0`, clone curve below |

Clone EQ payload is 82 bytes: 2 header bytes, 20 big-endian frequencies, 20 big-endian gains.

Frequencies: `31,44,63,88,125,180,250,355,500,710,1000,1400,2000,2800,4000,5600,8000,11300,16000,22000`.

Gains: `12,12,12,11,11,11,10,13,13,14,13,12,12,10,13,11,10,9,11,11`.

### Device and settings

| Opcode | Payload | Decoded |
|---|---|---|
| `0x2021` | `08 3c 1e 00 01 02` | master `8`, screen light `60`, auto close `30`, language `0`, tuner sound `1`, battery `2` |
| `0x2022` | `00 ff 4c 6c` | lamp mode `0`, red `255`, green `76`, blue `108` |
| `0x2024` | `00 00` | fs status `0`, mic status `0` |
| `0x2025` | `01 00 0032` | switch `1`, type `0`, level `50` |
| `0x2026` | `01 00 0007 000c 000d 000c 000a 0009 000a 0008 0009 000a 003c` | switch `1`, type `0`, bands `7,12,13,12,10,9,10,8,9,10`, level `60` |
| `0x2027` | `01 00 000c 000c 000c 000c 000c 000c 000c 000c 000c 000c 003c` | switch `1`, type `0`, bands all `12`, level `60` |
| `0x2028` | `01 01 00 50 0c 0e 00 00` | follow `1`, switch `1`, style `0`, bpm wire `80` (UI `120`), loop volume `12`, drum volume `14`, reserved `0`, ft_status `0` |
| `0x2029` | `00` | reset status `0` |

## Notes

- `0x2028` BPM is offset by 40: the app's `getBpm()` returns `etBpm - 40` and `setDrumBpm()` adds 40. Wire `80` means UI `120`.
- `0x2011` band gains `10..13` are within the app's 0..24 band range. Level is a separate 0..100 field.
- `0x2018` confirms the wire order `decay, pre_delay, lp, hp, level`.
- `0x2015` type 0 confirms `pre_delay, level, depth0, rate0`.
- The DIST write experiment and restore transcript are in `distortion-proof.md`.

## Commands to mark verified

After this proof, the read side of `0x1011..0x1018`, `0x101A`, `0x1022`, `0x1025..0x1028` can set `verified = true` in `commands.toml`. At the time of the read proof the writes stayed `effect_verified = false`; later proof files mark the writes they exercised. `set_tools` and `set_wireless_pair` stay unverified.
