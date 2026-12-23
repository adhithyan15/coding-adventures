//! # Pure-Integer Multi-Slot 2D Save-Game Codec (`save2d-slot-codec`, `ITEM-43`)
//!
//! Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure integer (zero `f32`, zero `f64`, zero `libm`), zero-heap-allocation hot-path
//! multi-slot 2D save-game bank and canonical `GSS1` / `GSB1` wire codec.
//!
//! ## Architectural Overview
//!
//! ```text
//!   SaveBank::new(slot_cap in 1..=16, max_payload_bytes in 1..=65_536)
//!     ├── slots:    [SlotMeta; 16]   (inline fixed metadata, 0 B extra alloc)
//!     ├── payloads: Vec<u8>          (slot_cap * max_payload_bytes, allocated once)
//!     └── scratch:  Vec<u8>          (max_payload_bytes, allocated once for atomic decode)
//!
//!   Hot Paths (0 B heap allocation):
//!     ├── write_slot(...)        -> validates bounds + hashes payload -> writes slot
//!     ├── read_slot(...)         -> validates bounds + copies payload to caller slice
//!     ├── delete_slot(...)       -> zeroes slot payload + clears metadata
//!     ├── copy_slot(...)         -> copies payload + metadata within pre-allocated bank
//!     ├── bank_digest()          -> FIPS 180-4 SHA-256 over canonical bank state
//!     ├── encode_slot(...)       -> canonical little-endian `GSS1` frame + trailing SHA-256
//!     ├── decode_slot(...)       -> verifies `GSS1` + SHA-256 + schema -> atomic output
//!     ├── encode_bank(...)       -> canonical little-endian `GSB1` frame + trailing SHA-256
//!     └── decode_bank(...)       -> two-pass atomic `GSB1` decode (0 B alloc, untouched on Err)
//! ```
//!
//! ## Canonical Wire Formats (Little-Endian)
//!
//! ### `GSS1` Single-Slot Frame
//!
//! | Offset | Size | Field | Notes |
//! |---:|---:|---|---|
//! | `0` | `4` | `magic` | `b"GSS1"` |
//! | `4` | `2` | `wire_version` | `1_u16` LE |
//! | `6` | `1` | `slot_id` | `0..MAX_SLOTS` |
//! | `7` | `2` | `schema_version` | `u16` LE (`>= 1`) |
//! | `9` | `8` | `playtime_ticks` | `u64` LE |
//! | `17` | `8` | `save_seq` | `u64` LE |
//! | `25` | `1` | `label_len` | `0..=32` |
//! | `26` | `label_len` | `label_bytes` | Printable ASCII `0x20..=0x7E` |
//! | `26 + L` | `4` | `payload_len` | `u32` LE (`<= MAX_SLOT_PAYLOAD`) |
//! | `30 + L` | `payload_len` | `payload_bytes` | Opaque save payload |
//! | `30 + L + P` | `32` | `digest` | SHA-256 over `wire[..30 + L + P]` |
//!
//! ### `GSB1` Multi-Slot Bank Frame
//!
//! | Offset | Size | Field | Notes |
//! |---:|---:|---|---|
//! | `0` | `4` | `magic` | `b"GSB1"` |
//! | `4` | `2` | `wire_version` | `1_u16` LE |
//! | `6` | `1` | `slot_cap` | `1..=16` |
//! | `7` | `4` | `max_payload_bytes` | `1..=65_536` (`u32` LE) |
//! | `11` | `2` | `occupied_mask` | `u16` LE bitmask (`bit i == slot i`) |
//! | `13` | `...` | `records` | Ascending `slot_id` records (`slot_id`, `schema_version`, `playtime_ticks`, `save_seq`, `label_len`, `label_bytes`, `payload_len`, `payload_bytes`) |
//! | `end - 32` | `32` | `digest` | SHA-256 over `wire[..end - 32]` |
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, clock, process,
//!   environment, or threading access.
//! * **Zero Unsafe & Zero Floats (`CAP002`):** `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, zero `f32`/`f64`/`libm`.
//! * **Atomic Destination Preservation:** Any error in `decode_slot`, `decode_bank`,
//!   `write_slot`, or `copy_slot` leaves the destination `SaveBank` or caller
//!   output slice 100% untouched.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::{sha256, Sha256Hasher};

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

// ---------------------------------------------------------------------------
// Public Constants
// ---------------------------------------------------------------------------

/// Maximum number of save slots supported by a [`SaveBank`] (`16`, `CWE-400`).
pub const MAX_SLOTS: usize = 16;

/// Maximum per-slot payload size in bytes (`65_536` = 64 KiB, `CWE-400`).
pub const MAX_SLOT_PAYLOAD: usize = 65_536;

/// Maximum length of a [`FixedLabel`] in ASCII bytes (`32`, `CWE-117`).
pub const MAX_LABEL_LEN: usize = 32;

/// Canonical 4-byte magic prefix for single-slot `GSS1` wire frames.
pub const GSS1_MAGIC: [u8; 4] = *b"GSS1";

/// Canonical 4-byte magic prefix for multi-slot `GSB1` bank wire frames.
pub const GSB1_MAGIC: [u8; 4] = *b"GSB1";

/// Canonical wire format version (`1`).
pub const WIRE_FORMAT_VERSION: u16 = 1;

/// Length of a FIPS 180-4 SHA-256 digest in bytes (`32`).
pub const SHA256_LEN: usize = 32;

/// Fixed byte size of the `GSS1` header before `label_bytes`:
/// `magic(4) + wire_version(2) + slot_id(1) + schema_version(2) + playtime_ticks(8) + save_seq(8) + label_len(1) = 26`.
const GSS1_PRE_LABEL_LEN: usize = 26;

