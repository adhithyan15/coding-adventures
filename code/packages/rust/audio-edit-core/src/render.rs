//! Bounded chunked piece-table renderer and PCM RIFF/WAVE exporter for `audio-edit-core`.
//!
//! Every render call carries a **work budget** ([`MAX_RENDER_WORK_FRAMES`]): each
//! piece evaluation (leaf or crossfade node) is charged the number of frames it
//! produces, so a deeply nested crossfade tree (whose branches are re-evaluated
//! per chunk) fails closed instead of amplifying one `render_range` call into
//! an unbounded amount of CPU work (**CWE-400 / CWE-407**).

use crate::buffer::AudioSource;
use crate::edit::AudioPiece;
use crate::error::{
    canonicalize_sample, EditError, MAX_RENDER_FRAMES, MAX_RENDER_WORK_FRAMES, MAX_XFADE_DEPTH,
};
use pcm_audio::{PcmAudio, PcmFormat, DEFAULT_FULL_SCALE_VOLTAGE};

/// Bounded per-chunk scratch frame window inside crossfade rendering (**CWE-400**).
const RENDER_CHUNK_FRAMES: usize = 4_096;

/// Immutable render parameters plus the remaining per-call work budget.
struct RenderCtx<'a> {
    sources: &'a [AudioSource],
    /// Channel count of the document (every source must match it).
    doc_channels: usize,
    /// Number of leading channels actually rendered (`1..=doc_channels`).
    out_channels: usize,
    /// Remaining work budget in frame evaluations.
    budget: u64,
}

impl RenderCtx<'_> {
    /// Charge `frames` evaluated frames against the budget, failing closed.
    fn charge(&mut self, frames: u64) -> Result<(), EditError> {
        match self.budget.checked_sub(frames) {
            Some(rest) => {
                self.budget = rest;
                Ok(())
            }
            None => Err(EditError::LimitExceeded {
                limit: "MAX_RENDER_WORK_FRAMES",
                actual: MAX_RENDER_WORK_FRAMES
                    .saturating_sub(self.budget)
                    .saturating_add(frames),
                max: MAX_RENDER_WORK_FRAMES,
            }),
        }
    }
}

/// Render `[start_frame, start_frame + num_frames)` across `pieces` into
/// `[channel][frame]` `f64` vectors with finite FTZ-canonicalized samples.
///
/// Only the first `out_channels` channels are produced and evaluated.
pub(crate) fn render_range_from_pieces(
    pieces: &[AudioPiece],
    sources: &[AudioSource],
    channel_count: usize,
    out_channels: usize,
    total_frames: u64,
    start_frame: u64,
    num_frames: usize,
) -> Result<Vec<Vec<f64>>, EditError> {
    if num_frames > MAX_RENDER_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_FRAMES",
            actual: num_frames as u64,
            max: MAX_RENDER_FRAMES as u64,
        });
    }
    let len_u64 = num_frames as u64;
    let end_frame = start_frame
        .checked_add(len_u64)
        .ok_or(EditError::ArithmeticOverflow {
            context: "render range end",
        })?;
    if end_frame > total_frames {
        return Err(EditError::OutOfBounds {
            context: "render_range exceeds document total_frames",
        });
    }
    if out_channels == 0 || out_channels > channel_count {
        return Err(EditError::InvalidParameter {
            field: "out_channels",
            reason: "rendered channel count must be in 1..=document channels".to_string(),
        });
    }

    let mut out = vec![vec![0.0_f64; num_frames]; out_channels];
    if num_frames == 0 {
        return Ok(out);
    }

    let mut ctx = RenderCtx {
        sources,
        doc_channels: channel_count,
        out_channels,
        budget: MAX_RENDER_WORK_FRAMES,
    };
    render_pieces_into(&mut ctx, pieces, start_frame, num_frames, &mut out, 0, 0)?;
    Ok(out)
}

