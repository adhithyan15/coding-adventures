//! # Game Asset Pack (`game-asset-pack`, `GBL-055` / `ITEM-33`)
//!
//! Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, 100% pure integer/bytes, zero-allocation-hot-loop
//! deterministic content-addressed asset identity, canonical relative path
//! validation, and bounded `GAP1` binary pack codec.
//!
//! ## 1. Architectural Overview
//!
//! ```text
//!   (AssetKind, path: &str, payload: &[u8])
//!         │
//!         ▼  validate_asset_path (<= 128B, [a-z0-9._/-], no traversal/abs/drive)
//!   AssetId([u8; 32]) = SHA-256("GAP1-ASSET-ID-v1" || kind || path_len || path || len || payload)
//!         │
//!         ▼  AssetPack::insert (0-alloc after AssetPack::new; sorted by path)
//!   AssetPack { entries: Vec<AssetEntry>, payload: Vec<u8> }
//!         │
//!         ├──► encode(&pack, &mut wire)  ──► canonical GAP1 bytes (order-independent!)
//!         └──► decode(&wire, &mut dest)  ──► 2-pass validate + atomic commit (0-alloc)
//! ```
//!
//! ## 2. Canonical Relative Path Contract (`validate_asset_path`)
//!
//! | Rule | Accepted Example | Rejected Example | Error |
//! |------|------------------|------------------|-------|
//! | Non-empty | `"a"` | `""` | `EmptyPath` |
//! | Length `<= 128` | 128 ASCII bytes | 129 ASCII bytes | `PathTooLong` |
//! | Charset `[a-z0-9._/-]` | `"tiles/world_01-a.bin"` | `"Tiles/A.bin"`, `"a\\b"`, `"C:foo"`, `"a\0b"` | `InvalidPath` |
//! | No leading/trailing `/` | `"audio/hit.pcm"` | `"/etc/passwd"`, `"audio/"` | `InvalidPath` |
//! | No empty `//` segments | `"a/b/c"` | `"a//b"` | `InvalidPath` |
//! | No `.` or `..` segments | `"map.v1.bin"`, `"a..b"` | `"."`, `".."`, `"../a"`, `"a/../b"`, `"a/./b"` | `PathTraversal` |
//!
//! ## 3. Canonical `GAP1` Little-Endian Wire Layout
//!
//! ```text
//!   Offset     Size   Field
//!   ─────────  ─────  ────────────────────────────────────────────────────────
//!   0          4      magic               = b"GAP1"
//!   4          2      version             = 1u16 (LE)
//!   6          2      flags               = 0u16 (LE, reserved, must be 0)
//!   8          4      entry_count         = u32  (LE, 0..=MAX_ASSETS)
//!   12         4      total_payload_bytes = u32  (LE, 0..=MAX_PAYLOAD_BYTES)
//!   16         var    manifest[0..entry_count] (strictly sorted by path):
//!                       path_len(u8: 1..=128) | path_bytes | kind(u8: 1..=7) |
//!                       offset(u32 LE) | len(u32 LE) | asset_id([u8; 32])
//!   16+M       P      contiguous payload bytes (entry offsets packed 0..P)
//!   16+M+P     32     pack_sha256         = SHA-256(wire[0..16+M+P])
//! ```
//!
//! Because `AssetPack` maintains entries in strictly sorted path order and
//! `encode` writes contiguous payloads in sorted entry order starting from
//! canonical offset `0`, **insertion order never affects wire bytes**: two packs
//! with the same assets inserted in different orders emit bit-identical `GAP1`
//! bytes.
//!
//! ## 4. Security & Determinism Guarantees
//!
//! - **`CAP001` / `CAP002`**: `"capabilities": []`, `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, zero third-party dependencies.
//! - **Zero-Allocation Hot Path (`VER07`)**: Only `AssetPack::new` allocates.
//!   `clear`, `insert`, `get_by_path`, `get_by_id`, `encode`, and `decode`
//!   perform **0 B** of heap allocation.
//! - **Two-Pass Atomic `decode` (`CWE-20` / `CWE-22` / `CWE-190` / `CWE-345`)**:
//!   Pass 1 authenticates the trailing pack SHA-256, header bounds, path safety,
//!   canonical strict sort order, non-overlapping packed payload ranges, exact
//!   byte length, and every entry's content-addressed `AssetId` before Pass 2
//!   touches `dest`. Any error preserves `dest` completely unchanged.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::Sha256Hasher;

/// Generated pure capability witness module (`CAP001` / `VER08a`).
pub mod capabilities;
pub use capabilities::PureCapabilities;

/// Four-byte magic prefix identifying canonical `GAP1` asset pack wire payloads.
pub const WIRE_MAGIC: [u8; 4] = *b"GAP1";

/// Canonical `GAP1` wire format version (`1`).
pub const WIRE_VERSION: u16 = 1;

/// Maximum logical asset path length in ASCII bytes (`128`).
pub const MAX_PATH_LEN: usize = 128;

/// Maximum number of asset entries permitted in an [`AssetPack`] (`1_024`, `CWE-400`).
pub const MAX_ASSETS: usize = 1_024;

/// Maximum total payload bytes permitted in an [`AssetPack`] (`1 MiB = 1_048_576`, `CWE-400`).
pub const MAX_PAYLOAD_BYTES: usize = 1_048_576;

