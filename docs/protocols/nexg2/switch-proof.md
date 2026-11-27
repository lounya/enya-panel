# Sound console switch proof

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Firmware: `V0.0.5`, boot `V1.0.0`, app `V1.0.4`
- Date: 2026-11-27

The 18-byte sound console payload carries a write header in byte 0, not the
switch. The switch is a separate 4-byte setting: `switch`, `type`, `volume`
(`u16_be`), read with `0x1019` and written with `0x0019`.

## Official app

`NEXG2EffectLandView.w()` sends `0019` with `z(2, switch) + z(2, type) +
z(4, volume)`, so the payload is 4 bytes even though the outer string is hex.
`NEXG2SoundConsoleLandView.g()` sends `0020` with byte 0 hardcoded to `1` and
type/gt_in hardcoded to `0`, followed by seven `u16_be` channel levels. It never
uses the 18-byte payload to switch the console on or off.

## Hardware exchange

Initial read:

```
0x1019 -> 0x2019: 00 00 00 5A
```

Switch on, preserving type `0` and volume `90`:

```
0x0019 <- 01 00 00 5A
0x1019 -> 0x2019: 01 00 00 5A
```

Restore:

```
0x0019 <- 00 00 00 5A
0x1019 -> 0x2019: 00 00 00 5A
```

`0x0020` does not change the switch:

```
0x0019 read before: 00 00 00 5A
0x0020 <- 01 00 00 00 00 57 ... (line_out experiment)
echo/read 0x1020:  00 00 00 00 00 57 ...
0x1019 read after: 00 00 00 5A
```

An empty `0x0019` payload temporarily produced `01 00 00 00` (switch `1`,
type `0`, volume `0`). It was corrected back to `00 00 00 5A`; the service
always sends a full 4-byte payload.

## Service verification

After the service change, the daemon toggled `mixer.switch` on and off through
`set mixer.switch`; `state` reported `switch: 1` while on and kept `switch: 1`
through a `mixer.line_out` write. The channel returned to `100`, the switch to
`0`, and a raw `0x1019` read with the daemon stopped returned:

```
aa55000620190000005a66
frame: opcode=0x2019 payload=0000005a
```

Type `0` and volume `90` survived the cycle. The final state matched the
`/tmp/opencode/stage2-desktop-smoke-20261127-094540` baseline for tone set,
active state, mixer and all 20 preset names.

## Flag changes

- `get_sound_console_mode`: `0x1019`/`0x2019`, 4-byte response, fixture
  `0100005a`, `verified = true`.
- `set_sound_console_mode`: `0x0019`/`0x2019`, 4-byte request,
  `verified = false` (no captured write ack), `effect_verified = true`
  (read-back matched).
- `set_sound_console`: byte 0 is documented as a header. The read-back of
  `0x1020` is authoritative for `type`, `gt_in` and the channel levels only.