/// Fixed byte size of the `GSB1` bank header before slot records:
/// `magic(4) + wire_version(2) + slot_cap(1) + max_payload_bytes(4) + occupied_mask(2) = 13`.
const GSB1_HEADER_LEN: usize = 13;

/// Fixed byte size of each `GSB1` slot record header before `label_bytes`:
/// `slot_id(1) + schema_version(2) + playtime_ticks(8) + save_seq(8) + label_len(1) = 20`.
const GSB1_RECORD_PRE_LABEL_LEN: usize = 20;

// ---------------------------------------------------------------------------
// Error Types
// ---------------------------------------------------------------------------

/// Errors returned by [`SaveBank`] and `GSS1` / `GSB1` codec operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// Bank slot capacity must be in `1..=MAX_SLOTS` (`16`).
    InvalidSlotCapacity,
    /// Per-slot payload capacity must be in `1..=MAX_SLOT_PAYLOAD` (`65_536`).
    InvalidPayloadCapacity,
    /// Slot index is outside `0..slot_cap` (or `>= MAX_SLOTS`).
    InvalidSlotId,
    /// Label exceeds `MAX_LABEL_LEN` (`32`) or contains non-printable / non-ASCII bytes (`CWE-117`).
    InvalidLabel,
    /// Schema range is invalid (`min_supported == 0` or `min_supported > current`).
    InvalidSchemaRange,
    /// Record schema version is outside `min_supported..=current`.
    UnsupportedSchemaVersion,
    /// Requested slot is empty (unoccupied).
    SlotEmpty,
    /// Caller-supplied output slice is too small for the requested operation.
    BufferTooSmall,
    /// Payload exceeds the bank's `max_payload_bytes` or `MAX_SLOT_PAYLOAD`.
    PayloadTooLarge,
    /// Wire frame does not start with the expected `GSS1` or `GSB1` magic.
    InvalidMagic,
    /// Wire frame format version is not [`WIRE_FORMAT_VERSION`] (`1`).
    UnsupportedWireVersion,
    /// Wire frame ended unexpectedly before all declared bytes were read.
    TruncatedWire,
    /// Wire frame contains trailing bytes after the trailing 32-byte SHA-256 digest.
    TrailingBytes,
    /// Trailing 32-byte SHA-256 integrity check failed (`CWE-345`).
    ChecksumMismatch,
    /// `GSB1` bank frame contains more than one record for the same `slot_id`.
    DuplicateSlotId,
    /// `GSB1` `occupied_mask` disagrees with the set of slot records present.
    OccupiedMaskMismatch,
    /// Checked integer arithmetic overflowed (`CWE-190`).
    ArithmeticOverflow,
    /// Caller-supplied schema migration hook rejected the payload.
    MigrationFailed,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSlotCapacity => {
                write!(f, "slot capacity must be in 1..={MAX_SLOTS}")
            }
            Self::InvalidPayloadCapacity => {
                write!(f, "payload capacity must be in 1..={MAX_SLOT_PAYLOAD}")
            }
            Self::InvalidSlotId => write!(f, "slot id is out of bounds"),
            Self::InvalidLabel => {
                write!(f, "label must be <= {MAX_LABEL_LEN} printable ASCII bytes")
            }
            Self::InvalidSchemaRange => write!(f, "invalid schema version range"),
            Self::UnsupportedSchemaVersion => write!(f, "unsupported save schema version"),
            Self::SlotEmpty => write!(f, "save slot is empty"),
            Self::BufferTooSmall => write!(f, "output buffer is too small"),
            Self::PayloadTooLarge => write!(f, "payload exceeds slot capacity"),
            Self::InvalidMagic => write!(f, "invalid wire magic header"),
            Self::UnsupportedWireVersion => write!(f, "unsupported wire format version"),
            Self::TruncatedWire => write!(f, "truncated wire frame"),
            Self::TrailingBytes => write!(f, "unexpected trailing bytes in wire frame"),
            Self::ChecksumMismatch => write!(f, "SHA-256 integrity digest mismatch"),
            Self::DuplicateSlotId => write!(f, "duplicate slot_id in GSB1 bank frame"),
            Self::OccupiedMaskMismatch => {
                write!(f, "GSB1 occupied_mask does not match slot records")
            }
            Self::ArithmeticOverflow => write!(f, "integer arithmetic overflow"),
            Self::MigrationFailed => write!(f, "save schema migration failed"),
        }
    }
}

impl std::error::Error for SaveError {}

// ---------------------------------------------------------------------------
// Warrant Scalar Validators
// ---------------------------------------------------------------------------

/// Validate that `slot_cap` is within `1..=MAX_SLOTS` (`16`).
pub const fn validate_slot_capacity(slot_cap: usize) -> Result<bool, SaveError> {
    if slot_cap >= 1 && slot_cap <= MAX_SLOTS {
        Ok(true)
    } else {
        Err(SaveError::InvalidSlotCapacity)
    }
}

/// Validate that `max_payload_bytes` is within `1..=MAX_SLOT_PAYLOAD` (`65_536`).
pub const fn validate_payload_capacity(max_payload_bytes: usize) -> Result<bool, SaveError> {
    if max_payload_bytes >= 1 && max_payload_bytes <= MAX_SLOT_PAYLOAD {
        Ok(true)
    } else {
        Err(SaveError::InvalidPayloadCapacity)
    }
}

/// Validate that `slot_cap` is in `1..=16` and `slot_id < slot_cap`.
pub const fn validate_slot_id(slot_id: u8, slot_cap: u8) -> Result<bool, SaveError> {
    if slot_cap >= 1 && (slot_cap as usize) <= MAX_SLOTS && slot_id < slot_cap {
        Ok(true)
    } else {
        Err(SaveError::InvalidSlotId)
    }
}

