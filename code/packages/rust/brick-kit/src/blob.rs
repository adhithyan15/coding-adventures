//! # Blobs: a ROM image or a decode table as one digest (ING05 section 2.3)
//!
//! Some bricks are parameterised by *data*, not just sizes: a ROM holds an image, a port
//! decoder holds a table of address ranges. A `params` string cannot hold a megabyte, so it
//! holds a digest instead: `rom=sha256:<64 hex>`. The digest is taken over a **canonical byte
//! encoding**, so two spellings of the same data share one key and two different data never do.
//!
//! ```text
//!   image   words as little-endian integers of ceil(data_w / 8) bytes each, in address order,
//!           with TRAILING ZERO WORDS TRIMMED
//!   table   records (base, size, select) as three little-endian u64, sorted by base
//! ```
//!
//! Why trim trailing zeros? An address past the end of the image reads as zero, so an image
//! with 100 trailing zero words reads exactly like one without them. They are the same ROM, so
//! they get the same key (and the same netlist: the builder pads).
//!
//! Why sort the table? The order in which a designer typed the ranges has no meaning. Why
//! refuse overlap and misalignment? A decode table whose ranges overlap would let two chips
//! answer one address, which is a bug in the table, not a parameter. We refuse **before**
//! hashing so a broken table can never obtain a key.
//!
//! The digest is not the bare SHA-256 of those bytes: it is taken over
//! `brick-blob 1\n<image <bytes-per-word> | table>\n` followed by the bytes, so an image, a table
//! and an image of another word size never share a digest even when their bytes coincide.
//!
//! **What a digest cannot do: appear in a module name by itself.** `NetlistBuilder` shares a
//! module by name, so a ROM builder that names its module `rom_w8` for every image would hand
//! the second image the first one's netlist. Blob-parameterised builders therefore put
//! [`Blob::name_tag`] (the first 12 hex digits) **in the module name**
//! (`rom_image_3fa9c01b77de`), and [`crate::check_module_names`] tests that.

use coding_adventures_sha256::sha256_hex;
use std::fmt;

/// The most words an image may hold (4 Mi words): a hostile caller cannot make the kit hash an
/// unbounded buffer.
pub const MAX_IMAGE_WORDS: usize = 1 << 22;

/// The most records a table may hold.
pub const MAX_TABLE_RECORDS: usize = 4096;

/// Why a blob is refused. Every variant is a refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlobError {
    /// The data width is not 1 to 64 bits.
    Width,
    /// An image holds more than [`MAX_IMAGE_WORDS`] words, or a table more than
    /// [`MAX_TABLE_RECORDS`] records.
    TooLarge,
    /// A word of an image does not fit in the data width (the word's index).
    WordTooWide(usize),
    /// A table record has size 0, a size that is not a power of two, a base that is not a
    /// multiple of its size, or a range that runs past `u64::MAX` (the record's index in the
    /// order given).
    Misaligned(usize),
    /// Two records cover a common address (the indices, in the order given).
    Overlap(usize, usize),
}

impl fmt::Display for BlobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BlobError::Width => write!(f, "blob: the data width is 1 to 64 bits"),
            BlobError::TooLarge => write!(f, "blob: too many words or records"),
            BlobError::WordTooWide(i) => write!(f, "blob: word {i} does not fit the data width"),
            BlobError::Misaligned(i) => write!(
                f,
                "blob: record {i} is empty, not a power of two in size, not aligned to its size or past the address space"
            ),
            BlobError::Overlap(a, b) => write!(f, "blob: records {a} and {b} overlap"),
        }
    }
}

impl std::error::Error for BlobError {}

/// The digest of a canonical encoding, with the three spellings a key needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blob {
    digest: String,
}

impl Blob {
    /// The digest of `brick-blob 1\n<what>\n` followed by the canonical bytes. The leading
    /// words **separate the domains**: without them an image of `[1, 2]` at 8 bits and one
    /// word `0x0201` at 16 bits would hash alike, and so would an image and a table whose bytes
    /// coincide, and the empty image, the empty table and `sha256("")`.
    fn of(what: &str, bytes: &[u8]) -> Blob {
        let mut pre = format!("brick-blob 1\n{what}\n").into_bytes();
        pre.extend_from_slice(bytes);
        Blob {
            digest: sha256_hex(&pre),
        }
    }

    /// The 64 hex digits.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// `sha256:<64 hex>`: the value a `params` pair holds.
    pub fn param_value(&self) -> String {
        format!("sha256:{}", self.digest)
    }

    /// The first 12 hex digits: what a builder puts in the module name.
    pub fn name_tag(&self) -> &str {
        &self.digest[..12]
    }
}

