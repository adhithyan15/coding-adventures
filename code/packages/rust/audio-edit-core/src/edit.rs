//! Piece-table primitives, fade/crossfade curves, clipboard payload, and
//! non-destructive piece transformations (`slice`, `reverse`, `invert`, `coalesce`).

use crate::buffer::BufferId;
use crate::error::{EditError, MAX_PIECES, MAX_TOTAL_FRAMES, MAX_XFADE_DEPTH};
use crate::warrant_ops::validate_piece_budget_u64;
use std::f64::consts::FRAC_PI_2;

/// Interpolation curve used by [`AudioDocument::apply_fade`](crate::AudioDocument::apply_fade)
/// and [`AudioDocument::crossfade_join`](crate::AudioDocument::crossfade_join).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossfadeCurve {
    /// Linear ramp: `left = 1 - t`, `right = t`.
    Linear,
    /// Constant-power quarter-sine/cosine ramp: `left = cos(t * pi/2)`, `right = sin(t * pi/2)`.
    EqualPower,
    /// Cubic Hermite S-curve: `s = 3t^2 - 2t^3`, `left = 1 - s`, `right = s`.
    SCurve,
}

impl CrossfadeCurve {
    /// Evaluate `(left_gain, right_gain)` at sample index `pos` within a full
    /// crossfade window of length `total_frames >= 1`.
    ///
    /// For `total_frames == 1`, evaluates at `t = 0.5`.
    /// For `total_frames > 1`, `t = pos / (total_frames - 1)` in `[0.0, 1.0]`.
    #[inline]
    pub fn gains_at(self, pos: u64, total_frames: u64) -> (f64, f64) {
        let t = if total_frames <= 1 {
            0.5
        } else {
            let clamped = pos.min(total_frames - 1);
            (clamped as f64) / ((total_frames - 1) as f64)
        };
        match self {
            Self::Linear => (1.0 - t, t),
            Self::EqualPower => {
                let angle = t * FRAC_PI_2;
                (angle.cos(), angle.sin())
            }
            Self::SCurve => {
                let s = t * t * (3.0 - 2.0 * t);
                (1.0 - s, s)
            }
        }
    }
}

/// Direction of a non-destructive fade envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadeKind {
    /// Fade from silence (`0.0`) up to full level (`1.0`).
    FadeIn,
    /// Fade from full level (`1.0`) down to silence (`0.0`).
    FadeOut,
}

/// Descriptor referencing an immutable slice of a backing [`crate::AudioSource`].
#[derive(Debug, Clone, PartialEq)]
pub struct SourceSpan {
    /// Backing buffer identifier.
    pub buffer_id: BufferId,
    /// Starting frame index in the backing buffer (`[0, source.len_frames)`).
    pub start_frame: u64,
    /// Number of frames covered by this span (`>= 1`).
    pub len_frames: u64,
    /// When `true`, samples are read backwards from `start_frame + len_frames - 1` down to `start_frame`.
    pub reversed: bool,
    /// When `true`, sample polarity is negated (`-sample`).
    pub inverted: bool,
    /// Non-negative finite linear gain applied on render (`[0.0, MAX_GAIN]`).
    pub gain: f64,
}

/// Non-destructive piece-table node representing a contiguous timeline span.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioPiece {
    /// Reference to a slice of an immutable backing [`crate::AudioSource`].
    Source(SourceSpan),
    /// Pure digital silence (`+0.0` across all channels).
    Silence {
        /// Number of silent frames (`>= 1`).
        len_frames: u64,
    },
    /// Non-destructive crossfade/fade window blending `left` (outgoing) and `right` (incoming).
    Crossfade {
        /// Outgoing pieces in current playback order, totaling `len_frames`.
        left: Vec<AudioPiece>,
        /// Incoming pieces in current playback order, totaling `len_frames`.
        right: Vec<AudioPiece>,
        /// Number of frames in this piece (`>= 1`).
        len_frames: u64,
        /// Crossfade interpolation curve.
        curve: CrossfadeCurve,
        /// Window offset within the original `[0, total_xfade_frames)` curve.
        window_start: u64,
        /// Full length of the original crossfade/fade curve (`>= window_start + len_frames`).
        total_xfade_frames: u64,
        /// When `true`, this piece's playback direction is reversed relative to the curve.
        reversed: bool,
    },
}

