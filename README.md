
# blink on attiny

This repository also holds the firmware of the starfish nodes (joystick and servo), see "Starfish nodes" below.

## Build

`cargo build`

## Flash

`avrdude -p t85 -c avrispmkII -U flash:w:target/avr-attiny85/debug/avr-attiny85.elf`

## Configure Speed

No matter which speed you select, remember to also adjust the timer to respect the setting:

```rust
let mut delay = Delay::<MHz8>::new();
```

**Factory default 1MHz prescaler**

`avrdude -p t85 -c avrispmkII -U lfuse:w:0x62:m`

**8 MHz**

`avrdude -p t85 -c avrispmkII -U lfuse:w:0xe2:m`

## Chip Interrogation

`-U lfuse:r:-:i`

# Starfish nodes (joystick and servo)

Firmware for the ATtiny85 nodes of the starfish bus, see the plan and the
decisions in [navigator64](../navigator64/README.md) and the wiring in
[navigator64/schematics/](../navigator64/schematics/). Each node is an I2C node
on the USI (SDA PB0, SCL PB2), its address is read from the EEPROM at startup.

| Binary | What it does | Reply to a read |
|--------|--------------|-----------------|
| `joystick_node` | Converts X (PB3, ADC3) and Y (PB4, ADC2) all the time | 3 bytes: status, X, Y |
| `servo_node` | Servo pulse on PB1 (Timer1), `0x01 SET angle` | 2 bytes: status, current angle |

`src/main.rs` is still the old blink example. Shared code is in `src/lib.rs`
(`usi_node.rs` is the I2C node, `eeprom.rs` reads the address).

**Nothing here has run on real hardware.** It builds; that is all that is
checked. See "Not verified" at the end.

Installing the tools (rustup, avr-gcc, avrdude, udev rules) on an old Debian
machine: [../navigator64/docs/INSTALL-debian.md](../navigator64/docs/INSTALL-debian.md).

## Build

The toolchain is pinned in `rust-toolchain` (nightly-2021-01-07 with `rust-src`,
same as blink64). The first `cargo build` installs it through rustup.

```
cargo build
cargo build --bin servo_node        # just one binary
```

The `[profile.dev]` has `opt-level = "s"` because the unoptimised blink example
did not fit the 512 bytes of RAM. Flash size of the nodes (debug build, with
avr-gcc 5.4): `servo_node` about 1.1 KB, `joystick_node` about 0.9 KB of 8 KB.

Output: `target/avr-attiny85/debug/{servo_node,joystick_node}.elf`

Intel hex, for copying to another machine:
`avr-objcopy -O ihex -R .eeprom target/avr-attiny85/debug/servo_node.elf servo_node.hex`

## Clock: 8 MHz is required

The USI interrupt handlers need an 8 MHz clock to keep up with a 100 kHz bus
(the factory setting is 1 MHz, which is too slow). Set the fuse once per chip:

`avrdude -p t85 -c avrispmkII -U lfuse:w:0xe2:m`

The first bus speed is 100 kHz (the dispatcher sets it). Whether 400 kHz works
with the USI clock stretching is open.

## EEPROM: set the address

The address of a node is one byte at EEPROM location 0 (7-bit address, valid
0x08 to 0x77). A blank chip reads 0xFF, then the node stays silent: no bus
traffic and no servo pulses.

Addresses of the first demo:

| Node | Address | EEPROM image |
|------|---------|--------------|
| joystick | 0x10 | `eeprom/node-0x10.hex` |
| servo 1 (follows X) | 0x20 | `eeprom/node-0x20.hex` |
| servo 2 (follows Y) | 0x21 | `eeprom/node-0x21.hex` |

Servo nodes 1 and 2 run the same `servo_node.elf`, only the image differs.

Other address:

`tools/eeprom-image.sh 0x22` writes `eeprom/node-0x22.hex` and `.bin`.

Without a file, avrdude can write the single byte directly:

`avrdude -p t85 -c avrispmkII -U eeprom:w:0x20:m`

Read it back: `avrdude -p t85 -c avrispmkII -U eeprom:r:-:h`

**A chip erase wipes the EEPROM.** `avrdude -U flash:w:...` erases the chip
first, so flash first and write the EEPROM after it. To keep the EEPROM over
re-flashing, program the EESAVE fuse once, the high fuse goes from the default
0xDF to 0xD7 (leave RSTDISBL and SPIEN alone):

`avrdude -p t85 -c avrispmkII -U hfuse:w:0xd7:m`

(Alternatively add `-D` to the flash command to skip the erase.)

## Flash one node

Joystick node:

```
avrdude -p t85 -c avrispmkII -U lfuse:w:0xe2:m
avrdude -p t85 -c avrispmkII -U flash:w:target/avr-attiny85/debug/joystick_node.elf
avrdude -p t85 -c avrispmkII -U eeprom:w:eeprom/node-0x10.hex:i
```

Servo node 1 (for servo node 2 use `node-0x21.hex`):

```
avrdude -p t85 -c avrispmkII -U lfuse:w:0xe2:m
avrdude -p t85 -c avrispmkII -U flash:w:target/avr-attiny85/debug/servo_node.elf
avrdude -p t85 -c avrispmkII -U eeprom:w:eeprom/node-0x20.hex:i
```

If avrdude cannot read the ELF, use the hex from the Build section:
`-U flash:w:servo_node.hex:i`.

## Messages

- Status byte (first byte of every reply): bit 0 READY, bit 1 BUSY, bit 2 ERROR.
- Joystick node: reply `status, X, Y` (8 bits each, 0-255). READY after the
  first conversion of both axes. It has no write commands; a write sets ERROR.
- Servo node: write `0x01, angle`; reply `status, current angle`. READY always
  (once the address is valid), BUSY while the servo is still moving to the
  target, ERROR after a write it did not understand.
- ERROR is cleared by the next poll, after it has been reported once.
- Servo pulse: 1.0 ms (angle 0) to 1.99 ms (angle 255) every 20.48 ms, 8 us
  steps (so about 125 distinct positions). The angle moves at most 16 per frame
  (0.33 s for the full travel). Constants are at the top of `src/bin/servo_node.rs`.
  A servo that needs 0.5 to 2.5 ms would need other constants, and an angle is
  not degrees: it is a position from one end of the pulse range to the other.

## Not verified

- No chip, servo or joystick was connected, and no emulator was available
  (simavr in Debian 12 is 1.6 and has no USI and no ATtiny85 Timer1), so the
  USI state machine, ADC readings and servo timing are untested. They follow
  Atmel's AVR312 USI I2C slave and the ATtiny85 datasheet register
  descriptions, written from memory.
- The vector table of `servo_node.elf` was checked in the disassembly: USI_START,
  USI_OVF, TIMER1_COMPA and TIMER1_OVF point to the handlers.