/// The canonical bytes of a ROM image: `ceil(data_w / 8)`-byte little-endian words in address
/// order, trailing zero words trimmed.
///
/// ```
/// // 12-bit words take two bytes each; the trailing zero words vanish.
/// let bytes = brick_kit::blob::image_bytes(&[0x0123, 0x0FFF, 0, 0], 12).unwrap();
/// assert_eq!(bytes, vec![0x23, 0x01, 0xFF, 0x0F]);
/// ```
pub fn image_bytes(words: &[u64], data_w: u32) -> Result<Vec<u8>, BlobError> {
    if !(1..=64).contains(&data_w) {
        return Err(BlobError::Width);
    }
    if words.len() > MAX_IMAGE_WORDS {
        return Err(BlobError::TooLarge);
    }
    if let Some(i) = words
        .iter()
        .position(|&w| data_w < 64 && (w >> data_w) != 0)
    {
        return Err(BlobError::WordTooWide(i));
    }
    let kept = words.len() - words.iter().rev().take_while(|&&w| w == 0).count();
    let per = usize::try_from(data_w.div_ceil(8)).unwrap_or(8);
    let mut out = Vec::with_capacity(kept * per);
    for w in &words[..kept] {
        out.extend_from_slice(&w.to_le_bytes()[..per]);
    }
    Ok(out)
}

/// The blob of a ROM image (see [`image_bytes`]).
///
/// **The digest binds neither the depth nor the exact data width.** Trailing zero words are
/// dropped, and a word is `ceil(data_w / 8)` bytes, so `[1]` and `[1, 0, 0, 0]` share a digest
/// (they read alike everywhere), as do widths 5 and 8. **Every ROM brick's params must therefore
/// carry the depth and the data width as their own keys** (`depth=..;data_w=..;image=sha256:..`).
///
/// ```
/// use brick_kit::blob::image;
/// // Trailing zeros do not change the key: both read the same everywhere.
/// assert_eq!(image(&[1, 2], 8).unwrap(), image(&[1, 2, 0, 0, 0], 8).unwrap());
/// // A zero in the middle does.
/// assert_ne!(image(&[1, 0, 2], 8).unwrap(), image(&[1, 2], 8).unwrap());
/// // The data width is a *separate* parameter of the key; only the bytes per word are hashed.
/// assert_eq!(image(&[1, 2], 8).unwrap(), image(&[1, 2], 5).unwrap());
/// ```
pub fn image(words: &[u64], data_w: u32) -> Result<Blob, BlobError> {
    Ok(Blob::of(
        &format!("image {}", data_w.div_ceil(8)),
        &image_bytes(words, data_w)?,
    ))
}

/// One range of a decode table: the addresses `base .. base + size` select `select`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRecord {
    /// First address; a multiple of `size`.
    pub base: u64,
    /// Number of addresses; a power of two.
    pub size: u64,
    /// What the range selects (a chip-select line number, say).
    pub select: u64,
}

/// The canonical bytes of a decode table: each record as `base`, `size`, `select` in
/// little-endian `u64`, records sorted by `base` ascending.
///
/// ```
/// use brick_kit::blob::{table_bytes, TableRecord};
/// let a = TableRecord { base: 0, size: 16, select: 1 };
/// let b = TableRecord { base: 16, size: 16, select: 2 };
/// // The order the designer wrote the ranges in does not matter.
/// assert_eq!(table_bytes(&[a, b]).unwrap(), table_bytes(&[b, a]).unwrap());
/// assert_eq!(table_bytes(&[a, b]).unwrap().len(), 48);
/// ```
pub fn table_bytes(records: &[TableRecord]) -> Result<Vec<u8>, BlobError> {
    if records.len() > MAX_TABLE_RECORDS {
        return Err(BlobError::TooLarge);
    }
    for (i, r) in records.iter().enumerate() {
        let aligned = r.size.is_power_of_two()
            && r.base % r.size == 0
            && r.base.checked_add(r.size - 1).is_some();
        if !aligned {
            return Err(BlobError::Misaligned(i));
        }
    }
    // Sort an index list so an overlap can be reported with the caller's own indices.
    let mut order: Vec<usize> = (0..records.len()).collect();
    order.sort_by_key(|&i| (records[i].base, records[i].size, i));
    for pair in order.windows(2) {
        let (lo, hi) = (&records[pair[0]], &records[pair[1]]);
        // Aligned power-of-two ranges either nest or are disjoint, so it is enough to compare
        // each range's last address with the next range's first. `base + size - 1` cannot
        // overflow: checked above.
        if lo.base + (lo.size - 1) >= hi.base {
            return Err(BlobError::Overlap(pair[0], pair[1]));
        }
    }
    let mut out = Vec::with_capacity(records.len() * 24);
    for &i in &order {
        let r = &records[i];
        for v in [r.base, r.size, r.select] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    Ok(out)
}

/// The blob of a decode table (see [`table_bytes`]).
pub fn table(records: &[TableRecord]) -> Result<Blob, BlobError> {
    Ok(Blob::of("table", &table_bytes(records)?))
}