fn render_pieces_into(
    ctx: &mut RenderCtx<'_>,
    pieces: &[AudioPiece],
    start_frame: u64,
    num_frames: usize,
    out: &mut [Vec<f64>],
    out_base: usize,
    depth: usize,
) -> Result<(), EditError> {
    if depth > MAX_XFADE_DEPTH {
        return Err(EditError::LimitExceeded {
            limit: "MAX_XFADE_DEPTH",
            actual: depth as u64,
            max: MAX_XFADE_DEPTH as u64,
        });
    }
    let end_frame = start_frame
        .checked_add(num_frames as u64)
        .ok_or(EditError::ArithmeticOverflow {
            context: "render slice end",
        })?;
    let mut cursor = 0u64;

    for piece in pieces {
        let p_len = piece.len_frames();
        let p_end = cursor
            .checked_add(p_len)
            .ok_or(EditError::ArithmeticOverflow {
                context: "render cursor advance",
            })?;
        if p_end > start_frame && cursor < end_frame {
            let local_start = start_frame.saturating_sub(cursor);
            let local_end = end_frame.min(p_end) - cursor;
            let local_len = usize::try_from(local_end - local_start).map_err(|_| {
                EditError::ArithmeticOverflow {
                    context: "render local length",
                }
            })?;
            let out_offset = out_base
                + usize::try_from(cursor.max(start_frame) - start_frame).map_err(|_| {
                    EditError::ArithmeticOverflow {
                        context: "render output offset",
                    }
                })?;

            render_single_piece(ctx, piece, local_start, local_len, out, out_offset, depth)?;
        }
        cursor = p_end;
        if cursor >= end_frame {
            break;
        }
    }
    Ok(())
}

fn render_single_piece(
    ctx: &mut RenderCtx<'_>,
    piece: &AudioPiece,
    local_start: u64,
    local_len: usize,
    out: &mut [Vec<f64>],
    out_offset: usize,
    depth: usize,
) -> Result<(), EditError> {
    ctx.charge(local_len as u64)?;
    let out_channels = ctx.out_channels;
    match piece {
        AudioPiece::Silence { .. } => {
            for ch in out.iter_mut().take(out_channels) {
                for slot in &mut ch[out_offset..out_offset + local_len] {
                    *slot = 0.0;
                }
            }
            Ok(())
        }
        AudioPiece::Source(span) => {
            let src = ctx
                .sources
                .get(span.buffer_id.0 as usize)
                .ok_or(EditError::NotFound {
                    entity: "AudioSource",
                    id: span.buffer_id.0,
                })?;
            if src.channel_count() != ctx.doc_channels {
                return Err(EditError::InvalidParameter {
                    field: "channel_count",
                    reason: "source channel count mismatch".to_string(),
                });
            }
            let src_end = span
                .start_frame
                .checked_add(span.len_frames)
                .ok_or(EditError::ArithmeticOverflow {
                    context: "source span end",
                })?;
            if src_end > src.len_frames() {
                return Err(EditError::OutOfBounds {
                    context: "source span exceeds backing buffer",
                });
            }

            let src_channels = src.channels();
            for i in 0..local_len {
                let rel = local_start + (i as u64);
                let frame_idx = if span.reversed {
                    (src_end - 1 - rel) as usize
                } else {
                    (span.start_frame + rel) as usize
                };
                for ch in 0..out_channels {
                    let raw = src_channels[ch][frame_idx] * span.gain;
                    let signed = if span.inverted { -raw } else { raw };
                    out[ch][out_offset + i] = canonicalize_sample("rendered_sample", signed)?;
                }
            }
            Ok(())
        }
        AudioPiece::Crossfade {
            left,
            right,
            len_frames,
            curve,
            window_start,
            total_xfade_frames,
            reversed,
        } => {
            let chunk_cap = RENDER_CHUNK_FRAMES.min(local_len);
            let mut left_chunk = vec![vec![0.0_f64; chunk_cap]; out_channels];
            let mut right_chunk = vec![vec![0.0_f64; chunk_cap]; out_channels];

            let mut done = 0usize;
            while done < local_len {
                let step = (local_len - done).min(RENDER_CHUNK_FRAMES);
                let chunk_start = local_start + (done as u64);

                render_pieces_into(ctx, left, chunk_start, step, &mut left_chunk, 0, depth + 1)?;
                render_pieces_into(ctx, right, chunk_start, step, &mut right_chunk, 0, depth + 1)?;

                for i in 0..step {
                    let local_idx = chunk_start + (i as u64);
                    let curve_pos = if *reversed {
                        let tail = (*len_frames - 1).checked_sub(local_idx).ok_or(
                            EditError::ArithmeticOverflow {
                                context: "reversed crossfade index",
                            },
                        )?;
                        window_start + tail
                    } else {
                        window_start + local_idx
                    };
                    let (lg, rg) = curve.gains_at(curve_pos, *total_xfade_frames);
                    for ch in 0..out_channels {
                        let mixed = lg * left_chunk[ch][i] + rg * right_chunk[ch][i];
                        out[ch][out_offset + done + i] =
                            canonicalize_sample("crossfade_sample", mixed)?;
                    }
                }
                done += step;
            }
            Ok(())
        }
    }
}

