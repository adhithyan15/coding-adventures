//! The flash port (RAD02 6.1): the only way this crate reaches storage.
//!
//! A *region* is a run of erase blocks handed to one owner. Think of a block
//! as a page of a notebook written in ink: you can write on blank space
//! (program), but to change what is written you must replace the whole page
//! (erase). Offsets are relative to the region, so a holder cannot name
//! anything outside it: the handle itself is the capability.

use mono_clock::Wait;

/// The shape of a flash region.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FlashGeometry {
    /// Erase blocks in this region.
    pub blocks: u16,
    /// Erase granularity in bytes.
    pub block_bytes: u32,
    /// Program granularity and alignment in bytes.
    pub program_bytes: u16,
    /// 1 means a unit may not be programmed again before an erase. The store
    /// never programs a unit twice, so any value of 1 or more works.
    pub programs_per_unit: u8,
    /// What an erased byte reads as: `0xFF` or `0x00`.
    pub erased: u8,
    /// Rated erase cycles per block; 0 means unknown.
    pub endurance: u32,
}

/// Why a flash operation failed. No variant carries data (RAD02 2, rule 8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlashError {
    /// The operation would leave the region.
    OutOfRange,
    /// Offset or length breaks the program or erase alignment.
    Unaligned,
    /// Programming something that is not erased.
    NotErased,
    /// A write did not read back.
    VerifyFailed,
    /// The range could not be read. Never the same thing as blank.
    ReadFailed,
    /// The region is write protected.
    WriteProtected,
    /// The wait expired; the operation was stopped and may be half done.
    Timeout,
    /// The device is gone; this handle is finished.
    Disconnected,
    /// Any other hardware fault.
    Hardware,
}

/// A region of raw flash.
///
/// `program` and `erase` are durable only when `sync` has returned `Ok`. An
/// implementation keeps no caller buffer after a call returns.
pub trait FlashRegion {
    /// The shape of the region. Must not change during the handle's life.
    fn geometry(&self) -> FlashGeometry;
    /// Reads `buf.len()` bytes from `offset`.
    fn read(&mut self, offset: u32, buf: &mut [u8], wait: Wait) -> Result<(), FlashError>;
    /// Whether every byte of the range reads as erased.
    fn blank_check(&mut self, offset: u32, len: u32, wait: Wait) -> Result<bool, FlashError>;
    /// Programs `data` at `offset`; both aligned to `program_bytes`.
    fn program(&mut self, offset: u32, data: &[u8], wait: Wait) -> Result<(), FlashError>;
    /// Erases one block.
    fn erase(&mut self, block: u16, wait: Wait) -> Result<(), FlashError>;
    /// Makes earlier programs and erases durable.
    fn sync(&mut self, wait: Wait) -> Result<(), FlashError>;
}

/// A borrowed region is a region, so an owner can lend its handle.
impl<F: FlashRegion + ?Sized> FlashRegion for &mut F {
    fn geometry(&self) -> FlashGeometry {
        (**self).geometry()
    }
    fn read(&mut self, offset: u32, buf: &mut [u8], wait: Wait) -> Result<(), FlashError> {
        (**self).read(offset, buf, wait)
    }
    fn blank_check(&mut self, offset: u32, len: u32, wait: Wait) -> Result<bool, FlashError> {
        (**self).blank_check(offset, len, wait)
    }
    fn program(&mut self, offset: u32, data: &[u8], wait: Wait) -> Result<(), FlashError> {
        (**self).program(offset, data, wait)
    }
    fn erase(&mut self, block: u16, wait: Wait) -> Result<(), FlashError> {
        (**self).erase(block, wait)
    }
    fn sync(&mut self, wait: Wait) -> Result<(), FlashError> {
        (**self).sync(wait)
    }
}
