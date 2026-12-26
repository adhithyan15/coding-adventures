//! The named reference workaround `png-sbit` (IC19 4.3).
//!
//! `sBIT` records how many bits of each sample were meaningful before the
//! picture was saved. It is advice: the stored samples are unchanged by it.
//!
//! ```text
//!   PNG = 8-byte signature, then chunks of
//!         length (4, big-endian) │ type (4) │ data (length) │ CRC (4)
//! ```
//!
//! `pngtopam` acts on the advice: it rescales to the smaller depth and, when
//! the three channels disagree, says on standard error that it cannot and
//! picks one. A tool that warns is not believed (and rescaled samples are not
//! the stored ones), so `pngtopam`, and only `pngtopam`, is given the file
//! without its `sBIT` chunks. No pixel data is touched, and our decoder gets
//! the original file.
//!
//! The chunks are walked, not searched: the letters `sBIT` inside another
//! chunk are left alone. Where the walk cannot follow the file, the rest is
//! kept as it is, so damage is never repaired.

use std::borrow::Cow;

/// Length of the PNG signature.
const SIGNATURE: usize = 8;

/// The bytes a chunk takes besides its data: length, type and CRC.
const FRAME: usize = 12;

/// The whole chunk at the start of `bytes`, if it is all there.
fn chunk(bytes: &[u8]) -> Option<&[u8]> {
    let length = u32::from_be_bytes(*bytes.first_chunk::<4>()?);
    let total = usize::try_from(length).ok()?.checked_add(FRAME)?;
    bytes.get(..total)
}

/// `png` without its `sBIT` chunks; borrowed when there is nothing to remove.
pub fn without_sbit(png: &[u8]) -> Cow<'_, [u8]> {
    let Some((signature, mut rest)) = png.split_at_checked(SIGNATURE) else {
        return Cow::Borrowed(png);
    };
    let mut kept = signature.to_vec();
    while let Some(next) = chunk(rest) {
        if next.get(4..8) != Some(b"sBIT") {
            kept.extend_from_slice(next);
        }
        rest = rest.get(next.len()..).unwrap_or_default();
    }
    kept.extend_from_slice(rest);
    if kept.len() == png.len() {
        Cow::Borrowed(png)
    } else {
        Cow::Owned(kept)
    }
}