/// Validate that a label byte length is within `0..=MAX_LABEL_LEN` (`32`).
pub const fn validate_label_len(len: usize) -> Result<bool, SaveError> {
    if len <= MAX_LABEL_LEN {
        Ok(true)
    } else {
        Err(SaveError::InvalidLabel)
    }
}

/// Validate that `1 <= min_supported <= current` and `version` is within `min_supported..=current`.
pub const fn validate_schema_version(
    version: u16,
    min_supported: u16,
    current: u16,
) -> Result<bool, SaveError> {
    if min_supported >= 1
        && min_supported <= current
        && version >= min_supported
        && version <= current
    {
        Ok(true)
    } else {
        Err(SaveError::UnsupportedSchemaVersion)
    }
}

// ---------------------------------------------------------------------------
// Fixed Inline Label (CWE-117 Safe)
// ---------------------------------------------------------------------------

/// Fixed-capacity (`<= 32` bytes) printable ASCII (`0x20..=0x7E`) slot label.
///
/// Rejecting control characters (`< 0x20`, `0x7F`) and non-ASCII bytes (`>= 0x80`)
/// prevents log/terminal injection (`CWE-117`) and guarantees deterministic
/// cross-platform rendering with zero heap allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedLabel {
    bytes: [u8; MAX_LABEL_LEN],
    len: u8,
}

impl Default for FixedLabel {
    fn default() -> Self {
        Self::empty()
    }
}

impl FixedLabel {
    /// Construct an empty [`FixedLabel`].
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            bytes: [0_u8; MAX_LABEL_LEN],
            len: 0,
        }
    }

    /// Construct a [`FixedLabel`] from raw bytes, enforcing `len <= 32` and `0x20..=0x7E`.
    pub fn new(bytes: &[u8]) -> Result<Self, SaveError> {
        validate_label_len(bytes.len())?;
        let mut buf = [0_u8; MAX_LABEL_LEN];
        for (idx, &b) in bytes.iter().enumerate() {
            if !(0x20..=0x7E).contains(&b) {
                return Err(SaveError::InvalidLabel);
            }
            buf[idx] = b;
        }
        Ok(Self {
            bytes: buf,
            len: bytes.len() as u8,
        })
    }

    /// Construct a [`FixedLabel`] from a UTF-8 string slice (must be printable ASCII `<= 32` bytes).
    pub fn from_ascii_str(s: &str) -> Result<Self, SaveError> {
        Self::new(s.as_bytes())
    }

    /// Return the active label bytes (`len <= 32`).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    /// Return the active label as a `&str` (guaranteed valid printable ASCII).
    #[must_use]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    /// Return the label length in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Return `true` if the label has zero length.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

// ---------------------------------------------------------------------------
// Schema Versioning & Pure-Integer Migration Hooks
// ---------------------------------------------------------------------------

/// Inclusive range of accepted save-game schema versions (`min_supported..=current`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaRange {
    min_supported: u16,
    current: u16,
}

impl SchemaRange {
    /// Construct a validated [`SchemaRange`] with `1 <= min_supported <= current`.
    pub const fn new(min_supported: u16, current: u16) -> Result<Self, SaveError> {
        if min_supported >= 1 && min_supported <= current {
            Ok(Self {
                min_supported,
                current,
            })
        } else {
            Err(SaveError::InvalidSchemaRange)
        }
    }

    /// Construct a [`SchemaRange`] accepting only a single exact schema version (`>= 1`).
    pub const fn exact(version: u16) -> Result<Self, SaveError> {
        Self::new(version, version)
    }

    /// Return the minimum supported schema version.
    #[must_use]
    pub const fn min_supported(&self) -> u16 {
        self.min_supported
    }

    /// Return the current target schema version.
    #[must_use]
    pub const fn current(&self) -> u16 {
        self.current
    }

    /// Return `true` if `version` is within `min_supported..=current`.
    #[must_use]
    pub const fn contains(&self, version: u16) -> bool {
        version >= self.min_supported && version <= self.current
    }
}

/// Function pointer type for pure-integer, zero-allocation save schema migration.
///
/// Implementations transform `payload` from `from_version` to `to_version` into
/// `out_payload`, returning the migrated payload byte length.
pub type MigrationFn = fn(
    from_version: u16,
    to_version: u16,
    payload: &[u8],
    out_payload: &mut [u8],
) -> Result<usize, SaveError>;

/// Pure-integer schema migration hook invoked when decoding older-but-supported saves.
pub trait SaveMigration {
    /// Transform `payload` from `from_version` to `to_version`, writing into `out_payload`
    /// and returning the migrated byte length.
    fn migrate(
        &self,
        from_version: u16,
        to_version: u16,
        payload: &[u8],
        out_payload: &mut [u8],
    ) -> Result<usize, SaveError>;
}

/// Default pass-through migration that leaves payloads and schema versions unchanged.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMigration;

impl SaveMigration for NoMigration {
    fn migrate(
        &self,
        _from_version: u16,
        _to_version: u16,
        payload: &[u8],
        out_payload: &mut [u8],
    ) -> Result<usize, SaveError> {
        if out_payload.len() < payload.len() {
            return Err(SaveError::BufferTooSmall);
        }
        out_payload[..payload.len()].copy_from_slice(payload);
        Ok(payload.len())
    }
}

impl SaveMigration for MigrationFn {
    fn migrate(
        &self,
        from_version: u16,
        to_version: u16,
        payload: &[u8],
        out_payload: &mut [u8],
    ) -> Result<usize, SaveError> {
        self(from_version, to_version, payload, out_payload)
    }
}

// ---------------------------------------------------------------------------
// Inline Slot Metadata
// ---------------------------------------------------------------------------

