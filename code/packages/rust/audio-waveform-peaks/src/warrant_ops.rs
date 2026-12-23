//! Exact-domain `u64` validation and geometry operations matching
//! `code/specs/audio-waveform-peaks.warrant` (`AUD07` / `VER04h`).
//!
//! All 7 functions execute purely in checked `u64` arithmetic with zero
//! heap allocation, zero floating-point math, zero recursion, and zero panics.

use crate::error::{
    PeaksError, MAX_CHUNK_FRAMES, MAX_LEVELS, MAX_QUERY_BINS, MAX_SOURCE_FRAMES, MAX_TILES,
    MAX_WORK_BUDGET,
};

/// Validated total frame count returned by [`validate_chunk_bounds_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameTotal {
    /// Total frame count after appending a chunk.
    pub frames: u64,
}

/// Selected mipmap level and stride (`2^level`) returned by [`select_mip_level_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MipChoice {
    /// Mipmap level index (`0..MAX_LEVELS`).
    pub level: u64,
    /// Stride in frames (`2^level`).
    pub stride: u64,
}

/// Validated cumulative tile count returned by [`validate_tile_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileCount {
    /// Total 2D spectrogram tiles (`<= MAX_TILES`).
    pub tiles: u64,
}

/// Remaining work budget returned by [`validate_work_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetRemaining {
    /// Remaining work units after deduction.
    pub remaining: u64,
}

/// Validate a half-open frame range `[start_frame, end_frame)` against
/// `total_frames` and [`MAX_SOURCE_FRAMES`].
pub fn validate_frame_range_u64(
    start_frame: u64,
    end_frame: u64,
    total_frames: u64,
) -> Result<(u64, u64), PeaksError> {
    if total_frames > MAX_SOURCE_FRAMES {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            actual: total_frames,
            max: MAX_SOURCE_FRAMES,
        });
    }
    if start_frame >= end_frame {
        return Err(PeaksError::InvalidParameter {
            field: "start_frame",
            reason: "start_frame must be strictly less than end_frame".to_string(),
        });
    }
    if end_frame > total_frames {
        return Err(PeaksError::OutOfBounds {
            context: "end_frame exceeds total_frames",
        });
    }
    Ok((start_frame, end_frame))
}

/// Validate appending `chunk_frames` onto `current_frames`, checking
/// `1..=MAX_CHUNK_FRAMES`, `u64` overflow, and [`MAX_SOURCE_FRAMES`].
pub fn validate_chunk_bounds_u64(
    current_frames: u64,
    chunk_frames: u64,
) -> Result<FrameTotal, PeaksError> {
    if chunk_frames == 0 {
        return Err(PeaksError::InvalidParameter {
            field: "chunk_frames",
            reason: "chunk length must be >= 1".to_string(),
        });
    }
    if chunk_frames > MAX_CHUNK_FRAMES as u64 {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_CHUNK_FRAMES",
            actual: chunk_frames,
            max: MAX_CHUNK_FRAMES as u64,
        });
    }
    let next_total = current_frames
        .checked_add(chunk_frames)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "chunk total frames",
        })?;
    if next_total > MAX_SOURCE_FRAMES {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            actual: next_total,
            max: MAX_SOURCE_FRAMES,
        });
    }
    Ok(FrameTotal { frames: next_total })
}

/// Pick the coarsest mipmap level `k in 0..max_levels` whose stride `2^k <= bucket_frames`.
///
/// Rejects `bucket_frames == 0` with [`PeaksError::ZeroDivision`].
pub fn select_mip_level_u64(bucket_frames: u64, max_levels: u64) -> Result<MipChoice, PeaksError> {
    if bucket_frames == 0 {
        return Err(PeaksError::ZeroDivision {
            context: "select_mip_level_u64 (bucket_frames == 0)",
        });
    }
    if max_levels == 0 {
        return Err(PeaksError::InvalidParameter {
            field: "max_levels",
            reason: "max_levels must be >= 1".to_string(),
        });
    }
    if max_levels > MAX_LEVELS as u64 {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_LEVELS",
            actual: max_levels,
            max: MAX_LEVELS as u64,
        });
    }
    let raw_level = (63 - bucket_frames.leading_zeros()) as u64;
    let level = raw_level.min(max_levels - 1);
    let stride = 1_u64 << level;
    Ok(MipChoice { level, stride })
}

