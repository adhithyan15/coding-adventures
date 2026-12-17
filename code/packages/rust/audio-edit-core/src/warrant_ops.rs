//! Exact-domain integer validation and boundary operations matching
//! `code/specs/audio-edit-core.warrant` (`AUD01` / `VER04h`).
//!
//! All 8 functions operate purely in checked `u64` arithmetic with zero
//! allocation, zero floating-point math, and zero panics.

use crate::error::{
    EditError, MAX_PIECES, MAX_SNAP_WINDOW, MAX_TOTAL_FRAMES, MAX_UNDO_DEPTH, MAX_XFADE_FRAMES,
};

/// Validated frame count returned by [`validate_xfade_u64`],
/// [`cut_length_after`], and [`paste_length_after`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameCount {
    /// Total frame count.
    pub frames: u64,
}

/// Validated piece count returned by [`validate_piece_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceCount {
    /// Total piece node count.
    pub pieces: u64,
}

/// Result of pushing one snapshot onto a bounded undo stack (`<= MAX_UNDO_DEPTH`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoStep {
    /// Undo stack depth after pushing the new snapshot (`1..=MAX_UNDO_DEPTH`).
    pub depth_after: u64,
    /// Number of oldest snapshots evicted (`0` or `1`).
    pub evicted: u64,
}

/// Validate a half-open frame range `[start, start + len)` against `total_frames`
/// and `MAX_TOTAL_FRAMES`, returning `Ok((start, start + len))`.
pub fn validate_range_u64(
    start: u64,
    len: u64,
    total_frames: u64,
) -> Result<(u64, u64), EditError> {
    if len == 0 {
        return Err(EditError::InvalidParameter {
            field: "len",
            reason: "frame range length must be >= 1".to_string(),
        });
    }
    if total_frames > MAX_TOTAL_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            actual: total_frames,
            max: MAX_TOTAL_FRAMES,
        });
    }
    let end = start
        .checked_add(len)
        .ok_or(EditError::ArithmeticOverflow {
            context: "range end",
        })?;
    if end > total_frames {
        return Err(EditError::OutOfBounds {
            context: "frame range exceeds total_frames",
        });
    }
    Ok((start, end))
}

/// Validate a crossfade or fade window length (`1..=MAX_XFADE_FRAMES`).
pub fn validate_xfade_u64(len_frames: u64) -> Result<FrameCount, EditError> {
    if len_frames == 0 {
        return Err(EditError::InvalidParameter {
            field: "len_frames",
            reason: "crossfade length must be >= 1".to_string(),
        });
    }
    if len_frames > MAX_XFADE_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_XFADE_FRAMES",
            actual: len_frames,
            max: MAX_XFADE_FRAMES,
        });
    }
    Ok(FrameCount { frames: len_frames })
}

/// Validate that adding `delta_pieces` to `current_pieces` does not overflow
/// `u64` or exceed `MAX_PIECES` (`65536`).
pub fn validate_piece_budget_u64(
    current_pieces: u64,
    delta_pieces: u64,
) -> Result<PieceCount, EditError> {
    let total = current_pieces
        .checked_add(delta_pieces)
        .ok_or(EditError::ArithmeticOverflow {
            context: "piece budget",
        })?;
    if total > MAX_PIECES as u64 {
        return Err(EditError::LimitExceeded {
            limit: "MAX_PIECES",
            actual: total,
            max: MAX_PIECES as u64,
        });
    }
    Ok(PieceCount { pieces: total })
}

/// Compute the next undo stack depth and eviction count when pushing an entry
/// onto an undo stack currently at `current_depth` (`<= MAX_UNDO_DEPTH`).
pub fn validate_undo_depth_u64(current_depth: u64) -> Result<UndoStep, EditError> {
    let cap = MAX_UNDO_DEPTH as u64;
    if current_depth > cap {
        return Err(EditError::LimitExceeded {
            limit: "MAX_UNDO_DEPTH",
            actual: current_depth,
            max: cap,
        });
    }
    if current_depth == cap {
        Ok(UndoStep {
            depth_after: cap,
            evicted: 1,
        })
    } else {
        Ok(UndoStep {
            depth_after: current_depth + 1,
            evicted: 0,
        })
    }
}

/// Compute `(left_len, right_len)` when splitting a piece covering
/// `[piece_start, piece_start + piece_len)` at interior frame `split_at`.
pub fn split_piece_bounds(
    piece_start: u64,
    piece_len: u64,
    split_at: u64,
) -> Result<(u64, u64), EditError> {
    if piece_len == 0 {
        return Err(EditError::InvalidParameter {
            field: "piece_len",
            reason: "piece length must be >= 1".to_string(),
        });
    }
    let piece_end = piece_start
        .checked_add(piece_len)
        .ok_or(EditError::ArithmeticOverflow {
            context: "piece end",
        })?;
    if split_at <= piece_start || split_at >= piece_end {
        return Err(EditError::InvalidParameter {
            field: "split_at",
            reason: "split_at must lie strictly inside (piece_start, piece_end)".to_string(),
        });
    }
    let left_len = split_at - piece_start;
    let right_len = piece_end - split_at;
    Ok((left_len, right_len))
}

/// Compute the resulting total frame count after cutting `[start, start + len)`
/// from a timeline of `total_frames`.
pub fn cut_length_after(
    total_frames: u64,
    start: u64,
    len: u64,
) -> Result<FrameCount, EditError> {
    let _ = validate_range_u64(start, len, total_frames)?;
    Ok(FrameCount {
        frames: total_frames - len,
    })
}

/// Compute the resulting total frame count after pasting `clip_len` frames at
/// `at` into a timeline of `total_frames`.
pub fn paste_length_after(
    total_frames: u64,
    at: u64,
    clip_len: u64,
) -> Result<FrameCount, EditError> {
    if clip_len == 0 {
        return Err(EditError::InvalidParameter {
            field: "clip_len",
            reason: "pasted clip length must be >= 1".to_string(),
        });
    }
    if total_frames > MAX_TOTAL_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            actual: total_frames,
            max: MAX_TOTAL_FRAMES,
        });
    }
    if at > total_frames {
        return Err(EditError::OutOfBounds {
            context: "paste position exceeds total_frames",
        });
    }
    let next = total_frames
        .checked_add(clip_len)
        .ok_or(EditError::ArithmeticOverflow {
            context: "paste total frames",
        })?;
    if next > MAX_TOTAL_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            actual: next,
            max: MAX_TOTAL_FRAMES,
        });
    }
    Ok(FrameCount { frames: next })
}

/// Compute the inclusive `[lo, hi]` search window around `frame` within
/// `[0, total_frames)` with half-width `max_search_frames <= MAX_SNAP_WINDOW`.
pub fn snap_window_bounds(
    frame: u64,
    max_search_frames: u64,
    total_frames: u64,
) -> Result<(u64, u64), EditError> {
    if total_frames > MAX_TOTAL_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            actual: total_frames,
            max: MAX_TOTAL_FRAMES,
        });
    }
    if max_search_frames > MAX_SNAP_WINDOW {
        return Err(EditError::LimitExceeded {
            limit: "MAX_SNAP_WINDOW",
            actual: max_search_frames,
            max: MAX_SNAP_WINDOW,
        });
    }
    if total_frames == 0 || frame >= total_frames {
        return Err(EditError::OutOfBounds {
            context: "snap frame out of bounds",
        });
    }
    let lo = frame.saturating_sub(max_search_frames);
    let hi = frame.saturating_add(max_search_frames).min(total_frames - 1);
    Ok((lo, hi))
}