/// Byte length of a FIPS 180-4 SHA-256 digest (`32`).
pub const DIGEST_BYTES: usize = 32;

/// Fixed byte length of the `GAP1` wire header (`16` bytes).
pub const WIRE_HEADER_BYTES: usize = 16;

/// Fixed byte overhead per manifest entry excluding `path_bytes` (`42` bytes):
/// `path_len(1) + kind(1) + offset(4) + len(4) + asset_id(32)`.
pub const MANIFEST_ENTRY_FIXED_BYTES: usize = 42;

/// Minimum wire byte length of a single manifest entry (`43` bytes).
pub const MIN_MANIFEST_ENTRY_BYTES: usize = MANIFEST_ENTRY_FIXED_BYTES + 1;

/// Maximum wire byte length of a single manifest entry (`170` bytes).
pub const MAX_MANIFEST_ENTRY_BYTES: usize = MANIFEST_ENTRY_FIXED_BYTES + MAX_PATH_LEN;

/// Fixed byte length of the trailing pack SHA-256 digest (`32` bytes).
pub const WIRE_TRAILER_BYTES: usize = DIGEST_BYTES;

/// Minimum valid `GAP1` wire length (empty pack: `16 + 32 = 48` bytes).
pub const MIN_WIRE_BYTES: usize = WIRE_HEADER_BYTES + WIRE_TRAILER_BYTES;

/// Maximum valid `GAP1` wire length (`1_222_704` bytes).
pub const MAX_WIRE_BYTES: usize = WIRE_HEADER_BYTES
    + MAX_ASSETS * MAX_MANIFEST_ENTRY_BYTES
    + MAX_PAYLOAD_BYTES
    + WIRE_TRAILER_BYTES;

const ASSET_ID_DOMAIN: &[u8] = b"GAP1-ASSET-ID-v1";

/// Stable, copyable error codes returned by `game-asset-pack` operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetError {
    /// Configured `max_assets` or `max_payload_bytes` is zero or exceeds hard bounds.
    InvalidCapacity,
    /// Logical asset path is empty (`""`).
    EmptyPath,
    /// Logical asset path exceeds `MAX_PATH_LEN` (`128` bytes).
    PathTooLong,
    /// Logical asset path contains a `.` or `..` traversal segment (`CWE-22`).
    PathTraversal,
    /// Logical asset path violates canonical relative `[a-z0-9._/-]` syntax.
    InvalidPath,
    /// Asset kind wire discriminant is outside `1..=7`.
    InvalidAssetKind,
    /// Asset pack already contains an entry with the same logical path.
    DuplicatePath,
    /// Asset pack reached its configured `max_assets` capacity.
    PackFull,
    /// Payload or wire blob exceeds configured capacity or hard `MAX_*` limits.
    PayloadTooLarge,
    /// Checked integer arithmetic overflowed (`CWE-190`).
    ArithmeticOverflow,
    /// Caller-provided destination slice is smaller than the required wire size.
    BufferTooSmall,
    /// `GAP1` header magic did not equal `b"GAP1"`.
    InvalidMagic,
    /// `GAP1` wire format version is unsupported (expected `1`).
    UnsupportedVersion,
    /// `GAP1` header contained non-zero reserved flags or invalid header metadata.
    InvalidHeader,
    /// Wire input ended before header, manifest, payload, or trailing digest completed.
    TruncatedInput,
    /// Wire input contained unexpected trailing bytes after declared payload.
    TrailingBytes,
    /// Manifest entries are not strictly sorted by ascending canonical path order.
    NonCanonicalOrder,
    /// Entry `offset + len` exceeds declared `total_payload_bytes`.
    OutOfBoundsPayload,
    /// Entry payload byte range overlaps a preceding entry (`offset < expected`).
    OverlappingPayload,
    /// Entry payload offset leaves a gap or fails canonical packed layout.
    NonCanonicalLayout,
    /// Entry's stored `AssetId` did not match SHA-256 of `(kind, path, payload)`.
    EntryDigestMismatch,
    /// Trailing 32-byte pack SHA-256 digest did not match preceding wire bytes (`CWE-345`).
    ChecksumMismatch,
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidCapacity => "pack capacity or payload limit is zero or exceeds hard bound",
            Self::EmptyPath => "asset logical path must not be empty",
            Self::PathTooLong => "asset logical path exceeds MAX_PATH_LEN (128 bytes)",
            Self::PathTraversal => "asset logical path contains forbidden '.' or '..' segment",
            Self::InvalidPath => {
                "asset logical path must be relative lowercase ASCII [a-z0-9._/-] without leading/trailing/empty slashes"
            }
            Self::InvalidAssetKind => "asset kind tag must be in 1..=7",
            Self::DuplicatePath => "duplicate logical asset path in pack",
            Self::PackFull => "asset pack reached configured max_assets capacity",
            Self::PayloadTooLarge => "payload or wire size exceeds configured or hard capacity",
            Self::ArithmeticOverflow => "checked integer arithmetic overflow",
            Self::BufferTooSmall => "destination wire buffer is smaller than required size",
            Self::InvalidMagic => "invalid GAP1 magic bytes",
            Self::UnsupportedVersion => "unsupported GAP1 wire format version",
            Self::InvalidHeader => "invalid GAP1 header flags or metadata",
            Self::TruncatedInput => "truncated GAP1 wire input",
            Self::TrailingBytes => "unexpected trailing bytes in GAP1 wire input",
            Self::NonCanonicalOrder => "GAP1 manifest entries are not strictly sorted by path",
            Self::OutOfBoundsPayload => "GAP1 entry offset+len exceeds total_payload_bytes",
            Self::OverlappingPayload => "GAP1 entry payload range overlaps preceding entry",
            Self::NonCanonicalLayout => "GAP1 entry offsets do not form a canonical contiguous layout",
            Self::EntryDigestMismatch => "GAP1 entry AssetId SHA-256 digest mismatch",
            Self::ChecksumMismatch => "GAP1 pack trailing SHA-256 checksum mismatch",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for AssetError {}

