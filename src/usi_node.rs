//! I2C node (slave) on the ATtiny85 USI, in the style of Atmel AVR312.
//!
//! Pins: SDA = PB0, SCL = PB2. The caller defines the interrupt handlers
//! (a library cannot be sure its vectors get linked) and forwards them:
//!
//! ```ignore
//! #[avr_device::interrupt(attiny85)]
//! fn USI_START() { unsafe { usi_node::on_start() } }
//! #[avr_device::interrupt(attiny85)]
//! fn USI_OVF() { unsafe { usi_node::on_overflow(&mut APP) } }
//! ```
//!
//! The node answers only to its own address (no general call). A read
//! returns the reply that `Application::begin_read` prepared when the
//! address was matched, then 0xFF for every byte beyond it. A write hands
//! each byte to `Application::write_byte`.
//!
//! The USI holds SCL low (clock stretching) while the handlers run, so the
//! handlers must stay short. Run the chip at 8 MHz (lfuse 0xE2); at the
//! factory 1 MHz the handlers are too slow for a 100 kHz bus.

use attiny85_hal::pac::Peripherals;

/// Longest reply any node type sends.
pub const REPLY_MAX: usize = 3;

pub trait Application {
    /// Called when the dispatcher starts a write transaction.
    fn begin_write(&mut self) {}
    /// Called for every byte of a write; `index` 0 is the first byte after the address.
    fn write_byte(&mut self, index: u8, byte: u8);
    /// Called when the dispatcher starts a read. Fill `reply` and return its length.
    fn begin_read(&mut self, reply: &mut [u8; REPLY_MAX]) -> usize;
}

const PB_SDA: u8 = 1 << 0;
const PB_SCL: u8 = 1 << 2;

// USICR
const USISIE: u8 = 1 << 7;
const USIOIE: u8 = 1 << 6;
const USIWM1: u8 = 1 << 5;
const USIWM0: u8 = 1 << 4;
const USICS1: u8 = 1 << 3;
/// Two-wire mode, external clock on SCL, only the start detector is armed.
const CR_START_ONLY: u8 = USISIE | USIWM1 | USICS1;
/// Same, plus counter overflow interrupt and SCL hold after overflow.
const CR_FULL: u8 = USISIE | USIOIE | USIWM1 | USIWM0 | USICS1;

// USISR (writing 1 clears a flag)
const USISIF: u8 = 1 << 7;
const USIOIF: u8 = 1 << 6;
const USIPF: u8 = 1 << 5;
const USIDC: u8 = 1 << 4;
/// Clear all flags, counter 0: next overflow after 8 bits.
const SR_CLEAR_ALL: u8 = USISIF | USIOIF | USIPF | USIDC;
/// Clear overflow/stop flags (not start), counter 0: shift 8 bits.
const SR_BYTE: u8 = USIOIF | USIPF | USIDC;
/// Same, counter 14: overflow after 2 edges, i.e. one bit (the ACK bit).
const SR_BIT: u8 = USIOIF | USIPF | USIDC | 0x0E;

#[derive(Clone, Copy)]
enum State {
    CheckAddress,
    SendData,
    RequestReply,
    CheckReply,
    RequestData,
    GetData,
}

static mut STATE: State = State::CheckAddress;
static mut ADDRESS: u8 = 0;
static mut REPLY: [u8; REPLY_MAX] = [0; REPLY_MAX];
static mut REPLY_LEN: usize = 0;
static mut REPLY_POS: usize = 0;
static mut WRITE_POS: u8 = 0;

/// Start listening on the bus with the given 7-bit address.
/// Call once before enabling interrupts.
pub fn init(address: u8) {
    let dp = unsafe { Peripherals::steal() };
    unsafe {
        ADDRESS = address;
        STATE = State::CheckAddress;
    }
    // SCL: output, high (the USI takes over the pin); SDA: input, released.
    dp.PORTB
        .portb
        .modify(|r, w| unsafe { w.bits(r.bits() | PB_SCL | PB_SDA) });
    dp.PORTB
        .ddrb
        .modify(|r, w| unsafe { w.bits((r.bits() | PB_SCL) & !PB_SDA) });
    dp.USI.usicr.write(|w| unsafe { w.bits(CR_START_ONLY) });
    dp.USI.usisr.write(|w| unsafe { w.bits(SR_CLEAR_ALL) });
}