impl AudioPiece {
    /// Return the number of timeline frames covered by this piece.
    #[inline]
    pub fn len_frames(&self) -> u64 {
        match self {
            Self::Source(span) => span.len_frames,
            Self::Silence { len_frames } => *len_frames,
            Self::Crossfade { len_frames, .. } => *len_frames,
        }
    }

    /// Count total piece nodes in this subtree (bounded by `MAX_XFADE_DEPTH`).
    pub fn node_count(&self) -> Result<usize, EditError> {
        self.node_count_bounded(0)
    }

    fn node_count_bounded(&self, depth: usize) -> Result<usize, EditError> {
        if depth > MAX_XFADE_DEPTH {
            return Err(EditError::LimitExceeded {
                limit: "MAX_XFADE_DEPTH",
                actual: depth as u64,
                max: MAX_XFADE_DEPTH as u64,
            });
        }
        match self {
            Self::Source(_) | Self::Silence { .. } => Ok(1),
            Self::Crossfade { left, right, .. } => {
                let mut total = 1usize;
                for p in left {
                    total = total
                        .checked_add(p.node_count_bounded(depth + 1)?)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "piece node count",
                        })?;
                }
                for p in right {
                    total = total
                        .checked_add(p.node_count_bounded(depth + 1)?)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "piece node count",
                        })?;
                }
                Ok(total)
            }
        }
    }

    /// Return the maximum crossfade nesting depth under this piece (`0` for leaves).
    pub fn xfade_depth(&self) -> Result<usize, EditError> {
        self.xfade_depth_bounded(0)
    }

    fn xfade_depth_bounded(&self, depth: usize) -> Result<usize, EditError> {
        if depth > MAX_XFADE_DEPTH {
            return Err(EditError::LimitExceeded {
                limit: "MAX_XFADE_DEPTH",
                actual: depth as u64,
                max: MAX_XFADE_DEPTH as u64,
            });
        }
        match self {
            Self::Source(_) | Self::Silence { .. } => Ok(0),
            Self::Crossfade { left, right, .. } => {
                let mut max_child = 0usize;
                for p in left.iter().chain(right.iter()) {
                    max_child = max_child.max(p.xfade_depth_bounded(depth + 1)?);
                }
                let next = max_child + 1;
                if next > MAX_XFADE_DEPTH {
                    return Err(EditError::LimitExceeded {
                        limit: "MAX_XFADE_DEPTH",
                        actual: next as u64,
                        max: MAX_XFADE_DEPTH as u64,
                    });
                }
                Ok(next)
            }
        }
    }

    /// Slice `[sub_start, sub_start + sub_len)` out of this single piece.
    ///
    /// Crossfade nesting deeper than [`MAX_XFADE_DEPTH`] is rejected with
    /// [`EditError::LimitExceeded`] (**CWE-674**) before any copy is made.
    pub fn slice(&self, sub_start: u64, sub_len: u64) -> Result<Self, EditError> {
        self.slice_at_depth(sub_start, sub_len, 0)
    }

    pub(crate) fn slice_at_depth(
        &self,
        sub_start: u64,
        sub_len: u64,
        depth: usize,
    ) -> Result<Self, EditError> {
        check_xfade_depth(depth)?;
        if sub_len == 0 {
            return Err(EditError::InvalidParameter {
                field: "sub_len",
                reason: "slice length must be >= 1".to_string(),
            });
        }
        let sub_end = sub_start
            .checked_add(sub_len)
            .ok_or(EditError::ArithmeticOverflow {
                context: "piece slice end",
            })?;
        let total = self.len_frames();
        if sub_end > total {
            return Err(EditError::OutOfBounds {
                context: "piece slice exceeds piece length",
            });
        }
        if sub_start == 0 && sub_len == total {
            // A full-range slice clones the whole subtree: prove it is no deeper than
            // `MAX_XFADE_DEPTH` first so a hostile heap-built tree cannot overflow the
            // stack inside the derived `Clone` (**CWE-674**).
            if matches!(self, Self::Crossfade { .. }) {
                check_xfade_depth(depth.saturating_add(self.xfade_depth()?))?;
            }
            return Ok(self.clone());
        }

        match self {
            Self::Source(span) => {
                let new_start = if span.reversed {
                    // Forward-order buffer slice covers [start_frame, start_frame + len_frames).
                    // Reversed playback reads from the end backward: dropping `sub_start` from the
                    // playback front removes `sub_start` frames from the high end of the buffer span.
                    let remaining_high = span
                        .len_frames
                        .checked_sub(sub_end)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "reversed span offset",
                        })?;
                    span.start_frame
                        .checked_add(remaining_high)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "reversed span start",
                        })?
                } else {
                    span.start_frame
                        .checked_add(sub_start)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "span start",
                        })?
                };
                Ok(Self::Source(SourceSpan {
                    buffer_id: span.buffer_id,
                    start_frame: new_start,
                    len_frames: sub_len,
                    reversed: span.reversed,
                    inverted: span.inverted,
                    gain: span.gain,
                }))
            }
            Self::Silence { .. } => Ok(Self::Silence {
                len_frames: sub_len,
            }),
            Self::Crossfade {
                left,
                right,
                len_frames,
                curve,
                window_start,
                total_xfade_frames,
                reversed,
            } => {
                let new_left = slice_piece_list_at(left, sub_start, sub_len, depth + 1)?;
                let new_right = slice_piece_list_at(right, sub_start, sub_len, depth + 1)?;
                let new_window_start = if *reversed {
                    let tail = len_frames
                        .checked_sub(sub_end)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "reversed crossfade window",
                        })?;
                    window_start
                        .checked_add(tail)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "reversed crossfade start",
                        })?
                } else {
                    window_start
                        .checked_add(sub_start)
                        .ok_or(EditError::ArithmeticOverflow {
                            context: "crossfade window start",
                        })?
                };
                Ok(Self::Crossfade {
                    left: new_left,
                    right: new_right,
                    len_frames: sub_len,
                    curve: *curve,
                    window_start: new_window_start,
                    total_xfade_frames: *total_xfade_frames,
                    reversed: *reversed,
                })
            }
        }
    }

    /// Return a reversed copy of this piece (crossfade nesting is bounded by
    /// [`MAX_XFADE_DEPTH`], **CWE-674**).
    pub fn reversed(&self) -> Result<Self, EditError> {
        self.reversed_at_depth(0)
    }

    pub(crate) fn reversed_at_depth(&self, depth: usize) -> Result<Self, EditError> {
        check_xfade_depth(depth)?;
        Ok(match self {
            Self::Source(span) => {
                let mut next = span.clone();
                next.reversed = !next.reversed;
                Self::Source(next)
            }
            Self::Silence { len_frames } => Self::Silence {
                len_frames: *len_frames,
            },
            Self::Crossfade {
                left,
                right,
                len_frames,
                curve,
                window_start,
                total_xfade_frames,
                reversed,
            } => Self::Crossfade {
                left: reverse_piece_list_at(left, depth + 1)?,
                right: reverse_piece_list_at(right, depth + 1)?,
                len_frames: *len_frames,
                curve: *curve,
                window_start: *window_start,
                total_xfade_frames: *total_xfade_frames,
                reversed: !*reversed,
            },
        })
    }

    /// Return a phase-inverted copy of this piece (crossfade nesting is bounded
    /// by [`MAX_XFADE_DEPTH`], **CWE-674**).
    pub fn inverted(&self) -> Result<Self, EditError> {
        self.inverted_at_depth(0)
    }

    pub(crate) fn inverted_at_depth(&self, depth: usize) -> Result<Self, EditError> {
        check_xfade_depth(depth)?;
        Ok(match self {
            Self::Source(span) => {
                let mut next = span.clone();
                next.inverted = !next.inverted;
                Self::Source(next)
            }
            Self::Silence { len_frames } => Self::Silence {
                len_frames: *len_frames,
            },
            Self::Crossfade {
                left,
                right,
                len_frames,
                curve,
                window_start,
                total_xfade_frames,
                reversed,
            } => Self::Crossfade {
                left: invert_piece_list_at(left, depth + 1)?,
                right: invert_piece_list_at(right, depth + 1)?,
                len_frames: *len_frames,
                curve: *curve,
                window_start: *window_start,
                total_xfade_frames: *total_xfade_frames,
                reversed: *reversed,
            },
        })
    }
}

