//! NN38e mask replay from an absolute draw cursor, with caller-owned storage.

use core::fmt;

const INCREMENT: u64 = 0x9e37_79b9_7f4a_7c15;
const THRESHOLD_DOMAIN: u64 = 1 << 32;

/// Refusal to write a mask interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskError {
    /// The drop threshold exceeds the number of distinct upper words.
    InvalidThreshold,
    /// The exclusive next draw index cannot be represented as a `u64`.
    CursorOverflow,
}

impl fmt::Display for MaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidThreshold => "drop threshold must be at most 2^32",
            Self::CursorOverflow => "exclusive dropout draw cursor exceeds u64::MAX",
        })
    }
}

impl std::error::Error for MaskError {}

/// Write canonical keep bytes and return the exclusive next draw index.
///
/// Each SplitMix64 word contributes its upper 32 bits. A value strictly below
/// `drop_threshold` writes `0` to drop the lane. The remaining values write
/// `1` to keep it. For instance, a threshold of `1 << 29` drops one eighth of
/// the upper-word domain.
///
/// SplitMix64 is used here for reproducible masks. The caller owns the seed,
/// absolute zero-based draw cursor, and scaling applied after the mask.
///
/// # Errors
///
/// `drop_threshold` above `2^32` returns [`MaskError::InvalidThreshold`].
/// An unrepresentable exclusive next cursor returns [`MaskError::CursorOverflow`].
/// Both checks finish before any byte of `mask` is written.
pub fn write_dropout_mask(
    seed: u64,
    first_draw: u64,
    drop_threshold: u64,
    mask: &mut [u8],
) -> Result<u64, MaskError> {
    if drop_threshold > THRESHOLD_DOMAIN {
        return Err(MaskError::InvalidThreshold);
    }
    let draws = u64::try_from(mask.len()).map_err(|_| MaskError::CursorOverflow)?;
    let next_draw = first_draw
        .checked_add(draws)
        .ok_or(MaskError::CursorOverflow)?;

    // Jump directly to the state before the first requested draw. One
    // wrapped increment per byte then yields seed + (i + 1) * INCREMENT
    // modulo 2^64, independently of the checked cursor arithmetic above.
    let mut state = seed.wrapping_add(first_draw.wrapping_mul(INCREMENT));
    for byte in mask {
        state = state.wrapping_add(INCREMENT);
        *byte = u8::from((mix(state) >> 32) >= drop_threshold);
    }
    Ok(next_draw)
}

fn mix(state: u64) -> u64 {
    let mixed = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}
