//! What a part on an I2C bus looks like from the wire: BVM24's `I2cTarget`.
//!
//! A transaction is `start`, some bytes written by the controller, some bytes
//! read back (after a *repeated start* when both happen), then `stop`. The bus
//! calls these in order and passes the time of **each byte**, because a real
//! part can change its registers while a long read is still going on.

use crate::fault::{Extreme, FaultKind};

/// A device fault forced onto one transaction by a [`crate::FaultPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Override {
    /// Answer this from the chip-id register.
    pub chip_id: Option<u8>,
    /// Make the measurement data registers read an extreme value.
    pub data: Option<Extreme>,
    /// Make every calibration byte read as this (0x00 or 0xFF: never
    /// programmed).
    pub calibration_fill: Option<u8>,
    /// Never finish a conversion: keep "busy measuring" / "no new data".
    pub never_ready: bool,
}

/// Which parts of an [`Override`] changed something the controller saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Effects {
    pub chip_id: bool,
    pub data: bool,
    pub calibration_fill: bool,
    pub never_ready: bool,
}

/// A register-level part.
pub trait I2cTarget {
    /// The part was addressed; a transaction begins.
    fn start(&mut self, now_us: u64);
    /// One byte from the controller. `false` means the part NACKs it.
    fn write_byte(&mut self, now_us: u64, byte: u8) -> bool;
    /// One byte to the controller.
    fn read_byte(&mut self, now_us: u64) -> u8;
    /// The transaction ended.
    fn stop(&mut self, _now_us: u64) {}
    /// Power was removed and restored: registers return to reset values.
    fn power_cycle(&mut self, now_us: u64);
    /// The register a plain read would start at, for matching faults.
    fn register_pointer(&self) -> Option<u8> {
        None
    }
    /// Can this part act out `fault`? Asked only for the faults that happen
    /// inside a part: wrong chip id, out of range, blank calibration, never
    /// ready and power cycle. A plan holding one the part cannot act out is
    /// refused when it is attached, so no fault is silently ignored.
    ///
    /// A part that returns true for a data fault must also implement
    /// [`I2cTarget::inject`] and [`I2cTarget::take_effects`]. One that returns
    /// true for [`FaultKind::WrongChipId`] must also implement
    /// [`I2cTarget::chip_id`], or a "wrong" id equal to the real one would be
    /// accepted and change nothing.
    fn supports(&self, fault: FaultKind) -> bool {
        matches!(fault, FaultKind::PowerCycle)
    }
    /// The id the part really answers with, so that a "wrong" id equal to it
    /// can be refused.
    fn chip_id(&self) -> Option<u8> {
        None
    }
    /// Set (or clear, with the default) the faults for this transaction.
    fn inject(&mut self, _fault: Override) {}
    /// What the injected faults changed since the last call.
    fn take_effects(&mut self) -> Effects {
        Effects::default()
    }
}