/// Reject crossfade nesting deeper than [`MAX_XFADE_DEPTH`] (**CWE-674**).
#[inline]
fn check_xfade_depth(depth: usize) -> Result<(), EditError> {
    if depth > MAX_XFADE_DEPTH {
        return Err(EditError::LimitExceeded {
            limit: "MAX_XFADE_DEPTH",
            actual: depth as u64,
            max: MAX_XFADE_DEPTH as u64,
        });
    }
    Ok(())
}

/// Non-destructive clipboard payload produced by `copy` or `cut`.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioClipboard {
    pub(crate) sample_rate_hz: u32,
    pub(crate) channel_count: usize,
    pub(crate) len_frames: u64,
    pub(crate) pieces: Vec<AudioPiece>,
}

impl AudioClipboard {
    /// Return the clipboard sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Return the clipboard channel count.
    #[inline]
    pub fn channel_count(&self) -> usize {
        self.channel_count
    }

    /// Return the total frame count in this clipboard payload.
    #[inline]
    pub fn len_frames(&self) -> u64 {
        self.len_frames
    }

    /// Borrow the piece list inside the clipboard.
    #[inline]
    pub fn pieces(&self) -> &[AudioPiece] {
        &self.pieces
    }
}

/// Count total frames across a slice of pieces with overflow and cap checking.
pub(crate) fn sum_piece_frames(pieces: &[AudioPiece]) -> Result<u64, EditError> {
    let mut total = 0u64;
    for p in pieces {
        total = total
            .checked_add(p.len_frames())
            .ok_or(EditError::ArithmeticOverflow {
                context: "total timeline frames",
            })?;
        if total > MAX_TOTAL_FRAMES {
            return Err(EditError::LimitExceeded {
                limit: "MAX_TOTAL_FRAMES",
                actual: total,
                max: MAX_TOTAL_FRAMES,
            });
        }
    }
    Ok(total)
}