/// Fixed inline metadata for a single save slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotMeta {
    /// Slot index in `0..slot_cap`.
    pub slot_id: u8,
    /// Whether this slot currently holds a valid save.
    pub occupied: bool,
    /// Application save-data schema version (`>= 1`).
    pub schema_version: u16,
    /// Deterministic integer playtime counter in simulation ticks.
    pub playtime_ticks: u64,
    /// Monotonic save sequence counter supplied by the caller.
    pub save_seq: u64,
    /// Printable ASCII slot label (`<= 32` bytes).
    pub label: FixedLabel,
    /// Active payload byte length (`<= max_payload_bytes`).
    pub payload_len: u32,
    /// FIPS 180-4 SHA-256 digest of the active payload bytes.
    pub payload_digest: [u8; SHA256_LEN],
}

impl SlotMeta {
    const fn empty_for(slot_id: u8) -> Self {
        Self {
            slot_id,
            occupied: false,
            schema_version: 0,
            playtime_ticks: 0,
            save_seq: 0,
            label: FixedLabel::empty(),
            payload_len: 0,
            payload_digest: [0_u8; SHA256_LEN],
        }
    }
}

impl Default for SlotMeta {
    fn default() -> Self {
        Self::empty_for(0)
    }
}

// ---------------------------------------------------------------------------
// Pre-Allocated Multi-Slot SaveBank
// ---------------------------------------------------------------------------

/// Bounded, pre-allocated multi-slot save-game bank (`1..=16` slots).
///
/// All heap memory (`payloads` and `scratch`) is allocated once in [`SaveBank::new`].
/// Every operational method (`write_slot`, `read_slot`, `delete_slot`, `copy_slot`,
/// `bank_digest`, `encode_slot`, `encode_bank`, `decode_bank`) performs **0 B** of
/// heap allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveBank {
    slot_cap: u8,
    max_payload_bytes: usize,
    slots: [SlotMeta; MAX_SLOTS],
    payloads: Vec<u8>,
    scratch: Vec<u8>,
}

impl SaveBank {
    /// Allocate a new [`SaveBank`] with `slot_cap` in `1..=MAX_SLOTS` and
    /// `max_payload_bytes` in `1..=MAX_SLOT_PAYLOAD`.
    pub fn new(slot_cap: usize, max_payload_bytes: usize) -> Result<Self, SaveError> {
        validate_slot_capacity(slot_cap)?;
        validate_payload_capacity(max_payload_bytes)?;
        let total_bytes = slot_cap
            .checked_mul(max_payload_bytes)
            .ok_or(SaveError::ArithmeticOverflow)?;
        let mut slots = [SlotMeta::default(); MAX_SLOTS];
        for (idx, slot) in slots.iter_mut().enumerate() {
            slot.slot_id = idx as u8;
        }
        Ok(Self {
            slot_cap: slot_cap as u8,
            max_payload_bytes,
            slots,
            payloads: vec![0_u8; total_bytes],
            scratch: vec![0_u8; max_payload_bytes],
        })
    }

    /// Return the configured slot capacity (`1..=16`).
    #[must_use]
    pub const fn slot_capacity(&self) -> usize {
        self.slot_cap as usize
    }

    /// Return the configured maximum payload size per slot in bytes (`1..=65_536`).
    #[must_use]
    pub const fn max_payload_bytes(&self) -> usize {
        self.max_payload_bytes
    }

    /// Return a bitmask of occupied slots (`bit i == 1` iff slot `i` is occupied).
    #[must_use]
    pub fn occupied_mask(&self) -> u16 {
        let mut mask = 0_u16;
        for (idx, slot) in self.slots[..self.slot_capacity()].iter().enumerate() {
            if slot.occupied {
                mask |= 1_u16 << idx;
            }
        }
        mask
    }

    /// Return the number of currently occupied slots.
    #[must_use]
    pub fn occupied_count(&self) -> usize {
        self.occupied_mask().count_ones() as usize
    }

    /// Return the [`SlotMeta`] for `slot_id`.
    pub fn slot_meta(&self, slot_id: u8) -> Result<SlotMeta, SaveError> {
        validate_slot_id(slot_id, self.slot_cap)?;
        Ok(self.slots[usize::from(slot_id)])
    }

    /// Write `payload` and metadata into `slot_id` atomically (**0 B** heap alloc).
    ///
    /// If any validation fails, the existing slot contents are left 100% untouched.
    pub fn write_slot(
        &mut self,
        slot_id: u8,
        schema_version: u16,
        playtime_ticks: u64,
        save_seq: u64,
        label: &FixedLabel,
        payload: &[u8],
    ) -> Result<SlotMeta, SaveError> {
        validate_slot_id(slot_id, self.slot_cap)?;
        if schema_version == 0 {
            return Err(SaveError::UnsupportedSchemaVersion);
        }
        if payload.len() > self.max_payload_bytes {
            return Err(SaveError::PayloadTooLarge);
        }

        let digest = sha256(payload);
        let idx = usize::from(slot_id);
        let offset = idx * self.max_payload_bytes;
        let slot_buf = &mut self.payloads[offset..offset + self.max_payload_bytes];
        slot_buf[..payload.len()].copy_from_slice(payload);
        slot_buf[payload.len()..].fill(0);

        let meta = SlotMeta {
            slot_id,
            occupied: true,
            schema_version,
            playtime_ticks,
            save_seq,
            label: *label,
            payload_len: payload.len() as u32,
            payload_digest: digest,
        };
        self.slots[idx] = meta;
        Ok(meta)
    }

    /// Read an occupied slot's payload into `out_payload` (**0 B** heap alloc).
    ///
    /// On error (`InvalidSlotId`, `SlotEmpty`, `BufferTooSmall`), `out_payload` is untouched.
    pub fn read_slot(&self, slot_id: u8, out_payload: &mut [u8]) -> Result<SlotMeta, SaveError> {
        validate_slot_id(slot_id, self.slot_cap)?;
        let idx = usize::from(slot_id);
        let meta = self.slots[idx];
        if !meta.occupied {
            return Err(SaveError::SlotEmpty);
        }
        let len = meta.payload_len as usize;
        if out_payload.len() < len {
            return Err(SaveError::BufferTooSmall);
        }
        let offset = idx * self.max_payload_bytes;
        out_payload[..len].copy_from_slice(&self.payloads[offset..offset + len]);
        Ok(meta)
    }