// ---------------------------------------------------------------------------
// Warrant Contract Validators (matching code/specs/game-asset-pack.warrant)
// ---------------------------------------------------------------------------

/// Validates caller-configured `max_assets` (`1..=MAX_ASSETS`) per the Warrant contract.
#[inline]
pub const fn validate_max_assets(max_assets: usize) -> Result<bool, AssetError> {
    if max_assets >= 1 && max_assets <= MAX_ASSETS {
        Ok(true)
    } else {
        Err(AssetError::InvalidCapacity)
    }
}

/// Validates caller-configured `max_payload_bytes` (`1..=MAX_PAYLOAD_BYTES`) per the Warrant contract.
#[inline]
pub const fn validate_max_payload_bytes(max_payload_bytes: usize) -> Result<bool, AssetError> {
    if max_payload_bytes >= 1 && max_payload_bytes <= MAX_PAYLOAD_BYTES {
        Ok(true)
    } else {
        Err(AssetError::InvalidCapacity)
    }
}

/// Validates a canonical logical path length (`1..=MAX_PATH_LEN`) per the Warrant contract.
#[inline]
pub const fn validate_path_len(path_len: usize) -> Result<bool, AssetError> {
    if path_len == 0 {
        Err(AssetError::EmptyPath)
    } else if path_len > MAX_PATH_LEN {
        Err(AssetError::PathTooLong)
    } else {
        Ok(true)
    }
}

/// Validates a `GAP1` wire version (`== WIRE_VERSION`) per the Warrant contract.
#[inline]
pub const fn validate_wire_version(version: u16) -> Result<bool, AssetError> {
    if version == WIRE_VERSION {
        Ok(true)
    } else {
        Err(AssetError::UnsupportedVersion)
    }
}

/// Validates a raw [`AssetKind`] wire tag (`1..=7`) per the Warrant contract.
#[inline]
pub const fn validate_asset_kind(kind: u8) -> Result<bool, AssetError> {
    if kind >= 1 && kind <= 7 {
        Ok(true)
    } else {
        Err(AssetError::InvalidAssetKind)
    }
}

/// Validates a `GAP1` wire blob length (`MIN_WIRE_BYTES..=MAX_WIRE_BYTES`) per the Warrant contract.
#[inline]
pub const fn validate_wire_len(wire_len: usize) -> Result<bool, AssetError> {
    if wire_len < MIN_WIRE_BYTES {
        Err(AssetError::TruncatedInput)
    } else if wire_len > MAX_WIRE_BYTES {
        Err(AssetError::PayloadTooLarge)
    } else {
        Ok(true)
    }
}