/// Count all piece nodes (including nested crossfade children) and check `<= MAX_PIECES`.
pub(crate) fn validate_piece_list_budget(pieces: &[AudioPiece]) -> Result<usize, EditError> {
    let mut total = 0usize;
    for p in pieces {
        let sub = p.node_count()?;
        let _ = validate_piece_budget_u64(total as u64, sub as u64)?;
        total += sub;
    }
    if total > MAX_PIECES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_PIECES",
            actual: total as u64,
            max: MAX_PIECES as u64,
        });
    }
    Ok(total)
}

/// Extract `[start, start + len)` from `pieces`.
pub(crate) fn slice_piece_list(
    pieces: &[AudioPiece],
    start: u64,
    len: u64,
) -> Result<Vec<AudioPiece>, EditError> {
    slice_piece_list_at(pieces, start, len, 0)
}

/// Depth-bounded variant of [`slice_piece_list`] (**CWE-674**).
pub(crate) fn slice_piece_list_at(
    pieces: &[AudioPiece],
    start: u64,
    len: u64,
    depth: usize,
) -> Result<Vec<AudioPiece>, EditError> {
    check_xfade_depth(depth)?;
    if len == 0 {
        return Ok(Vec::new());
    }
    let end = start
        .checked_add(len)
        .ok_or(EditError::ArithmeticOverflow {
            context: "slice range end",
        })?;
    let mut out = Vec::new();
    let mut cursor = 0u64;

    for p in pieces {
        let p_len = p.len_frames();
        let p_end = cursor
            .checked_add(p_len)
            .ok_or(EditError::ArithmeticOverflow {
                context: "piece cursor advance",
            })?;
        if p_end > start && cursor < end {
            let local_start = start.saturating_sub(cursor);
            let local_end = end.min(p_end) - cursor;
            let local_len = local_end - local_start;
            out.push(p.slice_at_depth(local_start, local_len, depth)?);
        }
        cursor = p_end;
        if cursor >= end {
            break;
        }
    }

    if cursor < end {
        return Err(EditError::OutOfBounds {
            context: "slice_piece_list range exceeds timeline",
        });
    }
    Ok(out)
}