    /// Clear `slot_id` and zero-fill its payload buffer (**0 B** heap alloc).
    ///
    /// Returns `Ok(true)` if the slot was occupied, `Ok(false)` if already empty.
    pub fn delete_slot(&mut self, slot_id: u8) -> Result<bool, SaveError> {
        validate_slot_id(slot_id, self.slot_cap)?;
        let idx = usize::from(slot_id);
        if !self.slots[idx].occupied {
            return Ok(false);
        }
        let offset = idx * self.max_payload_bytes;
        self.payloads[offset..offset + self.max_payload_bytes].fill(0);
        self.slots[idx] = SlotMeta::empty_for(slot_id);
        Ok(true)
    }

    /// Copy an occupied `src_slot_id` into `dst_slot_id` atomically (**0 B** heap alloc).
    ///
    /// On error, `dst_slot_id` is left 100% untouched.
    pub fn copy_slot(&mut self, src_slot_id: u8, dst_slot_id: u8) -> Result<SlotMeta, SaveError> {
        validate_slot_id(src_slot_id, self.slot_cap)?;
        validate_slot_id(dst_slot_id, self.slot_cap)?;
        let src_idx = usize::from(src_slot_id);
        let dst_idx = usize::from(dst_slot_id);
        let src_meta = self.slots[src_idx];
        if !src_meta.occupied {
            return Err(SaveError::SlotEmpty);
        }
        if src_idx != dst_idx {
            let src_offset = src_idx * self.max_payload_bytes;
            let dst_offset = dst_idx * self.max_payload_bytes;
            let len = src_meta.payload_len as usize;
            self.payloads
                .copy_within(src_offset..src_offset + len, dst_offset);
            self.payloads[dst_offset + len..dst_offset + self.max_payload_bytes].fill(0);
        }
        let mut dst_meta = src_meta;
        dst_meta.slot_id = dst_slot_id;
        self.slots[dst_idx] = dst_meta;
        Ok(dst_meta)
    }

