//! Status byte, first byte of every poll reply (see navigator64/README.md).

/// The node is up and its data is valid.
pub const READY: u8 = 1 << 0;
/// The node is still working (a servo that is still moving).
pub const BUSY: u8 = 1 << 1;
/// The last write was not understood. Cleared once a poll has reported it.
pub const ERROR: u8 = 1 << 2;