/// Reverse the playback order of a piece list.
pub(crate) fn reverse_piece_list(pieces: &[AudioPiece]) -> Result<Vec<AudioPiece>, EditError> {
    reverse_piece_list_at(pieces, 0)
}

fn reverse_piece_list_at(pieces: &[AudioPiece], depth: usize) -> Result<Vec<AudioPiece>, EditError> {
    pieces
        .iter()
        .rev()
        .map(|p| p.reversed_at_depth(depth))
        .collect()
}

/// Phase-invert every piece in a piece list.
pub(crate) fn invert_piece_list(pieces: &[AudioPiece]) -> Result<Vec<AudioPiece>, EditError> {
    invert_piece_list_at(pieces, 0)
}

fn invert_piece_list_at(pieces: &[AudioPiece], depth: usize) -> Result<Vec<AudioPiece>, EditError> {
    pieces.iter().map(|p| p.inverted_at_depth(depth)).collect()
}

/// Coalesce adjacent compatible `Source` spans and adjacent `Silence` spans.
pub(crate) fn coalesce_pieces(pieces: Vec<AudioPiece>) -> Vec<AudioPiece> {
    let mut out: Vec<AudioPiece> = Vec::with_capacity(pieces.len());
    for piece in pieces {
        if piece.len_frames() == 0 {
            continue;
        }
        let coalesced = match (out.last_mut(), &piece) {
            (
                Some(AudioPiece::Silence { len_frames: prev }),
                AudioPiece::Silence { len_frames: next },
            ) => {
                if let Some(sum) = prev.checked_add(*next) {
                    *prev = sum;
                    true
                } else {
                    false
                }
            }
            (Some(AudioPiece::Source(prev)), AudioPiece::Source(next)) => {
                try_merge_source_spans(prev, next)
            }
            _ => false,
        };
        if !coalesced {
            out.push(piece);
        }
    }
    out
}

fn try_merge_source_spans(prev: &mut SourceSpan, next: &SourceSpan) -> bool {
    if prev.buffer_id != next.buffer_id
        || prev.reversed != next.reversed
        || prev.inverted != next.inverted
        || prev.gain.to_bits() != next.gain.to_bits()
    {
        return false;
    }
    let Some(combined_len) = prev.len_frames.checked_add(next.len_frames) else {
        return false;
    };
    if !prev.reversed {
        // Forward: `prev` ends right where `next` starts.
        if prev.start_frame.checked_add(prev.len_frames) == Some(next.start_frame) {
            prev.len_frames = combined_len;
            return true;
        }
    } else {
        // Reversed: `prev` reads down to `prev.start_frame`, and `next` continues down
        // from `next.start_frame + next.len_frames == prev.start_frame`.
        if next.start_frame.checked_add(next.len_frames) == Some(prev.start_frame) {
            prev.start_frame = next.start_frame;
            prev.len_frames = combined_len;
            return true;
        }
    }
    false
}