    /// Clear all slots and zero-fill the entire payload buffer (**0 B** heap alloc).
    pub fn clear(&mut self) {
        self.payloads.fill(0);
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            *slot = SlotMeta::empty_for(idx as u8);
        }
    }

    /// Compute the deterministic FIPS 180-4 SHA-256 digest of the entire bank state (**0 B** alloc).
    #[must_use]
    pub fn bank_digest(&self) -> [u8; SHA256_LEN] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(b"GSB1-DIGEST-V1");
        hasher.update(&[self.slot_cap]);
        hasher.update(&(self.max_payload_bytes as u32).to_le_bytes());
        hasher.update(&self.occupied_mask().to_le_bytes());
        for slot in &self.slots[..self.slot_capacity()] {
            if slot.occupied {
                hasher.update(&[slot.slot_id]);
                hasher.update(&slot.schema_version.to_le_bytes());
                hasher.update(&slot.playtime_ticks.to_le_bytes());
                hasher.update(&slot.save_seq.to_le_bytes());
                hasher.update(&[slot.label.len() as u8]);
                hasher.update(slot.label.as_bytes());
                hasher.update(&slot.payload_len.to_le_bytes());
                hasher.update(&slot.payload_digest);
            }
        }
        hasher.digest()
    }

    /// Return the exact `GSS1` wire byte length for an occupied `slot_id`.
    pub fn encoded_slot_len(&self, slot_id: u8) -> Result<usize, SaveError> {
        validate_slot_id(slot_id, self.slot_cap)?;
        let meta = self.slots[usize::from(slot_id)];
        if !meta.occupied {
            return Err(SaveError::SlotEmpty);
        }
        gss1_frame_len(meta.label.len(), meta.payload_len as usize)
    }

    /// Return the exact `GSB1` wire byte length for the current bank state.
    #[must_use]
    pub fn encoded_bank_len(&self) -> usize {
        let mut total = GSB1_HEADER_LEN + SHA256_LEN;
        for slot in &self.slots[..self.slot_capacity()] {
            if slot.occupied {
                total +=
                    GSB1_RECORD_PRE_LABEL_LEN + slot.label.len() + 4 + (slot.payload_len as usize);
            }
        }
        total
    }

    /// Encode `slot_id` into canonical `GSS1` wire format inside `out_wire` (**0 B** heap alloc).
    pub fn encode_slot(&self, slot_id: u8, out_wire: &mut [u8]) -> Result<usize, SaveError> {
        validate_slot_id(slot_id, self.slot_cap)?;
        let idx = usize::from(slot_id);
        let meta = self.slots[idx];
        if !meta.occupied {
            return Err(SaveError::SlotEmpty);
        }
        let offset = idx * self.max_payload_bytes;
        let len = meta.payload_len as usize;
        encode_slot_record(&meta, &self.payloads[offset..offset + len], out_wire)
    }

    /// Encode the entire bank into canonical `GSB1` wire format inside `out_wire` (**0 B** alloc).
    pub fn encode_bank(&self, out_wire: &mut [u8]) -> Result<usize, SaveError> {
        let needed = self.encoded_bank_len();
        if out_wire.len() < needed {
            return Err(SaveError::BufferTooSmall);
        }

        let mut cursor = 0_usize;
        cursor = write_bytes(out_wire, cursor, &GSB1_MAGIC);
        cursor = write_bytes(out_wire, cursor, &WIRE_FORMAT_VERSION.to_le_bytes());
        cursor = write_bytes(out_wire, cursor, &[self.slot_cap]);
        cursor = write_bytes(
            out_wire,
            cursor,
            &(self.max_payload_bytes as u32).to_le_bytes(),
        );
        cursor = write_bytes(out_wire, cursor, &self.occupied_mask().to_le_bytes());

        for (idx, slot) in self.slots[..self.slot_capacity()].iter().enumerate() {
            if slot.occupied {
                let offset = idx * self.max_payload_bytes;
                let plen = slot.payload_len as usize;
                cursor = write_bytes(out_wire, cursor, &[slot.slot_id]);
                cursor = write_bytes(out_wire, cursor, &slot.schema_version.to_le_bytes());
                cursor = write_bytes(out_wire, cursor, &slot.playtime_ticks.to_le_bytes());
                cursor = write_bytes(out_wire, cursor, &slot.save_seq.to_le_bytes());
                cursor = write_bytes(out_wire, cursor, &[slot.label.len() as u8]);
                cursor = write_bytes(out_wire, cursor, slot.label.as_bytes());
                cursor = write_bytes(out_wire, cursor, &slot.payload_len.to_le_bytes());
                cursor = write_bytes(out_wire, cursor, &self.payloads[offset..offset + plen]);
            }
        }

        let digest = sha256(&out_wire[..cursor]);
        cursor = write_bytes(out_wire, cursor, &digest);
        Ok(cursor)
    }

    /// Decode a canonical `GSB1` bank frame into `self` atomically without migration (**0 B** alloc).
    ///
    /// On any error, `self` is left 100% untouched.
    pub fn decode_bank(&mut self, wire: &[u8], schema_range: SchemaRange) -> Result<(), SaveError> {
        self.decode_bank_impl(wire, schema_range, None::<&NoMigration>)
    }

    /// Decode a canonical `GSB1` bank frame into `self` atomically, running `migration` on
    /// any slot whose `schema_version < schema_range.current()` (**0 B** heap alloc).
    ///
    /// On any error (including `MigrationFailed`), `self` is left 100% untouched.
    pub fn decode_bank_with_migration(
        &mut self,
        wire: &[u8],
        schema_range: SchemaRange,
        migration: &impl SaveMigration,
    ) -> Result<(), SaveError> {
        self.decode_bank_impl(wire, schema_range, Some(migration))
    }

    fn decode_bank_impl(
        &mut self,
        wire: &[u8],
        schema_range: SchemaRange,
        migration: Option<&impl SaveMigration>,
    ) -> Result<(), SaveError> {
        // Pass 1: Read-only validation (plus trial migration into `self.scratch`).
        let (wire_occupied_mask, records_end) =
            self.validate_gsb1_pass1(wire, schema_range, migration)?;

        // Pass 2: Infallible commit into `self.slots` and `self.payloads`.
        self.clear();
        let mut cursor = GSB1_HEADER_LEN;
        let _ = wire_occupied_mask;
        while cursor < records_end {
            let slot_id = wire[cursor];
            let schema_version = u16::from_le_bytes([wire[cursor + 1], wire[cursor + 2]]);
            let playtime_ticks = read_u64_le(wire, cursor + 3);
            let save_seq = read_u64_le(wire, cursor + 11);
            let label_len = usize::from(wire[cursor + 19]);
            let label_start = cursor + GSB1_RECORD_PRE_LABEL_LEN;
            let label_end = label_start + label_len;
            let label = FixedLabel::new(&wire[label_start..label_end])?;
            let payload_len = read_u32_le(wire, label_end) as usize;
            let payload_start = label_end + 4;
            let payload_end = payload_start + payload_len;
            let raw_payload = &wire[payload_start..payload_end];

            let idx = usize::from(slot_id);
            let offset = idx * self.max_payload_bytes;
            let dst_slice = &mut self.payloads[offset..offset + self.max_payload_bytes];

            let (final_schema, final_len) = match migration {
                Some(mig) if schema_version < schema_range.current() => {
                    let new_len = mig.migrate(
                        schema_version,
                        schema_range.current(),
                        raw_payload,
                        dst_slice,
                    )?;
                    (schema_range.current(), new_len)
                }
                _ => {
                    dst_slice[..payload_len].copy_from_slice(raw_payload);
                    (schema_version, payload_len)
                }
            };
            dst_slice[final_len..].fill(0);
            let digest = sha256(&dst_slice[..final_len]);
            self.slots[idx] = SlotMeta {
                slot_id,
                occupied: true,
                schema_version: final_schema,
                playtime_ticks,
                save_seq,
                label,
                payload_len: final_len as u32,
                payload_digest: digest,
            };
            cursor = payload_end;
        }
        Ok(())
    }

    fn validate_gsb1_pass1(
        &mut self,
        wire: &[u8],
        schema_range: SchemaRange,
        migration: Option<&impl SaveMigration>,
    ) -> Result<(u16, usize), SaveError> {
        let min_len = GSB1_HEADER_LEN + SHA256_LEN;
        if wire.len() < min_len {
            return Err(SaveError::TruncatedWire);
        }
        if wire[0..4] != GSB1_MAGIC {
            return Err(SaveError::InvalidMagic);
        }
        let wire_version = u16::from_le_bytes([wire[4], wire[5]]);
        if wire_version != WIRE_FORMAT_VERSION {
            return Err(SaveError::UnsupportedWireVersion);
        }

        // Verify trailing SHA-256 digest before parsing variable-length records (CWE-345).
        let body_end = wire.len() - SHA256_LEN;
        verify_sha256_constant_time(&wire[..body_end], &wire[body_end..])?;

        let wire_slot_cap = wire[6];
        if wire_slot_cap != self.slot_cap {
            return Err(SaveError::InvalidSlotCapacity);
        }
        let wire_max_payload = read_u32_le(wire, 7) as usize;
        validate_payload_capacity(wire_max_payload)?;
        if wire_max_payload > self.max_payload_bytes {
            return Err(SaveError::PayloadTooLarge);
        }
        let wire_occupied_mask = u16::from_le_bytes([wire[11], wire[12]]);

        let mut seen_mask = 0_u16;
        let mut cursor = GSB1_HEADER_LEN;
        while cursor < body_end {
            let rec_min_end = cursor
                .checked_add(GSB1_RECORD_PRE_LABEL_LEN)
                .ok_or(SaveError::ArithmeticOverflow)?;
            if rec_min_end > body_end {
                return Err(SaveError::TruncatedWire);
            }

            let slot_id = wire[cursor];
            validate_slot_id(slot_id, self.slot_cap)?;
            let bit = 1_u16 << slot_id;
            if (seen_mask & bit) != 0 {
                return Err(SaveError::DuplicateSlotId);
            }
            if (wire_occupied_mask & bit) == 0 {
                return Err(SaveError::OccupiedMaskMismatch);
            }
            seen_mask |= bit;

            let schema_version = u16::from_le_bytes([wire[cursor + 1], wire[cursor + 2]]);
            validate_schema_version(
                schema_version,
                schema_range.min_supported(),
                schema_range.current(),
            )?;

            let label_len = usize::from(wire[cursor + 19]);
            validate_label_len(label_len)?;
            let label_start = rec_min_end;
            let label_end = label_start
                .checked_add(label_len)
                .ok_or(SaveError::ArithmeticOverflow)?;
            let plen_end = label_end
                .checked_add(4)
                .ok_or(SaveError::ArithmeticOverflow)?;
            if plen_end > body_end {
                return Err(SaveError::TruncatedWire);
            }
            let _ = FixedLabel::new(&wire[label_start..label_end])?;

            let payload_len = read_u32_le(wire, label_end) as usize;
            if payload_len > wire_max_payload || payload_len > self.max_payload_bytes {
                return Err(SaveError::PayloadTooLarge);
            }
            let payload_end = plen_end
                .checked_add(payload_len)
                .ok_or(SaveError::ArithmeticOverflow)?;
            if payload_end > body_end {
                return Err(SaveError::TruncatedWire);
            }

            if let Some(mig) = migration {
                if schema_version < schema_range.current() {
                    let raw_payload = &wire[plen_end..payload_end];
                    let migrated_len = mig.migrate(
                        schema_version,
                        schema_range.current(),
                        raw_payload,
                        &mut self.scratch,
                    )?;
                    if migrated_len > self.max_payload_bytes {
                        return Err(SaveError::PayloadTooLarge);
                    }
                }
            }

            cursor = payload_end;
        }

        if seen_mask != wire_occupied_mask {
            return Err(SaveError::OccupiedMaskMismatch);
        }

        Ok((wire_occupied_mask, body_end))
    }
}

