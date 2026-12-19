//! Transactional non-destructive piece-table audio editor (`AudioDocument`).
//!
//! `AudioDocument` stores write-once immutable [`AudioSource`] buffers and
//! maintains a piece-table timeline (`Vec<AudioPiece>`) plus bounded undo/redo
//! snapshot stacks (`<= MAX_UNDO_DEPTH`).
//!
//! Every mutating operation validates all preconditions and constructs the new
//! piece table in local variables before committing, ensuring strict
//! **transactional fail-closed atomicity** on error.

use crate::buffer::{AudioSource, BufferId};
use crate::edit::{
    coalesce_pieces, invert_piece_list, reverse_piece_list, slice_piece_list, sum_piece_frames,
    validate_piece_list_budget, AudioClipboard, AudioPiece, CrossfadeCurve, FadeKind, SourceSpan,
};
use crate::error::{
    validate_channel_count, validate_gain, validate_sample_rate, EditError, MAX_BUFFERS,
    MAX_TOTAL_FRAMES, MAX_UNDO_DEPTH, MAX_XFADE_DEPTH,
};
use crate::render::{
    encode_wav_via_pcm_audio, render_range_from_pieces, validate_wav_export_limits,
};
use crate::warrant_ops::{
    cut_length_after, paste_length_after, snap_window_bounds, split_piece_bounds,
    validate_range_u64, validate_xfade_u64,
};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
struct TimelineSnapshot {
    pieces: Vec<AudioPiece>,
    total_frames: u64,
}

/// Non-destructive Audacity/Audition-style multi-channel audio clip editor.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioDocument {
    sample_rate_hz: u32,
    channel_count: usize,
    sources: Vec<AudioSource>,
    pieces: Vec<AudioPiece>,
    total_frames: u64,
    undo_stack: VecDeque<TimelineSnapshot>,
    redo_stack: Vec<TimelineSnapshot>,
}