/// Validate every `pcm-audio` export limit for an `num_frames` x `channel_count`
/// 16-bit export **before** any sample is rendered (**CWE-400 / CWE-190**).
pub(crate) fn validate_wav_export_limits(
    sample_rate_hz: u32,
    channel_count: usize,
    num_frames: usize,
) -> Result<(), EditError> {
    if num_frames == 0 {
        return Err(EditError::InvalidParameter {
            field: "num_frames",
            reason: "export_wav_bytes requires at least 1 frame".to_string(),
        });
    }
    if num_frames > MAX_RENDER_FRAMES {
        return Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_FRAMES",
            actual: num_frames as u64,
            max: MAX_RENDER_FRAMES as u64,
        });
    }
    if channel_count == 0 || channel_count > pcm_audio::MAX_CHANNELS as usize {
        return Err(EditError::PcmExportError(format!(
            "channel count {channel_count} exceeds pcm-audio MAX_CHANNELS ({})",
            pcm_audio::MAX_CHANNELS
        )));
    }
    let sr_f64 = f64::from(sample_rate_hz);
    if sr_f64 > pcm_audio::MAX_SAMPLE_RATE_HZ {
        return Err(EditError::PcmExportError(format!(
            "sample rate {sample_rate_hz} Hz exceeds pcm-audio MAX_SAMPLE_RATE_HZ ({})",
            pcm_audio::MAX_SAMPLE_RATE_HZ
        )));
    }

    let total_samples = num_frames
        .checked_mul(channel_count)
        .ok_or(EditError::ArithmeticOverflow {
            context: "interleaved PCM sample count",
        })?;
    if total_samples > pcm_audio::MAX_SAMPLES {
        return Err(EditError::PcmExportError(format!(
            "interleaved sample count {total_samples} exceeds pcm-audio MAX_SAMPLES ({})",
            pcm_audio::MAX_SAMPLES
        )));
    }
    // `PcmAudio` measures duration as interleaved samples / sample rate.
    let duration = (total_samples as f64) / sr_f64;
    if duration > pcm_audio::MAX_DURATION_SECONDS {
        return Err(EditError::PcmExportError(format!(
            "duration {duration} s exceeds pcm-audio MAX_DURATION_SECONDS ({})",
            pcm_audio::MAX_DURATION_SECONDS
        )));
    }
    let data = pcm_audio::compute_data_size(num_frames as u64, channel_count as u16, 2)
        .map_err(|e| EditError::PcmExportError(e.to_string()))?;
    let _ = pcm_audio::compute_wav_file_size(data.bytes)
        .map_err(|e| EditError::PcmExportError(e.to_string()))?;
    Ok(())
}

/// Encode rendered `[channel][frame]` samples into canonical 16-bit PCM RIFF/WAVE bytes via `pcm-audio`.
pub(crate) fn encode_wav_via_pcm_audio(
    sample_rate_hz: u32,
    channel_count: usize,
    rendered: &[Vec<f64>],
    num_frames: usize,
) -> Result<Vec<u8>, EditError> {
    validate_wav_export_limits(sample_rate_hz, channel_count, num_frames)?;
    let sr_f64 = f64::from(sample_rate_hz);

    let total_samples = num_frames
        .checked_mul(channel_count)
        .ok_or(EditError::ArithmeticOverflow {
            context: "interleaved PCM sample count",
        })?;
    let mut interleaved = Vec::with_capacity(total_samples);
    for frame in 0..num_frames {
        for ch_buf in rendered.iter().take(channel_count) {
            interleaved.push(ch_buf[frame]);
        }
    }

    let format = PcmFormat::new(
        sr_f64,
        channel_count as u16,
        16,
        DEFAULT_FULL_SCALE_VOLTAGE,
    )
    .map_err(|e| EditError::PcmExportError(e.to_string()))?;

    let pcm = PcmAudio::from_f64_slice(&interleaved, format, 0.0)
        .map_err(|e| EditError::PcmExportError(e.to_string()))?;
    pcm.to_wav_bytes()
        .map_err(|e| EditError::PcmExportError(e.to_string()))
}