/// Compute the exact half-open sample span `[b_start, b_end)` for bucket `bucket_idx`
/// when partitioning `[start_frame, end_frame)` into `num_buckets`.
///
/// Rejects `num_buckets == 0` with [`PeaksError::ZeroDivision`].
pub fn compute_bucket_span_u64(
    start_frame: u64,
    end_frame: u64,
    num_buckets: u64,
    bucket_idx: u64,
) -> Result<(u64, u64), PeaksError> {
    if num_buckets == 0 {
        return Err(PeaksError::ZeroDivision {
            context: "compute_bucket_span_u64 (num_buckets == 0)",
        });
    }
    if num_buckets > MAX_QUERY_BINS as u64 {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_QUERY_BINS",
            actual: num_buckets,
            max: MAX_QUERY_BINS as u64,
        });
    }
    if end_frame > MAX_SOURCE_FRAMES {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            actual: end_frame,
            max: MAX_SOURCE_FRAMES,
        });
    }
    if start_frame >= end_frame {
        return Err(PeaksError::InvalidParameter {
            field: "start_frame",
            reason: "start_frame must be strictly less than end_frame".to_string(),
        });
    }
    if bucket_idx >= num_buckets {
        return Err(PeaksError::OutOfBounds {
            context: "bucket_idx >= num_buckets",
        });
    }

    let span = end_frame - start_frame;
    // span <= 2^28 and bucket_idx + 1 <= 16_384, so product <= 2^42 << u64::MAX.
    let b_start = start_frame + (bucket_idx * span) / num_buckets;
    let b_end = if span < num_buckets {
        b_start + 1
    } else {
        start_frame + ((bucket_idx + 1) * span) / num_buckets
    };
    Ok((b_start, b_end))
}

/// Validate adding a `tiles_x * tiles_y` grid onto `existing_tiles` against
/// [`MAX_TILES`] (`65_536`) and checked `u64` overflow.
pub fn validate_tile_budget_u64(
    tiles_x: u64,
    tiles_y: u64,
    existing_tiles: u64,
) -> Result<TileCount, PeaksError> {
    if tiles_x == 0 || tiles_y == 0 {
        return Err(PeaksError::ZeroDivision {
            context: "validate_tile_budget_u64 (zero tile grid dimension)",
        });
    }
    let grid = tiles_x
        .checked_mul(tiles_y)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "tile grid product",
        })?;
    let total = existing_tiles
        .checked_add(grid)
        .ok_or(PeaksError::ArithmeticOverflow {
            context: "total tile count",
        })?;
    if total > MAX_TILES as u64 {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_TILES",
            actual: total,
            max: MAX_TILES as u64,
        });
    }
    Ok(TileCount { tiles: total })
}

/// Deduct `requested` work units from `remaining` (`<= MAX_WORK_BUDGET`).
pub fn validate_work_budget_u64(
    remaining: u64,
    requested: u64,
) -> Result<BudgetRemaining, PeaksError> {
    if remaining > MAX_WORK_BUDGET {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            actual: remaining,
            max: MAX_WORK_BUDGET,
        });
    }
    if requested > remaining {
        return Err(PeaksError::WorkBudgetExhausted {
            requested,
            remaining,
        });
    }
    Ok(BudgetRemaining {
        remaining: remaining - requested,
    })
}

/// Compute the half-open STFT frame range `[first_stft, last_stft)` affected by
/// dirty source sample range `[dirty_start, dirty_end)`.
///
/// Rejects `n_fft == 0` or `hop_length == 0` with [`PeaksError::ZeroDivision`].
pub fn dirty_stft_frame_bounds_u64(
    dirty_start: u64,
    dirty_end: u64,
    n_fft: u64,
    hop_length: u64,
    total_stft_frames: u64,
) -> Result<(u64, u64), PeaksError> {
    if n_fft == 0 || hop_length == 0 {
        return Err(PeaksError::ZeroDivision {
            context: "dirty_stft_frame_bounds_u64 (n_fft or hop_length == 0)",
        });
    }
    if dirty_end > MAX_SOURCE_FRAMES {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            actual: dirty_end,
            max: MAX_SOURCE_FRAMES,
        });
    }
    if total_stft_frames > MAX_SOURCE_FRAMES {
        return Err(PeaksError::LimitExceeded {
            limit: "MAX_SOURCE_FRAMES",
            actual: total_stft_frames,
            max: MAX_SOURCE_FRAMES,
        });
    }
    if dirty_start >= dirty_end {
        return Err(PeaksError::InvalidParameter {
            field: "dirty_start",
            reason: "dirty_start must be strictly less than dirty_end".to_string(),
        });
    }

    let first_raw = if dirty_start < n_fft {
        0
    } else {
        (dirty_start - n_fft) / hop_length + 1
    };
    let first = first_raw.min(total_stft_frames);
    // dirty_end <= MAX_SOURCE_FRAMES (2^28) and hop_length could be u64::MAX,
    // so compute ceil_div via (dirty_end - 1) / hop_length + 1 (overflow-free since dirty_end >= 1).
    let last_raw = (dirty_end - 1) / hop_length + 1;
    let last = last_raw.min(total_stft_frames).max(first);
    Ok((first, last))
}
