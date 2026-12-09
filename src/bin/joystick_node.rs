//! Starfish joystick node (ATtiny85).
//!
//! I2C node on USI (SDA PB0, SCL PB2). X wiper on PB3 (ADC3), Y wiper on
//! PB4 (ADC2), reference is VCC. The main loop converts both axes all the
//! time and keeps the latest values ready.
//!
//! Reply (3 bytes): status, X, Y, each axis scaled to 8 bits.
//! No write commands are defined; any write sets the ERROR bit until the
//! next poll has reported it.
//!
//! Address: EEPROM byte 0. Blank or invalid EEPROM: the node stays silent.

#![no_std]
#![no_main]
#![feature(abi_avr_interrupt)]

extern crate panic_halt;

use attiny85_hal::pac::Peripherals;
use avr_attiny85::usi_node::{self, Application, REPLY_MAX};
use avr_attiny85::{eeprom, status};

const ADMUX_X: u8 = 3; // PB3 = ADC3, REFS = VCC, right adjusted
const ADMUX_Y: u8 = 2; // PB4 = ADC2
const DIDR0_ADC3D_ADC2D: u8 = (1 << 4) | (1 << 3);
// ADEN, prescaler 64: 8 MHz / 64 = 125 kHz ADC clock
const ADCSRA_ENABLE_DIV64: u8 = (1 << 7) | 0b110;
const ADCSRA_START: u8 = 1 << 6;
/// Four 10-bit samples are added up, so >> 4 gives 8 bits.
const SAMPLES: u8 = 4;

struct Joystick {
    x: u8,
    y: u8,
    ready: bool,
    error: bool,
}

impl Application for Joystick {
    fn write_byte(&mut self, _index: u8, _byte: u8) {
        self.error = true;
    }

    fn begin_read(&mut self, reply: &mut [u8; REPLY_MAX]) -> usize {
        reply[0] = if self.ready { status::READY } else { 0 }
            | if self.error { status::ERROR } else { 0 };
        reply[1] = self.x;
        reply[2] = self.y;
        self.error = false; // reported now
        3
    }
}

static mut JOYSTICK: Joystick = Joystick {
    x: 0,
    y: 0,
    ready: false,
    error: false,
};

fn convert(dp: &Peripherals) -> u16 {
    dp.ADC.adcsra.write(|w| unsafe { w.bits(ADCSRA_ENABLE_DIV64 | ADCSRA_START) });
    while dp.ADC.adcsra.read().bits() & ADCSRA_START != 0 {}
    dp.ADC.adc.read().bits()
}

/// Read one axis as 8 bits. The first conversion after switching the
/// channel is thrown away.
fn read_axis(dp: &Peripherals, admux: u8) -> u8 {
    dp.ADC.admux.write(|w| unsafe { w.bits(admux) });
    convert(dp);
    let mut sum: u16 = 0;
    for _ in 0..SAMPLES {
        sum += convert(dp);
    }
    (sum >> 4) as u8
}

#[attiny85_hal::entry]
fn main() -> ! {
    let dp = Peripherals::take().unwrap();

    let address = match eeprom::node_address(&dp.EEPROM) {
        Some(address) => address,
        None => loop {
            avr_device::asm::nop(); // silent until programmed
        },
    };

    dp.ADC.didr0.write(|w| unsafe { w.bits(DIDR0_ADC3D_ADC2D) });
    dp.ADC.adcsra.write(|w| unsafe { w.bits(ADCSRA_ENABLE_DIV64) });

    usi_node::init(address);
    unsafe { avr_device::interrupt::enable() };

    loop {
        let x = read_axis(&dp, ADMUX_X);
        let y = read_axis(&dp, ADMUX_Y);
        avr_device::interrupt::free(|_| unsafe {
            JOYSTICK.x = x;
            JOYSTICK.y = y;
            JOYSTICK.ready = true;
        });
    }
}

#[avr_device::interrupt(attiny85)]
fn USI_START() {
    unsafe { usi_node::on_start() }
}

#[avr_device::interrupt(attiny85)]
fn USI_OVF() {
    unsafe { usi_node::on_overflow(&mut JOYSTICK) }
}