/// Validates an entry payload byte range `(offset, len)` against `total_payload`
/// per the Warrant contract (`CWE-190` / `CWE-20`).
#[inline]
pub const fn validate_entry_range(
    offset: u32,
    len: u32,
    total_payload: u32,
) -> Result<bool, AssetError> {
    if (total_payload as usize) > MAX_PAYLOAD_BYTES {
        return Err(AssetError::PayloadTooLarge);
    }
    if (offset as u64) + (len as u64) > (total_payload as u64) {
        return Err(AssetError::OutOfBoundsPayload);
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// Asset Kind, Path Validation, and Content-Addressed Identity
// ---------------------------------------------------------------------------

/// Typed category tag for portable game assets stored in an [`AssetPack`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[repr(u8)]
pub enum AssetKind {
    /// Grid tilemap data (`1`).
    Tilemap = 1,
    /// Indexed or RGBA sprite sheet (`2`).
    SpriteSheet = 2,
    /// Color palette table (`3`).
    Palette = 3,
    /// Synthesized or sampled audio patch (`4`).
    AudioPatch = 4,
    /// Game level / stage layout data (`5`).
    LevelData = 5,
    /// Bytecode, shader, or deterministic script (`6`).
    ShaderOrScript = 6,
    /// Generic opaque binary asset (`7`).
    BinaryBlob = 7,
}

impl AssetKind {
    /// Returns the canonical `u8` wire discriminant (`1..=7`).
    #[inline]
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    /// Decodes a `u8` wire discriminant into [`AssetKind`], rejecting unknown tags.
    #[inline]
    pub const fn from_u8(raw: u8) -> Result<Self, AssetError> {
        match raw {
            1 => Ok(Self::Tilemap),
            2 => Ok(Self::SpriteSheet),
            3 => Ok(Self::Palette),
            4 => Ok(Self::AudioPatch),
            5 => Ok(Self::LevelData),
            6 => Ok(Self::ShaderOrScript),
            7 => Ok(Self::BinaryBlob),
            _ => Err(AssetError::InvalidAssetKind),
        }
    }
}

/// Validates raw ASCII path bytes according to the canonical relative path contract.
///
/// Rejects empty strings, lengths `> MAX_PATH_LEN`, leading/trailing `/`,
/// repeated `//`, `.` and `..` traversal segments (`CWE-22`), backslashes `\`,
/// colons / Windows drive letters (`C:foo`), NUL bytes, control characters,
/// uppercase ASCII, and non-ASCII bytes.
pub fn validate_asset_path_bytes(bytes: &[u8]) -> Result<(), AssetError> {
    let _ = validate_path_len(bytes.len())?;

    for &b in bytes {
        let allowed = matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'/' | b'-');
        if !allowed {
            return Err(AssetError::InvalidPath);
        }
    }

    if bytes[0] == b'/' || bytes[bytes.len() - 1] == b'/' {
        return Err(AssetError::InvalidPath);
    }

    for seg in bytes.split(|&b| b == b'/') {
        if seg.is_empty() {
            return Err(AssetError::InvalidPath);
        }
        if seg == b"." || seg == b".." {
            return Err(AssetError::PathTraversal);
        }
    }

    Ok(())
}

/// Validates a canonical relative logical asset path string (`CWE-22` / `CWE-20`).
#[inline]
pub fn validate_asset_path(path: &str) -> Result<(), AssetError> {
    validate_asset_path_bytes(path.as_bytes())
}

/// Content-addressed FIPS 180-4 SHA-256 identity of an asset's `(kind, path, payload)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct AssetId(pub [u8; DIGEST_BYTES]);

impl AssetId {
    /// Wraps a raw 32-byte SHA-256 digest as an [`AssetId`].
    #[inline]
    pub const fn from_bytes(bytes: [u8; DIGEST_BYTES]) -> Self {
        Self(bytes)
    }

    /// Returns the underlying 32-byte SHA-256 digest slice.
    #[inline]
    pub const fn as_bytes(&self) -> &[u8; DIGEST_BYTES] {
        &self.0
    }

    /// Computes the canonical content-addressed [`AssetId`] for `(kind, path, payload)`.
    ///
    /// Validates `path` and checks `payload.len() <= MAX_PAYLOAD_BYTES` before
    /// hashing the domain-separated, length-prefixed preimage.
    #[inline]
    pub fn compute(kind: AssetKind, path: &str, payload: &[u8]) -> Result<Self, AssetError> {
        Self::compute_bytes(kind, path.as_bytes(), payload)
    }

    /// Computes the canonical content-addressed [`AssetId`] from validated ASCII path bytes.
    pub fn compute_bytes(
        kind: AssetKind,
        path_bytes: &[u8],
        payload: &[u8],
    ) -> Result<Self, AssetError> {
        validate_asset_path_bytes(path_bytes)?;
        if payload.len() > MAX_PAYLOAD_BYTES {
            return Err(AssetError::PayloadTooLarge);
        }
        Ok(compute_asset_id_unchecked(kind, path_bytes, payload))
    }
}

/// Computes `SHA-256(ASSET_ID_DOMAIN || kind(u8) || path_len(u8) || path || payload_len(u64 LE) || payload)`
/// for already-validated inputs.
fn compute_asset_id_unchecked(kind: AssetKind, path_bytes: &[u8], payload: &[u8]) -> AssetId {
    let mut hasher = Sha256Hasher::new();
    hasher.update(ASSET_ID_DOMAIN);
    hasher.update(&[kind.to_u8(), path_bytes.len() as u8]);
    hasher.update(path_bytes);
    hasher.update(&(payload.len() as u64).to_le_bytes());
    hasher.update(payload);
    AssetId(hasher.digest())
}

/// Constant-time 32-byte digest comparison returning `true` iff all bytes match.
#[inline]
fn constant_time_eq_32(lhs: &[u8; DIGEST_BYTES], rhs: &[u8; DIGEST_BYTES]) -> bool {
    let mut diff = 0_u8;
    for (&a, &b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

// ---------------------------------------------------------------------------
// Inline-Path Asset Entry & Pre-Allocated Asset Pack
// ---------------------------------------------------------------------------

/// Metadata record for a single asset stored inside an [`AssetPack`].
///
/// The logical path is stored inline in `[u8; MAX_PATH_LEN]` + `u8` length so
/// inserting or decoding entries performs **0 B** of per-entry heap allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssetEntry {
    path: [u8; MAX_PATH_LEN],
    path_len: u8,
    kind: AssetKind,
    id: AssetId,
    offset: u32,
    len: u32,
}

impl AssetEntry {
    /// Builds a validated inline entry from canonical path bytes and metadata.
    fn from_validated(
        path_bytes: &[u8],
        kind: AssetKind,
        id: AssetId,
        offset: u32,
        len: u32,
    ) -> Self {
        let mut path = [0_u8; MAX_PATH_LEN];
        path[..path_bytes.len()].copy_from_slice(path_bytes);
        Self {
            path,
            path_len: path_bytes.len() as u8,
            kind,
            id,
            offset,
            len,
        }
    }

    /// Returns the logical asset path as ASCII bytes.
    #[inline]
    pub fn path_bytes(&self) -> &[u8] {
        &self.path[..self.path_len as usize]
    }

    /// Returns the logical asset path as a `&str`.
    #[inline]
    pub fn path(&self) -> &str {
        core::str::from_utf8(self.path_bytes()).unwrap_or("")
    }

    /// Returns the asset's typed [`AssetKind`].
    #[inline]
    pub const fn kind(&self) -> AssetKind {
        self.kind
    }

    /// Returns the asset's content-addressed [`AssetId`].
    #[inline]
    pub const fn id(&self) -> AssetId {
        self.id
    }

    /// Returns the byte offset of this asset's payload inside its owning [`AssetPack`].
    #[inline]
    pub const fn offset(&self) -> u32 {
        self.offset
    }

    /// Returns the byte length of this asset's payload.
    #[inline]
    pub const fn len(&self) -> u32 {
        self.len
    }

    /// Returns `true` if this asset has a zero-byte payload.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Bounded, pre-allocated, deterministic asset pack holding up to `max_assets`
/// entries in strictly sorted canonical path order and up to `max_payload_bytes`
/// contiguous payload bytes.
///
/// After [`AssetPack::new`], all hot-path operations (`clear`, `insert`,
/// `get_by_path`, `get_by_id`, `encode`, and `decode`) perform **0 B** of heap
/// allocation.
#[derive(Clone, Debug)]
pub struct AssetPack {
    max_assets: usize,
    max_payload_bytes: usize,
    entries: Vec<AssetEntry>,
    payload: Vec<u8>,
    payload_len: usize,
}

impl PartialEq for AssetPack {
    /// Compares two packs semantically by their canonical sorted entries and payloads,
    /// independent of insertion order or unused capacity.
    fn eq(&self, other: &Self) -> bool {
        if self.entries.len() != other.entries.len() || self.payload_len != other.payload_len {
            return false;
        }
        self.entries
            .iter()
            .zip(other.entries.iter())
            .all(|(lhs, rhs)| {
                lhs.path_bytes() == rhs.path_bytes()
                    && lhs.kind == rhs.kind
                    && lhs.id == rhs.id
                    && self.payload_of(lhs) == other.payload_of(rhs)
            })
    }
}

impl Eq for AssetPack {}

impl AssetPack {
    /// Allocates a bounded [`AssetPack`] up front with fixed entry and payload capacities.
    ///
    /// # Errors
    /// Returns [`AssetError::InvalidCapacity`] if `max_assets` is outside
    /// `1..=MAX_ASSETS` or `max_payload_bytes` is outside `1..=MAX_PAYLOAD_BYTES`.
    pub fn new(max_assets: usize, max_payload_bytes: usize) -> Result<Self, AssetError> {
        let _ = validate_max_assets(max_assets)?;
        let _ = validate_max_payload_bytes(max_payload_bytes)?;
        Ok(Self {
            max_assets,
            max_payload_bytes,
            entries: Vec::with_capacity(max_assets),
            payload: vec![0_u8; max_payload_bytes],
            payload_len: 0,
        })
    }

    /// Resets the pack to empty in O(1) while retaining all pre-allocated buffers (`0 B` alloc).
    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
        self.payload_len = 0;
    }

    /// Inserts an asset into the pack in strictly sorted path order (`0 B` alloc).
    ///
    /// Validates the path, capacity bounds, and path uniqueness before mutating
    /// any state, leaving the pack completely untouched on any error.
    pub fn insert(
        &mut self,
        kind: AssetKind,
        path: &str,
        data: &[u8],
    ) -> Result<AssetId, AssetError> {
        let path_bytes = path.as_bytes();
        validate_asset_path_bytes(path_bytes)?;

        if self.entries.len() >= self.max_assets {
            return Err(AssetError::PackFull);
        }

        let new_payload_len = self
            .payload_len
            .checked_add(data.len())
            .ok_or(AssetError::ArithmeticOverflow)?;
        if new_payload_len > self.max_payload_bytes {
            return Err(AssetError::PayloadTooLarge);
        }

        let insert_idx = match self
            .entries
            .binary_search_by(|entry| entry.path_bytes().cmp(path_bytes))
        {
            Ok(_) => return Err(AssetError::DuplicatePath),
            Err(idx) => idx,
        };

        let id = compute_asset_id_unchecked(kind, path_bytes, data);
        let offset = self.payload_len;
        self.payload[offset..new_payload_len].copy_from_slice(data);
        self.payload_len = new_payload_len;

        let entry =
            AssetEntry::from_validated(path_bytes, kind, id, offset as u32, data.len() as u32);
        self.entries.insert(insert_idx, entry);

        Ok(id)
    }

    /// Looks up an asset entry by its canonical logical path via binary search (`0 B` alloc).
    #[inline]
    pub fn get_by_path(&self, path: &str) -> Option<&AssetEntry> {
        let idx = self
            .entries
            .binary_search_by(|entry| entry.path_bytes().cmp(path.as_bytes()))
            .ok()?;
        self.entries.get(idx)
    }

    /// Looks up an asset entry by its content-addressed [`AssetId`] (`0 B` alloc).
    #[inline]
    pub fn get_by_id(&self, id: &AssetId) -> Option<&AssetEntry> {
        self.entries
            .iter()
            .find(|entry| constant_time_eq_32(&entry.id.0, &id.0))
    }

    /// Returns the payload byte slice corresponding to `entry`.
    #[inline]
    pub fn payload_of(&self, entry: &AssetEntry) -> &[u8] {
        let start = entry.offset as usize;
        let end = start.saturating_add(entry.len as usize);
        self.payload.get(start..end).unwrap_or(&[])
    }

    /// Looks up an entry and its payload slice by logical path (`0 B` alloc).
    #[inline]
    pub fn get_payload_by_path(&self, path: &str) -> Option<(&AssetEntry, &[u8])> {
        let entry = self.get_by_path(path)?;
        Some((entry, self.payload_of(entry)))
    }

    /// Looks up an entry and its payload slice by [`AssetId`] (`0 B` alloc).
    #[inline]
    pub fn get_payload_by_id(&self, id: &AssetId) -> Option<(&AssetEntry, &[u8])> {
        let entry = self.get_by_id(id)?;
        Some((entry, self.payload_of(entry)))
    }

    /// Returns all entries in canonical ascending lexicographical path order.
    #[inline]
    pub fn entries(&self) -> &[AssetEntry] {
        &self.entries
    }

    /// Returns the number of stored asset entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if the pack currently contains zero entries.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the configured maximum number of asset entries (`<= MAX_ASSETS`).
    #[inline]
    pub const fn max_assets(&self) -> usize {
        self.max_assets
    }

    /// Returns the configured maximum total payload bytes (`<= MAX_PAYLOAD_BYTES`).
    #[inline]
    pub const fn max_payload_bytes(&self) -> usize {
        self.max_payload_bytes
    }

    /// Returns the total active payload bytes currently stored in the pack.
    #[inline]
    pub const fn payload_len(&self) -> usize {
        self.payload_len
    }

    /// Computes the exact `GAP1` encoded wire byte length for this pack.
    pub fn encoded_size(&self) -> Result<usize, AssetError> {
        let mut manifest_bytes = 0_usize;
        for entry in &self.entries {
            let entry_bytes = MANIFEST_ENTRY_FIXED_BYTES
                .checked_add(entry.path_len as usize)
                .ok_or(AssetError::ArithmeticOverflow)?;
            manifest_bytes = manifest_bytes
                .checked_add(entry_bytes)
                .ok_or(AssetError::ArithmeticOverflow)?;
        }

        let body_bytes = WIRE_HEADER_BYTES
            .checked_add(manifest_bytes)
            .and_then(|n| n.checked_add(self.payload_len))
            .ok_or(AssetError::ArithmeticOverflow)?;
        let total_bytes = body_bytes
            .checked_add(WIRE_TRAILER_BYTES)
            .ok_or(AssetError::ArithmeticOverflow)?;

        if total_bytes > MAX_WIRE_BYTES {
            return Err(AssetError::PayloadTooLarge);
        }

        Ok(total_bytes)
    }

    /// Computes the canonical `GAP1` SHA-256 pack digest without requiring a scratch buffer (`0 B` alloc).
    pub fn canonical_pack_digest(&self) -> Result<[u8; DIGEST_BYTES], AssetError> {
        let _ = self.encoded_size()?;
        let mut hasher = Sha256Hasher::new();
        hasher.update(&WIRE_MAGIC);
        hasher.update(&WIRE_VERSION.to_le_bytes());
        hasher.update(&0_u16.to_le_bytes());
        hasher.update(&(self.entries.len() as u32).to_le_bytes());
        hasher.update(&(self.payload_len as u32).to_le_bytes());

        let mut canonical_offset = 0_u32;
        for entry in &self.entries {
            hasher.update(&[entry.path_len]);
            hasher.update(entry.path_bytes());
            hasher.update(&[entry.kind.to_u8()]);
            hasher.update(&canonical_offset.to_le_bytes());
            hasher.update(&entry.len.to_le_bytes());
            hasher.update(entry.id.as_bytes());
            canonical_offset = canonical_offset
                .checked_add(entry.len)
                .ok_or(AssetError::ArithmeticOverflow)?;
        }

        for entry in &self.entries {
            hasher.update(self.payload_of(entry));
        }

        Ok(hasher.digest())
    }

    /// Encodes this pack into `out` in canonical `GAP1` little-endian format (`0 B` alloc).
    #[inline]
    pub fn encode_into(&self, out: &mut [u8]) -> Result<usize, AssetError> {
        encode(self, out)
    }

    /// Decodes a canonical `GAP1` wire buffer into `self` atomically (`0 B` alloc).
    #[inline]
    pub fn decode_from(&mut self, wire: &[u8]) -> Result<(), AssetError> {
        decode(wire, self)
    }
}

// ---------------------------------------------------------------------------
// Canonical GAP1 Binary Wire Codec (Zero-Alloc, Two-Pass Atomic)
// ---------------------------------------------------------------------------

/// Encodes `pack` into `out` in canonical `GAP1` little-endian wire format (`0 B` alloc).
///
/// Entries are always emitted in sorted logical path order with sequential
/// canonical payload offsets starting at `0`, followed by contiguous payload
/// bytes and a trailing 32-byte FIPS 180-4 SHA-256 pack digest.
///
/// # Errors
/// Returns [`AssetError::BufferTooSmall`] if `out.len()` is smaller than
/// `pack.encoded_size()`, leaving `out` completely untouched.
pub fn encode(pack: &AssetPack, out: &mut [u8]) -> Result<usize, AssetError> {
    let needed = pack.encoded_size()?;
    if out.len() < needed {
        return Err(AssetError::BufferTooSmall);
    }

    let body_end = needed - WIRE_TRAILER_BYTES;
    let mut cursor = 0_usize;

    // 16-byte GAP1 header
    out[cursor..cursor + 4].copy_from_slice(&WIRE_MAGIC);
    cursor += 4;
    out[cursor..cursor + 2].copy_from_slice(&WIRE_VERSION.to_le_bytes());
    cursor += 2;
    out[cursor..cursor + 2].copy_from_slice(&0_u16.to_le_bytes());
    cursor += 2;
    out[cursor..cursor + 4].copy_from_slice(&(pack.entries.len() as u32).to_le_bytes());
    cursor += 4;
    out[cursor..cursor + 4].copy_from_slice(&(pack.payload_len as u32).to_le_bytes());
    cursor += 4;

    // Sorted manifest table with canonical packed offsets
    let mut canonical_offset = 0_u32;
    for entry in &pack.entries {
        out[cursor] = entry.path_len;
        cursor += 1;
        let path_bytes = entry.path_bytes();
        out[cursor..cursor + path_bytes.len()].copy_from_slice(path_bytes);
        cursor += path_bytes.len();
        out[cursor] = entry.kind.to_u8();
        cursor += 1;
        out[cursor..cursor + 4].copy_from_slice(&canonical_offset.to_le_bytes());
        cursor += 4;
        out[cursor..cursor + 4].copy_from_slice(&entry.len.to_le_bytes());
        cursor += 4;
        out[cursor..cursor + DIGEST_BYTES].copy_from_slice(entry.id.as_bytes());
        cursor += DIGEST_BYTES;

        canonical_offset = canonical_offset
            .checked_add(entry.len)
            .ok_or(AssetError::ArithmeticOverflow)?;
    }

    // Contiguous payload bytes in sorted path order
    for entry in &pack.entries {
        let bytes = pack.payload_of(entry);
        out[cursor..cursor + bytes.len()].copy_from_slice(bytes);
        cursor += bytes.len();
    }

    debug_assert_eq!(cursor, body_end);

    let mut hasher = Sha256Hasher::new();
    hasher.update(&out[..body_end]);
    let digest = hasher.digest();
    out[body_end..needed].copy_from_slice(&digest);

    Ok(needed)
}

#[inline]
fn read_u16_le(buf: &[u8], offset: usize) -> Result<u16, AssetError> {
    let slice = buf
        .get(offset..offset + 2)
        .ok_or(AssetError::TruncatedInput)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn read_u32_le(buf: &[u8], offset: usize) -> Result<u32, AssetError> {
    let slice = buf
        .get(offset..offset + 4)
        .ok_or(AssetError::TruncatedInput)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn read_digest(buf: &[u8], offset: usize) -> Result<[u8; DIGEST_BYTES], AssetError> {
    let slice = buf
        .get(offset..offset + DIGEST_BYTES)
        .ok_or(AssetError::TruncatedInput)?;
    let mut out = [0_u8; DIGEST_BYTES];
    out.copy_from_slice(slice);
    Ok(out)
}

/// Decodes a canonical `GAP1` wire buffer into `dest` using a two-pass atomic validator (`0 B` alloc).
///
/// Pass 1 verifies:
/// 1. Wire bounds (`MIN_WIRE_BYTES..=MAX_WIRE_BYTES`).
/// 2. Constant-time trailing 32-byte SHA-256 pack integrity digest (`CWE-345`).
/// 3. Header magic (`b"GAP1"`), version (`1`), zero reserved flags, entry count, and payload limits.
/// 4. Every manifest entry's path validity (`CWE-22`/`CWE-20`), strict ascending canonical sort
///    order, duplicate rejection, kind discriminant (`1..=7`), checked `offset + len` (`CWE-190`),
///    non-overlapping canonical contiguous layout, and exact payload slice length (`TrailingBytes`).
/// 5. Every entry's content-addressed `AssetId` SHA-256 against its payload bytes.
///
/// Only after Pass 1 succeeds in full does Pass 2 clear and populate `dest`.
/// On any error, `dest` is preserved **completely untouched**.
pub fn decode(wire: &[u8], dest: &mut AssetPack) -> Result<(), AssetError> {
    let _ = validate_wire_len(wire.len())?;

    let body_end = wire.len() - WIRE_TRAILER_BYTES;
    let body = &wire[..body_end];
    let expected_trailer = read_digest(wire, body_end)?;

    let mut hasher = Sha256Hasher::new();
    hasher.update(body);
    let actual_trailer = hasher.digest();
    if !constant_time_eq_32(&actual_trailer, &expected_trailer) {
        return Err(AssetError::ChecksumMismatch);
    }

    if body.len() < WIRE_HEADER_BYTES {
        return Err(AssetError::TruncatedInput);
    }
    if body[0..4] != WIRE_MAGIC {
        return Err(AssetError::InvalidMagic);
    }
    let version = read_u16_le(body, 4)?;
    let _ = validate_wire_version(version)?;
    let flags = read_u16_le(body, 6)?;
    if flags != 0 {
        return Err(AssetError::InvalidHeader);
    }

    let entry_count = read_u32_le(body, 8)? as usize;
    let total_payload_u32 = read_u32_le(body, 12)?;
    let total_payload = total_payload_u32 as usize;

    if entry_count > MAX_ASSETS || entry_count > dest.max_assets {
        return Err(AssetError::PackFull);
    }
    if total_payload > MAX_PAYLOAD_BYTES || total_payload > dest.max_payload_bytes {
        return Err(AssetError::PayloadTooLarge);
    }

    // Pass 1a: Validate manifest table structure, paths, canonical sort, and ranges.
    let mut cursor = WIRE_HEADER_BYTES;
    let mut prev_path: Option<&[u8]> = None;
    let mut expected_offset = 0_u32;

    for _ in 0..entry_count {
        let path_len = *body.get(cursor).ok_or(AssetError::TruncatedInput)? as usize;
        let _ = validate_path_len(path_len)?;
        cursor += 1;

        let path_end = cursor
            .checked_add(path_len)
            .ok_or(AssetError::ArithmeticOverflow)?;
        let entry_tail_end = path_end
            .checked_add(1 + 4 + 4 + DIGEST_BYTES)
            .ok_or(AssetError::ArithmeticOverflow)?;
        if entry_tail_end > body_end {
            return Err(AssetError::TruncatedInput);
        }

        let path_bytes = &body[cursor..path_end];
        validate_asset_path_bytes(path_bytes)?;

        if let Some(prev) = prev_path {
            match prev.cmp(path_bytes) {
                core::cmp::Ordering::Equal => return Err(AssetError::DuplicatePath),
                core::cmp::Ordering::Greater => return Err(AssetError::NonCanonicalOrder),
                core::cmp::Ordering::Less => {}
            }
        }
        prev_path = Some(path_bytes);

        let kind_raw = body[path_end];
        let _ = AssetKind::from_u8(kind_raw)?;
        let offset = read_u32_le(body, path_end + 1)?;
        let len = read_u32_le(body, path_end + 5)?;

        let end_offset = offset
            .checked_add(len)
            .ok_or(AssetError::ArithmeticOverflow)?;
        if end_offset > total_payload_u32 {
            return Err(AssetError::OutOfBoundsPayload);
        }
        if offset < expected_offset {
            return Err(AssetError::OverlappingPayload);
        }
        if offset > expected_offset {
            return Err(AssetError::NonCanonicalLayout);
        }
        expected_offset = end_offset;

        cursor = entry_tail_end;
    }

    if expected_offset != total_payload_u32 {
        return Err(AssetError::NonCanonicalLayout);
    }

    let manifest_end = cursor;
    let payload_end = manifest_end
        .checked_add(total_payload)
        .ok_or(AssetError::ArithmeticOverflow)?;
    if payload_end > body_end {
        return Err(AssetError::TruncatedInput);
    }
    if payload_end < body_end {
        return Err(AssetError::TrailingBytes);
    }

    let payload_slice = &body[manifest_end..payload_end];

    // Pass 1b: Authenticate every entry's content-addressed AssetId against its payload.
    let mut verify_cursor = WIRE_HEADER_BYTES;
    for _ in 0..entry_count {
        let path_len = body[verify_cursor] as usize;
        verify_cursor += 1;
        let path_end = verify_cursor + path_len;
        let path_bytes = &body[verify_cursor..path_end];
        let kind = AssetKind::from_u8(body[path_end])?;
        let offset = read_u32_le(body, path_end + 1)? as usize;
        let len = read_u32_le(body, path_end + 5)? as usize;
        let expected_id = read_digest(body, path_end + 9)?;

        let entry_payload = &payload_slice[offset..offset + len];
        let actual_id = compute_asset_id_unchecked(kind, path_bytes, entry_payload);
        if !constant_time_eq_32(&actual_id.0, &expected_id) {
            return Err(AssetError::EntryDigestMismatch);
        }

        verify_cursor = path_end + 1 + 4 + 4 + DIGEST_BYTES;
    }

    // Pass 2: Atomic commit into destination pack (cannot fail, 0 B heap allocation).
    dest.clear();
    dest.payload[..total_payload].copy_from_slice(payload_slice);
    dest.payload_len = total_payload;

    let mut commit_cursor = WIRE_HEADER_BYTES;
    for _ in 0..entry_count {
        let path_len = body[commit_cursor] as usize;
        commit_cursor += 1;
        let path_end = commit_cursor + path_len;
        let path_bytes = &body[commit_cursor..path_end];
        let kind = AssetKind::from_u8(body[path_end])?;
        let offset = read_u32_le(body, path_end + 1)?;
        let len = read_u32_le(body, path_end + 5)?;
        let id = AssetId(read_digest(body, path_end + 9)?);

        dest.entries.push(AssetEntry::from_validated(
            path_bytes, kind, id, offset, len,
        ));
        commit_cursor = path_end + 1 + 4 + 4 + DIGEST_BYTES;
    }

    Ok(())
}
