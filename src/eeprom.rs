//! Node address in the EEPROM.
//!
//! EEPROM byte 0 holds the 7-bit I2C address of the node. A blank EEPROM
//! reads 0xFF, which is not a valid address, so such a node stays silent.

use attiny85_hal::pac::EEPROM;

/// EEPROM location of the node address.
pub const ADDRESS_LOCATION: u16 = 0;

/// Lowest and highest usable 7-bit address (0x00-0x07 and 0x78-0x7F are
/// reserved by the I2C specification).
pub const ADDRESS_MIN: u8 = 0x08;
pub const ADDRESS_MAX: u8 = 0x77;

const EERE: u8 = 1 << 0;
const EEPE: u8 = 1 << 1;

pub fn read_byte(eeprom: &EEPROM, location: u16) -> u8 {
    // wait for a write that may still be going on
    while eeprom.eecr.read().bits() & EEPE != 0 {}
    eeprom.eear.write(|w| unsafe { w.bits(location) });
    eeprom.eecr.write(|w| unsafe { w.bits(EERE) });
    eeprom.eedr.read().bits()
}

/// The node address, or `None` if the EEPROM is blank or holds garbage.
pub fn node_address(eeprom: &EEPROM) -> Option<u8> {
    let value = read_byte(eeprom, ADDRESS_LOCATION);
    if value >= ADDRESS_MIN && value <= ADDRESS_MAX {
        Some(value)
    } else {
        None
    }
}