fn sda_release(dp: &Peripherals) {
    dp.PORTB
        .ddrb
        .modify(|r, w| unsafe { w.bits(r.bits() & !PB_SDA) });
}

fn sda_drive(dp: &Peripherals) {
    dp.PORTB
        .ddrb
        .modify(|r, w| unsafe { w.bits(r.bits() | PB_SDA) });
}

fn wait_for_start(dp: &Peripherals) {
    dp.USI.usicr.write(|w| unsafe { w.bits(CR_START_ONLY) });
    dp.USI.usisr.write(|w| unsafe { w.bits(SR_CLEAR_ALL) });
}

fn send_ack(dp: &Peripherals) {
    dp.USI.usidr.write(|w| unsafe { w.bits(0) });
    sda_drive(dp);
    dp.USI.usisr.write(|w| unsafe { w.bits(SR_BIT) });
}

fn read_ack(dp: &Peripherals) {
    sda_release(dp);
    dp.USI.usidr.write(|w| unsafe { w.bits(0) });
    dp.USI.usisr.write(|w| unsafe { w.bits(SR_BIT) });
}

fn send_byte(dp: &Peripherals) {
    sda_drive(dp);
    dp.USI.usisr.write(|w| unsafe { w.bits(SR_BYTE) });
}

fn read_byte(dp: &Peripherals) {
    sda_release(dp);
    dp.USI.usisr.write(|w| unsafe { w.bits(SR_BYTE) });
}

/// USI_START interrupt: a start condition was detected.
///
/// # Safety
/// Call from the USI_START interrupt handler only.
pub unsafe fn on_start() {
    let dp = Peripherals::steal();
    STATE = State::CheckAddress;
    sda_release(&dp);

    // Wait until SCL goes low, so the start condition is complete. If a
    // stop condition comes instead (SDA high while SCL high), do not wait.
    while dp.PORTB.pinb.read().bits() & PB_SCL != 0 && dp.PORTB.pinb.read().bits() & PB_SDA == 0 {}

    if dp.PORTB.pinb.read().bits() & PB_SDA == 0 {
        dp.USI.usicr.write(|w| w.bits(CR_FULL));
    } else {
        // it was a stop condition, go back to waiting for a start
        dp.USI.usicr.write(|w| w.bits(CR_START_ONLY));
    }
    dp.USI.usisr.write(|w| w.bits(SR_CLEAR_ALL));
}

/// USI_OVF interrupt: eight bits (or the ACK bit) went over the bus.
///
/// # Safety
/// Call from the USI_OVF interrupt handler only.
pub unsafe fn on_overflow<A: Application>(app: &mut A) {
    let dp = Peripherals::steal();
    match STATE {
        State::CheckAddress => {
            let first = dp.USI.usidr.read().bits();
            if first >> 1 == ADDRESS {
                if first & 1 != 0 {
                    REPLY_LEN = app.begin_read(&mut REPLY);
                    REPLY_POS = 0;
                    STATE = State::SendData;
                } else {
                    app.begin_write();
                    WRITE_POS = 0;
                    STATE = State::RequestData;
                }
                send_ack(&dp);
            } else {
                wait_for_start(&dp);
            }
        }
        State::CheckReply => {
            // the dispatcher answers our byte with ACK (0) or NACK (1)
            if dp.USI.usidr.read().bits() != 0 {
                wait_for_start(&dp);
            } else {
                next_byte(&dp);
            }
        }
        State::SendData => next_byte(&dp),
        State::RequestReply => {
            STATE = State::CheckReply;
            read_ack(&dp);
        }
        State::RequestData => {
            STATE = State::GetData;
            read_byte(&dp);
        }
        State::GetData => {
            let byte = dp.USI.usidr.read().bits();
            app.write_byte(WRITE_POS, byte);
            WRITE_POS = WRITE_POS.saturating_add(1);
            STATE = State::RequestData;
            send_ack(&dp);
        }
    }
}

unsafe fn next_byte(dp: &Peripherals) {
    let byte = if REPLY_POS < REPLY_LEN { REPLY[REPLY_POS] } else { 0xFF };
    REPLY_POS = REPLY_POS.saturating_add(1);
    dp.USI.usidr.write(|w| w.bits(byte));
    STATE = State::RequestReply;
    send_byte(dp);
}
