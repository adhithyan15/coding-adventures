//! Where things sit inside a slot, and how a record is encoded (RAD02 6.4.2).
//!
//! ```text
//! slot = | body ........ padding | COMMIT | SEAL | strike0 | ack0 | ... |
//! body = | magic 4 | format 1 | kind 1 | flags 1 | generation 8 | length 2 |
//!        | payload (length bytes) | CRC-32 4 |
//! ```
//!
//! Integers are little endian. Every *mark* (COMMIT, SEAL, each strike and
//! ack) is its own program unit of at least four bytes, so writing a mark
//! never touches anything written earlier.

use crate::flash::FlashGeometry;

/// The first four body bytes.
pub const MAGIC: [u8; 4] = *b"RST1";
/// The record format this code writes and accepts.
pub const FORMAT: u8 = 1;
/// Bytes before the payload.
pub const HEADER: usize = 17;
/// Bytes of the checksum after the payload.
pub const CRC_LEN: usize = 4;
/// Largest payload of any store (RAD02 6.4.2).
pub const PAYLOAD_MAX: u16 = 8192;
/// Most slots a store handles (one bit each in a `u32`).
pub const SLOTS_MAX: u8 = 32;
/// Fewest BUSY pairs a slot must have room for.
pub const PAIRS_MIN: u32 = 16;
/// Size of the stack buffers used to read; also the largest program unit.
pub const CHUNK: usize = 256;
/// Smallest mark unit: forging a set mark by accident needs 2^-32.
const MARK_MIN: u32 = 4;

/// Why a configuration was refused. Nothing was read or written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConfigError {
    /// Fewer than 3 slots, or fewer than 4 with a fallback (5 for counters).
    TooFewSlots,
    /// More than 32 slots.
    TooManySlots,
    /// The geometry is unusable or the region too small.
    Geometry,
    /// The payload bound is over 8 KiB.
    PayloadTooLarge,
    /// A slot has no room for the payload, COMMIT, SEAL and 16 BUSY pairs.
    SlotTooSmall,
    /// The caller's buffer is shorter than `Config::workspace_len`.
    Buffer,
    /// A profile parameter (block size, limit, table size) is unusable.
    Profile,
}

/// A store's fixed parameters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Config {
    /// Number of slots.
    pub slots: u8,
    /// Whole erase blocks per slot.
    pub blocks_per_slot: u16,
    /// Distinguishes one kind of store from another; a record of another
    /// kind is invalid.
    pub kind: u8,
    /// Largest payload this store accepts.
    pub payload_max: u16,
    /// Whether the replaced record is kept (RAD02 6.4.7).
    pub keep_fallback: bool,
}

/// Rounds `n` up to a multiple of `unit` (which is not zero).
fn round_up(n: u32, unit: u32) -> u32 {
    n.div_ceil(unit) * unit
}

impl Config {
    /// Bytes of working buffer a store needs: two record bodies.
    pub fn workspace_len(&self, geometry: &FlashGeometry) -> usize {
        let unit = mark_unit(geometry);
        2 * round_up(
            HEADER as u32 + u32::from(self.payload_max) + CRC_LEN as u32,
            unit,
        ) as usize
    }
}

/// The size of one mark unit for this geometry.
fn mark_unit(geometry: &FlashGeometry) -> u32 {
    let program = u32::from(geometry.program_bytes).max(1);
    round_up(MARK_MIN, program)
}

/// The computed positions of a store.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    pub slots: u8,
    pub blocks_per_slot: u16,
    pub slot_len: u32,
    pub unit: u32,
    pub body_cap: u32,
    pub commit_at: u32,
    pub pairs: u32,
    pub erased: u8,
}

impl Layout {
    /// Checks a configuration against a geometry.
    pub fn new(
        config: &Config,
        geometry: &FlashGeometry,
        pairs_min: u32,
    ) -> Result<Self, ConfigError> {
        let need = if config.keep_fallback { 4 } else { 3 };
        if config.slots < need {
            return Err(ConfigError::TooFewSlots);
        }
        if config.slots > SLOTS_MAX {
            return Err(ConfigError::TooManySlots);
        }
        if config.payload_max > PAYLOAD_MAX {
            return Err(ConfigError::PayloadTooLarge);
        }
        let program = u32::from(geometry.program_bytes);
        let erased_ok = geometry.erased == 0xFF || geometry.erased == 0x00;
        if program == 0 || !erased_ok || geometry.programs_per_unit == 0 {
            return Err(ConfigError::Geometry);
        }
        let unit = mark_unit(geometry);
        let slot_len = geometry
            .block_bytes
            .checked_mul(u32::from(config.blocks_per_slot))
            .ok_or(ConfigError::Geometry)?;
        let blocks = u32::from(config.slots) * u32::from(config.blocks_per_slot);
        let region = slot_len.checked_mul(u32::from(config.slots));
        if unit as usize > CHUNK
            || config.blocks_per_slot == 0
            || slot_len == 0
            || !geometry.block_bytes.is_multiple_of(unit)
            || blocks > u32::from(geometry.blocks)
            || region.is_none()
        {
            return Err(ConfigError::Geometry);
        }
        let body_cap = round_up(
            HEADER as u32 + u32::from(config.payload_max) + CRC_LEN as u32,
            unit,
        );
        // Units left after the body, COMMIT and SEAL are all BUSY pairs.
        let spare = (slot_len / unit)
            .checked_sub(body_cap / unit + 2)
            .ok_or(ConfigError::SlotTooSmall)?;
        let pairs = spare / 2;
        if pairs < pairs_min {
            return Err(ConfigError::SlotTooSmall);
        }
        Ok(Layout {
            slots: config.slots,
            blocks_per_slot: config.blocks_per_slot,
            slot_len,
            unit,
            body_cap,
            commit_at: slot_len - (2 + 2 * pairs) * unit,
            pairs,
            erased: geometry.erased,
        })
    }

    /// Region offset of slot `i`.
    pub fn base(&self, slot: u8) -> u32 {
        u32::from(slot) * self.slot_len
    }
    /// Offset of COMMIT within a slot.
    pub fn commit(&self) -> u32 {
        self.commit_at
    }
    /// Offset of SEAL within a slot.
    pub fn seal(&self) -> u32 {
        self.commit_at + self.unit
    }
    /// Offset of the strike unit of pair `i`; its ack follows one unit later.
    pub fn strike(&self, pair: u32) -> u32 {
        self.commit_at + (2 + 2 * pair) * self.unit
    }
    /// Bytes programmed for a body with `len` payload bytes.
    pub fn body_len(&self, len: usize) -> u32 {
        round_up((HEADER + len + CRC_LEN) as u32, self.unit)
    }
    /// The mark pattern's byte at position `i`: alternating `5A`, `A5` on
    /// flash that erases to ones, the complement on flash that erases to zeros.
    pub fn mark_byte(&self, i: usize) -> u8 {
        let byte = if i.is_multiple_of(2) { 0x5A } else { 0xA5 };
        if self.erased == 0xFF {
            byte
        } else {
            !byte
        }
    }
}

/// CRC-32 (polynomial `0x04C11DB7` reflected, initial value and final XOR all
/// ones): the common "zlib" CRC, worked one bit at a time.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            // All ones if the low bit is set, else zero.
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
