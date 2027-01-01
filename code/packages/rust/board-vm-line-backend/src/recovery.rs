//! # Freeing a stuck I2C bus
//!
//! If a transfer is cut off part way, a target can be left holding SDA low,
//! waiting for clocks that will never come. The cure in the I2C specification
//! is to supply them: nine clocks with SDA released, then a STOP.
//!
//! **All nine, whatever SDA reads.** A target cut off while sending shows each
//! bit of its byte in turn, so SDA reading high may only mean that the bit on
//! the line is a 1 and the next is a 0. Within any nine clocks comes its
//! acknowledge slot, where the released SDA says "no more", and it lets go.
//!
//! ```text
//!   SCL  ‾‾‾‾|_|‾|_|‾|_|‾ ... |_|‾‾‾‾‾‾‾‾‾
//!   SDA  ~~~~ the target's ~~~~~‾‾‾|____|‾‾‾   nine clocks, then STOP
//! ```
//!
//! Nothing here can help if **SCL** is held low: no clock can be made. That is
//! reported as [`Recovery::Stuck`] at once. Nothing latches; the next transfer
//! tries again.

use crate::{Clock, I2cFault, I2cPins, LineFault, LinkPoll};
use board_vm_runtime::HalError;

/// Half of one recovery clock: 5 us gives 100 kHz.
const HALF_PERIOD_US: u32 = 5;
const CLOCKS: u8 = 9;
/// A target cut off while receiving may be starting its acknowledge just as
/// the first STOP is made, and holds SDA low through it. That attempt's clock
/// ends the acknowledge, so a second one succeeds.
const STOP_ATTEMPTS: u8 = 2;

/// How a recovery ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// Both lines read high and the peripheral is attached again.
    Freed,
    /// A line stayed low, the bound passed, or a pin call failed.
    Stuck,
}

/// Recover `bus` within `bound_us`. Whatever happens, both lines are released
/// and the peripheral is attached again on the way out, so that a line freed
/// later needs nothing more.
pub fn recover_bus<L: I2cPins + Clock + LinkPoll>(
    lines: &mut L,
    bus: u8,
    bound_us: u32,
) -> Recovery {
    let started = lines.now_us();
    let freed = clock_free(lines, bus, started, bound_us);
    // Each of these is tried even if an earlier one failed.
    let scl = lines.release_scl(bus);
    let sda = lines.release_sda(bus);
    let attached = lines.attach(bus);
    let in_time = lines.now_us().saturating_sub(started) <= u64::from(bound_us);
    match (freed, scl, sda, attached) {
        (Ok(true), Ok(()), Ok(()), Ok(())) if in_time => Recovery::Freed,
        _ => Recovery::Stuck,
    }
}

fn clock_free<L: I2cPins + Clock + LinkPoll>(
    lines: &mut L,
    bus: u8,
    started: u64,
    bound_us: u32,
) -> Result<bool, LineFault> {
    lines.detach(bus)?;
    lines.release_scl(bus)?;
    lines.release_sda(bus)?;
    lines.pause_us(HALF_PERIOD_US);
    if !lines.read_scl(bus)? {
        return Ok(false);
    }
    for _ in 0..CLOCKS {
        lines.poll_link();
        if lines.now_us().saturating_sub(started) > u64::from(bound_us) {
            return Ok(false);
        }
        lines.drive_scl_low(bus)?;
        lines.pause_us(HALF_PERIOD_US);
        lines.release_scl(bus)?;
        lines.pause_us(HALF_PERIOD_US);
        if !lines.read_scl(bus)? {
            return Ok(false);
        }
    }
    for _ in 0..STOP_ATTEMPTS {
        // A STOP is SDA rising while SCL is high.
        lines.drive_scl_low(bus)?;
        lines.pause_us(HALF_PERIOD_US);
        lines.drive_sda_low(bus)?;
        lines.pause_us(HALF_PERIOD_US);
        lines.release_scl(bus)?;
        lines.pause_us(HALF_PERIOD_US);
        lines.release_sda(bus)?;
        lines.pause_us(HALF_PERIOD_US);
        if !lines.read_scl(bus)? {
            return Ok(false);
        }
        if lines.read_sda(bus)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The one mapping from a failed transfer to what a program sees, shared with
/// the virtual board. `recovery` is `None` when none was needed.
///
/// | fault                         | recovery | error             |
/// |-------------------------------|----------|-------------------|
/// | NACK                          | none     | `UnsupportedMode` |
/// | arbitration, timeout, other   | `Freed`  | `UnsupportedMode` |
/// | arbitration, timeout, other   | `Stuck`  | `BoardFault`      |
pub fn i2c_error(_fault: I2cFault, recovery: Option<Recovery>) -> HalError {
    match recovery {
        Some(Recovery::Stuck) => HalError::BoardFault,
        _ => HalError::UnsupportedMode,
    }
}