// ---------------------------------------------------------------------------
// Standalone GSS1 Single-Slot Wire Codec
// ---------------------------------------------------------------------------

/// Compute the exact `GSS1` wire frame byte length for `label_len` and `payload_len`.
pub fn gss1_frame_len(label_len: usize, payload_len: usize) -> Result<usize, SaveError> {
    validate_label_len(label_len)?;
    if payload_len > MAX_SLOT_PAYLOAD {
        return Err(SaveError::PayloadTooLarge);
    }
    GSS1_PRE_LABEL_LEN
        .checked_add(label_len)
        .and_then(|v| v.checked_add(4))
        .and_then(|v| v.checked_add(payload_len))
        .and_then(|v| v.checked_add(SHA256_LEN))
        .ok_or(SaveError::ArithmeticOverflow)
}

/// Encode a single slot record and `payload` into canonical `GSS1` wire format (**0 B** alloc).
pub fn encode_slot_record(
    meta: &SlotMeta,
    payload: &[u8],
    out_wire: &mut [u8],
) -> Result<usize, SaveError> {
    if usize::from(meta.slot_id) >= MAX_SLOTS {
        return Err(SaveError::InvalidSlotId);
    }
    if meta.schema_version == 0 {
        return Err(SaveError::UnsupportedSchemaVersion);
    }
    if payload.len() > MAX_SLOT_PAYLOAD {
        return Err(SaveError::PayloadTooLarge);
    }
    let needed = gss1_frame_len(meta.label.len(), payload.len())?;
    if out_wire.len() < needed {
        return Err(SaveError::BufferTooSmall);
    }

    let mut cursor = 0_usize;
    cursor = write_bytes(out_wire, cursor, &GSS1_MAGIC);
    cursor = write_bytes(out_wire, cursor, &WIRE_FORMAT_VERSION.to_le_bytes());
    cursor = write_bytes(out_wire, cursor, &[meta.slot_id]);
    cursor = write_bytes(out_wire, cursor, &meta.schema_version.to_le_bytes());
    cursor = write_bytes(out_wire, cursor, &meta.playtime_ticks.to_le_bytes());
    cursor = write_bytes(out_wire, cursor, &meta.save_seq.to_le_bytes());
    cursor = write_bytes(out_wire, cursor, &[meta.label.len() as u8]);
    cursor = write_bytes(out_wire, cursor, meta.label.as_bytes());
    cursor = write_bytes(out_wire, cursor, &(payload.len() as u32).to_le_bytes());
    cursor = write_bytes(out_wire, cursor, payload);

    let digest = sha256(&out_wire[..cursor]);
    cursor = write_bytes(out_wire, cursor, &digest);
    Ok(cursor)
}

