//! Starfish servo node (ATtiny85).
//!
//! I2C node on USI (SDA PB0, SCL PB2). The servo signal comes from PB1.
//! Command 0x01 SET + angle byte (0-255) sets the target angle.
//! Reply (2 bytes): status, current angle.
//!
//! Servo nodes A and B run this same firmware, only the address in EEPROM
//! (byte 0) differs. Blank or invalid EEPROM: the node stays silent, no
//! bus traffic and no servo pulses.
//!
//! Servo pulse: Timer1 runs at 8 MHz / 64 = 125 kHz, one tick is 8 us and
//! the 8-bit counter overflows every 2.048 ms. Ten overflows make one
//! frame (20.48 ms, about 49 Hz). At the start of a frame PB1 goes high
//! and the compare match of OCR1A takes it low again: 125 ticks (1.0 ms)
//! for angle 0 to 249 ticks (1.99 ms) for angle 255.
//!
//! The current angle follows the target by at most SLEW_PER_FRAME per
//! frame, so the servo does not jump. BUSY is set while it still moves.

#![no_std]
#![no_main]
#![feature(abi_avr_interrupt)]

extern crate panic_halt;

use attiny85_hal::pac::Peripherals;
use avr_attiny85::usi_node::{self, Application, REPLY_MAX};
use avr_attiny85::{eeprom, status};

const SERVO_PIN: u8 = 1 << 1; // PB1

const CMD_SET: u8 = 0x01;

// TCCR1: CS1 = 0111, prescaler 64, normal mode, no output compare pin
const TCCR1_PRESCALE_64: u8 = 0b0000_0111;
// TIMSK: OCIE1A (bit 6) and TOIE1 (bit 2)
const TIMSK_T1: u8 = (1 << 6) | (1 << 2);

const FRAME_OVERFLOWS: u8 = 10;
const PULSE_MIN_TICKS: u16 = 125; // 1.0 ms
const PULSE_SPAN_TICKS: u16 = 125; // angle 255 gives 1.99 ms
const SLEW_PER_FRAME: u8 = 16; // full travel in 16 frames, about 0.33 s

struct Servo {
    current: u8,
    target: u8,
    command: u8,
    error: bool,
    overflows: u8,
}

impl Servo {
    const fn new() -> Servo {
        Servo {
            current: 128,
            target: 128,
            command: 0,
            error: false,
            overflows: 0,
        }
    }

    fn status(&self) -> u8 {
        let mut s = status::READY;
        if self.current != self.target {
            s |= status::BUSY;
        }
        if self.error {
            s |= status::ERROR;
        }
        s
    }

    /// Timer1 overflow, every 2.048 ms.
    fn on_overflow(&mut self) {
        self.overflows += 1;
        if self.overflows < FRAME_OVERFLOWS {
            return;
        }
        self.overflows = 0;

        // move towards the target
        if self.current < self.target {
            let gap = self.target - self.current;
            self.current += if gap > SLEW_PER_FRAME { SLEW_PER_FRAME } else { gap };
        } else if self.current > self.target {
            let gap = self.current - self.target;
            self.current -= if gap > SLEW_PER_FRAME { SLEW_PER_FRAME } else { gap };
        }

        let ticks = PULSE_MIN_TICKS + (self.current as u16 * PULSE_SPAN_TICKS >> 8);
        let dp = unsafe { Peripherals::steal() };
        dp.TC1.ocr1a.write(|w| unsafe { w.bits(ticks as u8) });
        dp.PORTB
            .portb
            .modify(|r, w| unsafe { w.bits(r.bits() | SERVO_PIN) });
    }
}

impl Application for Servo {
    fn begin_write(&mut self) {
        self.command = 0;
    }

    fn write_byte(&mut self, index: u8, byte: u8) {
        match (index, self.command) {
            (0, _) => {
                if byte == CMD_SET {
                    self.command = byte;
                } else {
                    self.error = true;
                }
            }
            (1, CMD_SET) => {
                self.target = byte;
                self.error = false;
            }
            _ => self.error = true,
        }
    }

    fn begin_read(&mut self, reply: &mut [u8; REPLY_MAX]) -> usize {
        reply[0] = self.status();
        reply[1] = self.current;
        self.error = false; // reported now
        2
    }
}

static mut SERVO: Servo = Servo::new();

#[attiny85_hal::entry]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();

    if let Some(address) = eeprom::node_address(&dp.EEPROM) {
        // servo signal pin: output, low until the first frame starts
        dp.PORTB
            .portb
            .modify(|r, w| unsafe { w.bits(r.bits() & !SERVO_PIN) });
        dp.PORTB
            .ddrb
            .modify(|r, w| unsafe { w.bits(r.bits() | SERVO_PIN) });

        usi_node::init(address);

        dp.TC1.tccr1.write(|w| unsafe { w.bits(TCCR1_PRESCALE_64) });
        dp.TC1.timsk.write(|w| unsafe { w.bits(TIMSK_T1) });

        unsafe { avr_device::interrupt::enable() };
    }
    // else: blank or invalid EEPROM, no interrupts, nothing on the bus

    loop {
        avr_device::asm::nop();
    }
}

#[avr_device::interrupt(attiny85)]
fn USI_START() {
    unsafe { usi_node::on_start() }
}

#[avr_device::interrupt(attiny85)]
fn USI_OVF() {
    unsafe { usi_node::on_overflow(&mut SERVO) }
}

#[avr_device::interrupt(attiny85)]
fn TIMER1_OVF() {
    unsafe { SERVO.on_overflow() }
}

#[avr_device::interrupt(attiny85)]
fn TIMER1_COMPA() {
    let dp = unsafe { Peripherals::steal() };
    dp.PORTB
        .portb
        .modify(|r, w| unsafe { w.bits(r.bits() & !SERVO_PIN) });
}