impl AudioDocument {
    /// Construct an empty `AudioDocument` with validated `sample_rate_hz` and `channel_count`.
    pub fn new(sample_rate_hz: u32, channel_count: usize) -> Result<Self, EditError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channel_count(channel_count)?;
        Ok(Self {
            sample_rate_hz: sr,
            channel_count: ch,
            sources: Vec::new(),
            pieces: Vec::new(),
            total_frames: 0,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
        })
    }

    /// Construct an `AudioDocument` initialized with one backing `AudioSource` on the timeline.
    pub fn from_source(source: AudioSource) -> Result<Self, EditError> {
        let mut doc = Self::new(source.sample_rate_hz(), source.channel_count())?;
        let len = source.len_frames();
        let id = doc.add_source(source)?;
        doc.pieces.push(AudioPiece::Source(SourceSpan {
            buffer_id: id,
            start_frame: 0,
            len_frames: len,
            reversed: false,
            inverted: false,
            gain: 1.0,
        }));
        doc.total_frames = len;
        Ok(doc)
    }

    /// Return the document sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Return the document channel count (`1..=MAX_CHANNELS`).
    #[inline]
    pub fn channel_count(&self) -> usize {
        self.channel_count
    }

    /// Return the total timeline duration in frames.
    #[inline]
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Return the number of top-level pieces in the timeline.
    #[inline]
    pub fn piece_count(&self) -> usize {
        self.pieces.len()
    }

    /// Return the total number of piece nodes (including nested crossfade children).
    pub fn node_count(&self) -> Result<usize, EditError> {
        validate_piece_list_budget(&self.pieces)
    }

    /// Return the number of registered backing buffers.
    #[inline]
    pub fn buffer_count(&self) -> usize {
        self.sources.len()
    }

    /// Return the current number of entries on the undo stack.
    #[inline]
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Return the current number of entries on the redo stack.
    #[inline]
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Borrow the top-level piece table slice.
    #[inline]
    pub fn pieces(&self) -> &[AudioPiece] {
        &self.pieces
    }

    /// Borrow a registered backing [`AudioSource`] by [`BufferId`].
    #[inline]
    pub fn get_source(&self, id: BufferId) -> Option<&AudioSource> {
        self.sources.get(id.0 as usize)
    }

    /// Register an immutable [`AudioSource`] in the backing buffer pool without
    /// inserting it onto the timeline.
    pub fn add_source(&mut self, source: AudioSource) -> Result<BufferId, EditError> {
        self.check_source_compat(&source)?;
        if self.sources.len() >= MAX_BUFFERS {
            return Err(EditError::LimitExceeded {
                limit: "MAX_BUFFERS",
                actual: (self.sources.len() as u64) + 1,
                max: MAX_BUFFERS as u64,
            });
        }
        let id = BufferId(self.sources.len() as u32);
        self.sources.push(source);
        Ok(id)
    }

    /// Atomically register an [`AudioSource`] and append its full span to the end of the timeline.
    pub fn append_source(&mut self, source: AudioSource) -> Result<BufferId, EditError> {
        self.check_source_compat(&source)?;
        if self.sources.len() >= MAX_BUFFERS {
            return Err(EditError::LimitExceeded {
                limit: "MAX_BUFFERS",
                actual: (self.sources.len() as u64) + 1,
                max: MAX_BUFFERS as u64,
            });
        }
        let add_len = source.len_frames();
        let next_total = paste_length_after(self.total_frames, self.total_frames, add_len)?.frames;
        let next_id = BufferId(self.sources.len() as u32);

        let mut next_pieces = self.pieces.clone();
        next_pieces.push(AudioPiece::Source(SourceSpan {
            buffer_id: next_id,
            start_frame: 0,
            len_frames: add_len,
            reversed: false,
            inverted: false,
            gain: 1.0,
        }));
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;

        self.sources.push(source);
        self.commit_edit(next_pieces, next_total);
        Ok(next_id)
    }

    /// Insert a slice `[start_frame, start_frame + len_frames)` of an existing
    /// registered buffer at timeline frame `at` with linear `gain`.
    pub fn insert_buffer_span(
        &mut self,
        at: u64,
        buffer_id: BufferId,
        start_frame: u64,
        len_frames: u64,
        gain: f64,
    ) -> Result<(), EditError> {
        let clean_gain = validate_gain(gain)?;
        let src = self
            .sources
            .get(buffer_id.0 as usize)
            .ok_or(EditError::NotFound {
                entity: "AudioSource",
                id: buffer_id.0,
            })?;
        let _ = validate_range_u64(start_frame, len_frames, src.len_frames())?;
        let next_total = paste_length_after(self.total_frames, at, len_frames)?.frames;

        let span = AudioPiece::Source(SourceSpan {
            buffer_id,
            start_frame,
            len_frames,
            reversed: false,
            inverted: false,
            gain: clean_gain,
        });
        let next_pieces = self.build_insert_pieces(at, &[span])?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;

        self.commit_edit(next_pieces, next_total);
        Ok(())
    }

    /// Copy `[start, start + len)` non-destructively into an [`AudioClipboard`].
    pub fn copy(&self, start: u64, len: u64) -> Result<AudioClipboard, EditError> {
        let _ = validate_range_u64(start, len, self.total_frames)?;
        let pieces = slice_piece_list(&self.pieces, start, len)?;
        Ok(AudioClipboard {
            sample_rate_hz: self.sample_rate_hz,
            channel_count: self.channel_count,
            len_frames: len,
            pieces,
        })
    }

    /// Cut `[start, start + len)` from the timeline, returning the removed audio
    /// as an [`AudioClipboard`].
    pub fn cut(&mut self, start: u64, len: u64) -> Result<AudioClipboard, EditError> {
        let next_total = cut_length_after(self.total_frames, start, len)?.frames;
        let cut_pieces = slice_piece_list(&self.pieces, start, len)?;
        let end = start + len;

        let mut next_pieces = Vec::new();
        if start > 0 {
            next_pieces.extend(slice_piece_list(&self.pieces, 0, start)?);
        }
        if end < self.total_frames {
            next_pieces.extend(slice_piece_list(
                &self.pieces,
                end,
                self.total_frames - end,
            )?);
        }
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;

        self.commit_edit(next_pieces, next_total);
        Ok(AudioClipboard {
            sample_rate_hz: self.sample_rate_hz,
            channel_count: self.channel_count,
            len_frames: len,
            pieces: cut_pieces,
        })
    }

    /// Paste `clipboard` at timeline frame `at` (`0 <= at <= total_frames`).
    pub fn paste(&mut self, at: u64, clipboard: &AudioClipboard) -> Result<(), EditError> {
        if clipboard.sample_rate_hz != self.sample_rate_hz {
            return Err(EditError::InvalidParameter {
                field: "sample_rate_hz",
                reason: format!(
                    "clipboard sample rate {} Hz does not match document {} Hz",
                    clipboard.sample_rate_hz, self.sample_rate_hz
                ),
            });
        }
        if clipboard.channel_count != self.channel_count {
            return Err(EditError::InvalidParameter {
                field: "channel_count",
                reason: format!(
                    "clipboard channels {} does not match document {}",
                    clipboard.channel_count, self.channel_count
                ),
            });
        }
        let actual_len = sum_piece_frames(&clipboard.pieces)?;
        if actual_len != clipboard.len_frames {
            return Err(EditError::InvalidParameter {
                field: "clipboard",
                reason: "clipboard piece lengths do not sum to len_frames".to_string(),
            });
        }
        let next_total = paste_length_after(self.total_frames, at, clipboard.len_frames)?.frames;
        self.validate_piece_tree(&clipboard.pieces, 0)?;

        let next_pieces = self.build_insert_pieces(at, &clipboard.pieces)?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;

        self.commit_edit(next_pieces, next_total);
        Ok(())
    }

    /// Split the piece containing `at` into two adjacent pieces (`0 < at < total_frames`).
    ///
    /// Preserves the explicit split boundary (does not coalesce across `at`).
    pub fn split(&mut self, at: u64) -> Result<(), EditError> {
        if self.total_frames < 2 || at == 0 || at >= self.total_frames {
            return Err(EditError::InvalidParameter {
                field: "at",
                reason: "split point must lie strictly inside (0, total_frames)".to_string(),
            });
        }

        let mut next_pieces = Vec::with_capacity(self.pieces.len() + 1);
        let mut cursor = 0u64;
        for piece in &self.pieces {
            let p_len = piece.len_frames();
            let p_end = cursor + p_len;
            if at > cursor && at < p_end {
                let (left_len, right_len) = split_piece_bounds(cursor, p_len, at)?;
                next_pieces.push(piece.slice(0, left_len)?);
                next_pieces.push(piece.slice(left_len, right_len)?);
            } else {
                next_pieces.push(piece.clone());
            }
            cursor = p_end;
        }
        let _ = validate_piece_list_budget(&next_pieces)?;
        self.commit_edit(next_pieces, self.total_frames);
        Ok(())
    }

    /// Trim the timeline to keep only `[start, start + len)`.
    pub fn trim(&mut self, start: u64, len: u64) -> Result<(), EditError> {
        let _ = validate_range_u64(start, len, self.total_frames)?;
        let next_pieces = coalesce_pieces(slice_piece_list(&self.pieces, start, len)?);
        let _ = validate_piece_list_budget(&next_pieces)?;
        self.commit_edit(next_pieces, len);
        Ok(())
    }

    /// Replace `[start, start + len)` with pure digital silence.
    pub fn silence(&mut self, start: u64, len: u64) -> Result<(), EditError> {
        let _ = validate_range_u64(start, len, self.total_frames)?;
        let replacement = [AudioPiece::Silence { len_frames: len }];
        let next_pieces = self.build_replace_pieces(start, len, &replacement)?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;
        self.commit_edit(next_pieces, self.total_frames);
        Ok(())
    }

    /// Non-destructively reverse `[start, start + len)`.
    pub fn reverse(&mut self, start: u64, len: u64) -> Result<(), EditError> {
        let _ = validate_range_u64(start, len, self.total_frames)?;
        let target = slice_piece_list(&self.pieces, start, len)?;
        let reversed = reverse_piece_list(&target)?;
        let next_pieces = self.build_replace_pieces(start, len, &reversed)?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;
        self.commit_edit(next_pieces, self.total_frames);
        Ok(())
    }

    /// Non-destructively phase-invert `[start, start + len)` (`sample -> -sample`).
    pub fn invert(&mut self, start: u64, len: u64) -> Result<(), EditError> {
        let _ = validate_range_u64(start, len, self.total_frames)?;
        let target = slice_piece_list(&self.pieces, start, len)?;
        let inverted = invert_piece_list(&target)?;
        let next_pieces = self.build_replace_pieces(start, len, &inverted)?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;
        self.commit_edit(next_pieces, self.total_frames);
        Ok(())
    }

    /// Non-destructively apply a fade-in or fade-out envelope over `[start, start + len)`.
    pub fn apply_fade(
        &mut self,
        start: u64,
        len: u64,
        kind: FadeKind,
        curve: CrossfadeCurve,
    ) -> Result<(), EditError> {
        let _ = validate_xfade_u64(len)?;
        let _ = validate_range_u64(start, len, self.total_frames)?;
        let target = slice_piece_list(&self.pieces, start, len)?;

        let (left, right) = match kind {
            FadeKind::FadeIn => (vec![AudioPiece::Silence { len_frames: len }], target),
            FadeKind::FadeOut => (target, vec![AudioPiece::Silence { len_frames: len }]),
        };
        let faded = AudioPiece::Crossfade {
            left,
            right,
            len_frames: len,
            curve,
            window_start: 0,
            total_xfade_frames: len,
            reversed: false,
        };
        let _ = faded.xfade_depth()?;

        let next_pieces = self.build_replace_pieces(start, len, &[faded])?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;
        self.commit_edit(next_pieces, self.total_frames);
        Ok(())
    }

    /// Overlap and crossfade `[at - len, at)` (outgoing) with `[at, at + len)` (incoming)
    /// into a `len`-frame crossfade join, shortening the timeline by `len` frames.
    pub fn crossfade_join(
        &mut self,
        at: u64,
        len: u64,
        curve: CrossfadeCurve,
    ) -> Result<(), EditError> {
        let _ = validate_xfade_u64(len)?;
        if at < len {
            return Err(EditError::OutOfBounds {
                context: "crossfade_join left window precedes frame 0",
            });
        }
        let right_end = at.checked_add(len).ok_or(EditError::ArithmeticOverflow {
            context: "crossfade_join right window end",
        })?;
        if right_end > self.total_frames {
            return Err(EditError::OutOfBounds {
                context: "crossfade_join right window exceeds total_frames",
            });
        }

        let left_start = at - len;
        let window_total = len.checked_mul(2).ok_or(EditError::ArithmeticOverflow {
            context: "crossfade_join total span",
        })?;

        let left = slice_piece_list(&self.pieces, left_start, len)?;
        let right = slice_piece_list(&self.pieces, at, len)?;
        let xfade = AudioPiece::Crossfade {
            left,
            right,
            len_frames: len,
            curve,
            window_start: 0,
            total_xfade_frames: len,
            reversed: false,
        };
        let _ = xfade.xfade_depth()?;

        let next_pieces = self.build_replace_pieces(left_start, window_total, &[xfade])?;
        let next_pieces = coalesce_pieces(next_pieces);
        let _ = validate_piece_list_budget(&next_pieces)?;
        let next_total = self.total_frames - len;
        self.commit_edit(next_pieces, next_total);
        Ok(())
    }

    /// Find the nearest zero crossing to `frame` within `±max_search_frames`
    /// (`max_search_frames <= MAX_SNAP_WINDOW`).
    ///
    /// Searches channel 0 over `[lo, hi]` (with one lookbehind frame when `lo > 0`) for exact zeros (`sample == 0.0`) or
    /// sign-change crossings (`sample[f-1] * sample[f] < 0.0`), preferring the
    /// smallest distance `|f - frame|` and breaking ties toward smaller frame index.
    /// If no zero crossing exists in `[lo, hi]`, returns the frame minimizing
    /// `(|sample[f]|, |f - frame|, f)`.
    pub fn snap_to_zero_crossing(
        &self,
        frame: u64,
        max_search_frames: u64,
    ) -> Result<u64, EditError> {
        let (lo, hi) = snap_window_bounds(frame, max_search_frames, self.total_frames)?;
        // One lookbehind frame (`lo - 1`) lets a sign change exactly at `f == lo`
        // (`lo > 0`) be detected; the lookbehind frame itself is never a candidate.
        let look = u64::from(lo > 0);
        let render_lo = lo - look;
        let win_len =
            usize::try_from(hi - render_lo + 1).map_err(|_| EditError::ArithmeticOverflow {
                context: "snap window length",
            })?;
        // Only channel 0 is read, so only channel 0 is rendered and charged.
        let rendered = render_range_from_pieces(
            &self.pieces,
            &self.sources,
            self.channel_count,
            1,
            self.total_frames,
            render_lo,
            win_len,
        )?;
        let ch0 = &rendered[0];

        let mut best_zc: Option<(u64, u64)> = None; // (distance, abs_frame)
        let mut best_min: Option<(f64, u64, u64)> = None; // (abs_amp, distance, abs_frame)

        for (idx, &sample) in ch0.iter().enumerate() {
            if (idx as u64) < look {
                continue;
            }
            let abs_frame = render_lo + (idx as u64);
            let dist = abs_frame.abs_diff(frame);
            let is_exact_zero = sample == 0.0;
            let is_sign_change = idx > 0
                && ((ch0[idx - 1] < 0.0 && sample > 0.0) || (ch0[idx - 1] > 0.0 && sample < 0.0));

            if is_exact_zero || is_sign_change {
                let better = match best_zc {
                    None => true,
                    Some((bd, bf)) => dist < bd || (dist == bd && abs_frame < bf),
                };
                if better {
                    best_zc = Some((dist, abs_frame));
                }
            }

            let abs_amp = sample.abs();
            let better_min = match best_min {
                None => true,
                Some((ba, bd, bf)) => {
                    abs_amp < ba
                        || (abs_amp == ba && (dist < bd || (dist == bd && abs_frame < bf)))
                }
            };
            if better_min {
                best_min = Some((abs_amp, dist, abs_frame));
            }
        }

        if let Some((_, f)) = best_zc {
            Ok(f)
        } else if let Some((_, _, f)) = best_min {
            Ok(f)
        } else {
            Ok(frame)
        }
    }

    /// Restore the most recent snapshot from the bounded undo stack.
    pub fn undo(&mut self) -> Result<(), EditError> {
        let prev = self.undo_stack.pop_back().ok_or(EditError::EmptyUndoStack)?;
        if self.redo_stack.len() >= MAX_UNDO_DEPTH {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(TimelineSnapshot {
            pieces: std::mem::replace(&mut self.pieces, prev.pieces),
            total_frames: std::mem::replace(&mut self.total_frames, prev.total_frames),
        });
        Ok(())
    }

    /// Re-apply the most recently undone snapshot from the redo stack.
    pub fn redo(&mut self) -> Result<(), EditError> {
        let next = self.redo_stack.pop().ok_or(EditError::EmptyRedoStack)?;
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(TimelineSnapshot {
            pieces: std::mem::replace(&mut self.pieces, next.pieces),
            total_frames: std::mem::replace(&mut self.total_frames, next.total_frames),
        });
        Ok(())
    }

    /// Render `[start_frame, start_frame + num_frames)` into `[channel][frame]`
    /// finite FTZ-canonicalized `f64` vectors (`num_frames <= MAX_RENDER_FRAMES`).
    pub fn render_range(
        &self,
        start_frame: u64,
        num_frames: usize,
    ) -> Result<Vec<Vec<f64>>, EditError> {
        render_range_from_pieces(
            &self.pieces,
            &self.sources,
            self.channel_count,
            self.channel_count,
            self.total_frames,
            start_frame,
            num_frames,
        )
    }

    /// Render `[start_frame, start_frame + num_frames)` and encode as canonical
    /// 16-bit PCM RIFF/WAVE bytes via `pcm-audio`.
    pub fn export_wav_bytes(
        &self,
        start_frame: u64,
        num_frames: usize,
    ) -> Result<Vec<u8>, EditError> {
        if num_frames == 0 {
            return Err(EditError::InvalidParameter {
                field: "num_frames",
                reason: "export_wav_bytes requires at least 1 frame".to_string(),
            });
        }
        // Validate every `pcm-audio` limit before rendering a single sample.
        validate_wav_export_limits(self.sample_rate_hz, self.channel_count, num_frames)?;
        let rendered = self.render_range(start_frame, num_frames)?;
        encode_wav_via_pcm_audio(self.sample_rate_hz, self.channel_count, &rendered, num_frames)
    }

    fn check_source_compat(&self, source: &AudioSource) -> Result<(), EditError> {
        if source.sample_rate_hz() != self.sample_rate_hz {
            return Err(EditError::InvalidParameter {
                field: "sample_rate_hz",
                reason: format!(
                    "source sample rate {} Hz does not match document {} Hz",
                    source.sample_rate_hz(),
                    self.sample_rate_hz
                ),
            });
        }
        if source.channel_count() != self.channel_count {
            return Err(EditError::InvalidParameter {
                field: "channel_count",
                reason: format!(
                    "source channel count {} does not match document {}",
                    source.channel_count(),
                    self.channel_count
                ),
            });
        }
        Ok(())
    }

    fn commit_edit(&mut self, next_pieces: Vec<AudioPiece>, next_total: u64) {
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(TimelineSnapshot {
            pieces: std::mem::replace(&mut self.pieces, next_pieces),
            total_frames: std::mem::replace(&mut self.total_frames, next_total),
        });
        self.redo_stack.clear();
    }

    fn build_insert_pieces(
        &self,
        at: u64,
        inserted: &[AudioPiece],
    ) -> Result<Vec<AudioPiece>, EditError> {
        if at > self.total_frames {
            return Err(EditError::OutOfBounds {
                context: "insert position exceeds total_frames",
            });
        }
        let mut out = Vec::with_capacity(self.pieces.len() + inserted.len() + 1);
        if at > 0 {
            out.extend(slice_piece_list(&self.pieces, 0, at)?);
        }
        out.extend(inserted.iter().cloned());
        if at < self.total_frames {
            out.extend(slice_piece_list(&self.pieces, at, self.total_frames - at)?);
        }
        Ok(out)
    }

    fn build_replace_pieces(
        &self,
        start: u64,
        len: u64,
        replacement: &[AudioPiece],
    ) -> Result<Vec<AudioPiece>, EditError> {
        let end = start
            .checked_add(len)
            .ok_or(EditError::ArithmeticOverflow {
                context: "replace range end",
            })?;
        if end > self.total_frames {
            return Err(EditError::OutOfBounds {
                context: "replace range exceeds total_frames",
            });
        }
        let mut out = Vec::with_capacity(self.pieces.len() + replacement.len() + 1);
        if start > 0 {
            out.extend(slice_piece_list(&self.pieces, 0, start)?);
        }
        out.extend(replacement.iter().cloned());
        if end < self.total_frames {
            out.extend(slice_piece_list(
                &self.pieces,
                end,
                self.total_frames - end,
            )?);
        }
        Ok(out)
    }

    fn validate_piece_tree(&self, pieces: &[AudioPiece], depth: usize) -> Result<(), EditError> {
        if depth > MAX_XFADE_DEPTH {
            return Err(EditError::LimitExceeded {
                limit: "MAX_XFADE_DEPTH",
                actual: depth as u64,
                max: MAX_XFADE_DEPTH as u64,
            });
        }
        for piece in pieces {
            match piece {
                AudioPiece::Source(span) => {
                    let src = self
                        .sources
                        .get(span.buffer_id.0 as usize)
                        .ok_or(EditError::NotFound {
                            entity: "AudioSource",
                            id: span.buffer_id.0,
                        })?;
                    let _ = validate_gain(span.gain)?;
                    let _ = validate_range_u64(span.start_frame, span.len_frames, src.len_frames())?;
                }
                AudioPiece::Silence { len_frames } => {
                    if *len_frames == 0 || *len_frames > MAX_TOTAL_FRAMES {
                        return Err(EditError::InvalidParameter {
                            field: "len_frames",
                            reason: "silence piece length out of bounds".to_string(),
                        });
                    }
                }
                AudioPiece::Crossfade {
                    left,
                    right,
                    len_frames,
                    window_start,
                    total_xfade_frames,
                    ..
                } => {
                    if *len_frames == 0 || *len_frames > MAX_TOTAL_FRAMES {
                        return Err(EditError::InvalidParameter {
                            field: "len_frames",
                            reason: "crossfade piece length out of bounds".to_string(),
                        });
                    }
                    let win_end = window_start.checked_add(*len_frames).ok_or(
                        EditError::ArithmeticOverflow {
                            context: "crossfade window end",
                        },
                    )?;
                    if win_end > *total_xfade_frames {
                        return Err(EditError::InvalidParameter {
                            field: "window_start",
                            reason: "crossfade window exceeds total_xfade_frames".to_string(),
                        });
                    }
                    if sum_piece_frames(left)? != *len_frames
                        || sum_piece_frames(right)? != *len_frames
                    {
                        return Err(EditError::InvalidParameter {
                            field: "crossfade",
                            reason: "crossfade branch length mismatch".to_string(),
                        });
                    }
                    self.validate_piece_tree(left, depth + 1)?;
                    self.validate_piece_tree(right, depth + 1)?;
                }
            }
        }
        Ok(())
    }
}