/// Decode a canonical `GSS1` single-slot frame into `out_payload` atomically (**0 B** alloc).
///
/// On any error, `out_payload` is left 100% untouched.
pub fn decode_slot(
    wire: &[u8],
    schema_range: SchemaRange,
    out_payload: &mut [u8],
) -> Result<SlotMeta, SaveError> {
    decode_slot_impl(wire, schema_range, out_payload, None::<&NoMigration>)
}

/// Decode a canonical `GSS1` single-slot frame into `out_payload` atomically, running
/// `migration` when `schema_version < schema_range.current()` (**0 B** heap alloc).
///
/// On any error (including `MigrationFailed`), `out_payload` is left 100% untouched.
pub fn decode_slot_with_migration(
    wire: &[u8],
    schema_range: SchemaRange,
    out_payload: &mut [u8],
    migration: &impl SaveMigration,
) -> Result<SlotMeta, SaveError> {
    decode_slot_impl(wire, schema_range, out_payload, Some(migration))
}

fn decode_slot_impl(
    wire: &[u8],
    schema_range: SchemaRange,
    out_payload: &mut [u8],
    migration: Option<&impl SaveMigration>,
) -> Result<SlotMeta, SaveError> {
    let min_len = GSS1_PRE_LABEL_LEN + 4 + SHA256_LEN;
    if wire.len() < min_len {
        return Err(SaveError::TruncatedWire);
    }
    if wire[0..4] != GSS1_MAGIC {
        return Err(SaveError::InvalidMagic);
    }
    let wire_version = u16::from_le_bytes([wire[4], wire[5]]);
    if wire_version != WIRE_FORMAT_VERSION {
        return Err(SaveError::UnsupportedWireVersion);
    }

    let body_end = wire.len() - SHA256_LEN;
    verify_sha256_constant_time(&wire[..body_end], &wire[body_end..])?;

    let slot_id = wire[6];
    if usize::from(slot_id) >= MAX_SLOTS {
        return Err(SaveError::InvalidSlotId);
    }
    let schema_version = u16::from_le_bytes([wire[7], wire[8]]);
    validate_schema_version(
        schema_version,
        schema_range.min_supported(),
        schema_range.current(),
    )?;

    let playtime_ticks = read_u64_le(wire, 9);
    let save_seq = read_u64_le(wire, 17);
    let label_len = usize::from(wire[25]);
    validate_label_len(label_len)?;

    let label_start = GSS1_PRE_LABEL_LEN;
    let label_end = label_start
        .checked_add(label_len)
        .ok_or(SaveError::ArithmeticOverflow)?;
    let plen_end = label_end
        .checked_add(4)
        .ok_or(SaveError::ArithmeticOverflow)?;
    if plen_end > body_end {
        return Err(SaveError::TruncatedWire);
    }
    let label = FixedLabel::new(&wire[label_start..label_end])?;

    let payload_len = read_u32_le(wire, label_end) as usize;
    if payload_len > MAX_SLOT_PAYLOAD {
        return Err(SaveError::PayloadTooLarge);
    }
    let payload_end = plen_end
        .checked_add(payload_len)
        .ok_or(SaveError::ArithmeticOverflow)?;
    if payload_end > body_end {
        return Err(SaveError::TruncatedWire);
    }
    if payload_end != body_end {
        return Err(SaveError::TrailingBytes);
    }

    let raw_payload = &wire[plen_end..payload_end];
    match migration {
        Some(mig) if schema_version < schema_range.current() => {
            // Migrate into a fixed stack buffer first so `out_payload` stays untouched on Err.
            let mut tmp = [0_u8; MAX_SLOT_PAYLOAD];
            let new_len = mig.migrate(
                schema_version,
                schema_range.current(),
                raw_payload,
                &mut tmp,
            )?;
            if new_len > MAX_SLOT_PAYLOAD {
                return Err(SaveError::PayloadTooLarge);
            }
            if out_payload.len() < new_len {
                return Err(SaveError::BufferTooSmall);
            }
            out_payload[..new_len].copy_from_slice(&tmp[..new_len]);
            Ok(SlotMeta {
                slot_id,
                occupied: true,
                schema_version: schema_range.current(),
                playtime_ticks,
                save_seq,
                label,
                payload_len: new_len as u32,
                payload_digest: sha256(&out_payload[..new_len]),
            })
        }
        _ => {
            if out_payload.len() < payload_len {
                return Err(SaveError::BufferTooSmall);
            }
            out_payload[..payload_len].copy_from_slice(raw_payload);
            Ok(SlotMeta {
                slot_id,
                occupied: true,
                schema_version,
                playtime_ticks,
                save_seq,
                label,
                payload_len: payload_len as u32,
                payload_digest: sha256(raw_payload),
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Internal Pure-Integer Wire Helpers
// ---------------------------------------------------------------------------

#[inline]
fn write_bytes(dst: &mut [u8], offset: usize, src: &[u8]) -> usize {
    let end = offset + src.len();
    dst[offset..end].copy_from_slice(src);
    end
}

#[inline]
fn read_u32_le(src: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        src[offset],
        src[offset + 1],
        src[offset + 2],
        src[offset + 3],
    ])
}

#[inline]
fn read_u64_le(src: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        src[offset],
        src[offset + 1],
        src[offset + 2],
        src[offset + 3],
        src[offset + 4],
        src[offset + 5],
        src[offset + 6],
        src[offset + 7],
    ])
}

#[inline]
fn verify_sha256_constant_time(data: &[u8], expected_digest: &[u8]) -> Result<(), SaveError> {
    if expected_digest.len() != SHA256_LEN {
        return Err(SaveError::ChecksumMismatch);
    }
    let actual = sha256(data);
    let mut diff = 0_u8;
    for (a, b) in actual.iter().zip(expected_digest.iter()) {
        diff |= a ^ b;
    }
    if diff == 0 {
        Ok(())
    } else {
        Err(SaveError::ChecksumMismatch)
    }
}
