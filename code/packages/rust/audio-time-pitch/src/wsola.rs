//! WSOLA (Waveform-Similarity Overlap-Add) time-stretcher (`AUD02`).
//!
//! Per-channel, deterministic, iterative (`CWE-674` safe), streaming-safe WSOLA
//! supporting `1..=MAX_CHANNELS` (`16`) interleaved channels, `time_ratio` in
//! `[0.25, 4.0]`, bounded similarity search window (`<= MAX_SEARCH_WINDOW`),
//! periodic Hann COLA analysis/synthesis, shared per-call `WorkBudget`, and
//! atomic rollback on error.

use std::collections::VecDeque;
use std::f64::consts::PI;

use crate::error::{
    canonicalize_output_sample, checked_output_frames, checked_projected_output_frames,
    deinterleave_and_validate, flush_denormal_unchecked, interleave_canonical_output,
    validate_channels, validate_frame_size, validate_sample_rate, validate_search_window,
    validate_time_ratio, TimePitchError, WorkBudget, MAX_BUFFERED_INPUT_FRAMES,
    MAX_OUTPUT_FRAMES, MAX_TIME_RATIO,
};

/// Configuration for [`WsolaTimeStretcher`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WsolaConfig {
    /// Audio sample rate in Hertz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Interleaved channel count (`1..=16`).
    pub channels: usize,
    /// Time-stretch ratio (`output_len / input_len` in `[0.25, 4.0]`).
    pub time_ratio: f64,
    /// Power-of-two analysis/synthesis frame size in `[64, 8_192]`.
    pub frame_size: usize,
    /// Half-width similarity search radius in `0..=1_024` frames.
    pub search_window: usize,
}

impl Default for WsolaConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            channels: 1,
            time_ratio: 1.0,
            frame_size: 1_024,
            search_window: 256,
        }
    }
}

impl WsolaConfig {
    /// Validate all configuration bounds upfront (**CWE-20 / CWE-369 / CWE-400**).
    pub fn validate(&self) -> Result<Self, TimePitchError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let channels = validate_channels(self.channels)?;
        let time_ratio = validate_time_ratio(self.time_ratio)?;
        let frame_size = validate_frame_size(self.frame_size)?;
        let search_window = validate_search_window(self.search_window)?;
        Ok(Self {
            sample_rate_hz,
            channels,
            time_ratio,
            frame_size,
            search_window,
        })
    }
}

#[derive(Debug, Clone)]
struct WsolaChannelState {
    in_buf: VecDeque<f64>,
    in_base: u64,
    next_a_pos: f64,
    ola_buf: Vec<f64>,
    ola_norm: Vec<f64>,
    ref_overlap: Vec<f64>,
    initialized: bool,
}

impl WsolaChannelState {
    fn new(frame_size: usize) -> Self {
        let hs = frame_size / 2;
        Self {
            in_buf: VecDeque::new(),
            in_base: 0,
            next_a_pos: 0.0,
            ola_buf: vec![0.0; frame_size],
            ola_norm: vec![0.0; frame_size],
            ref_overlap: vec![0.0; hs],
            initialized: false,
        }
    }

    fn reset(&mut self) {
        self.in_buf.clear();
        self.in_base = 0;
        self.next_a_pos = 0.0;
        self.ola_buf.fill(0.0);
        self.ola_norm.fill(0.0);
        self.ref_overlap.fill(0.0);
        self.initialized = false;
    }
}

/// Build a periodic Hann window (`w[n] + w[n + N/2] == 1.0` for even `N`).
fn build_periodic_hann(frame_size: usize) -> Vec<f64> {
    let n_f = frame_size as f64;
    (0..frame_size)
        .map(|n| 0.5 * (1.0 - (2.0 * PI * (n as f64) / n_f).cos()))
        .collect()
}

/// Streaming-safe, per-channel WSOLA time-stretcher (`AUD02`).
#[derive(Debug, Clone)]
pub struct WsolaTimeStretcher {
    config: WsolaConfig,
    window: Vec<f64>,
    channels_state: Vec<WsolaChannelState>,
    total_in_frames: u64,
    total_out_frames: u64,
    target_out_frames_f: f64,
}

impl WsolaTimeStretcher {
    /// Construct a new [`WsolaTimeStretcher`] after validating `config`.
    pub fn new(config: WsolaConfig) -> Result<Self, TimePitchError> {
        let validated = config.validate()?;
        let window = build_periodic_hann(validated.frame_size);
        let channels_state = (0..validated.channels)
            .map(|_| WsolaChannelState::new(validated.frame_size))
            .collect();
        Ok(Self {
            config: validated,
            window,
            channels_state,
            total_in_frames: 0,
            total_out_frames: 0,
            target_out_frames_f: 0.0,
        })
    }

    /// Return the active validated configuration.
    pub fn config(&self) -> WsolaConfig {
        self.config
    }

    /// Total input frames accepted across `process` calls since construction / `reset`.
    pub fn total_in_frames(&self) -> u64 {
        self.total_in_frames
    }

    /// Total output frames emitted across `process` / `flush` calls.
    pub fn total_out_frames(&self) -> u64 {
        self.total_out_frames
    }

    /// Update `time_ratio` atomically, re-pricing unconsumed buffered input
    /// frames at the new ratio (leaves state unchanged on error).
    pub fn set_time_ratio(&mut self, ratio: f64) -> Result<(), TimePitchError> {
        let r = validate_time_ratio(ratio)?;
        let unconsumed_in = (self.total_in_frames as f64) - self.channels_state[0].next_a_pos;
        self.target_out_frames_f = (self.total_out_frames as f64) + unconsumed_in * r;
        self.config.time_ratio = r;
        Ok(())
    }

    /// Reset all streaming buffers and cursors to initial silence state.
    pub fn reset(&mut self) {
        for ch in &mut self.channels_state {
            ch.reset();
        }
        self.total_in_frames = 0;
        self.total_out_frames = 0;
        self.target_out_frames_f = 0.0;
    }

    /// Process an interleaved chunk of `f64` audio frames (`frames * channels`).
    ///
    /// On any error (invalid samples, shape mismatch, cap overflow, or
    /// `MAX_WORK_BUDGET` exhaustion), processor state remains unchanged.
    pub fn process(&mut self, input: &[f64]) -> Result<Vec<f64>, TimePitchError> {
        let ch_count = self.config.channels;
        if !input.len().is_multiple_of(ch_count) {
            return Err(TimePitchError::ShapeMismatch {
                detail: format!(
                    "input length {} is not divisible by channels ({ch_count})",
                    input.len()
                ),
            });
        }
        let input_frames = input.len() / ch_count;
        let _est_out_frames = checked_output_frames(input_frames, self.config.time_ratio)?;

        if input_frames == 0 {
            return Ok(Vec::new());
        }

        // Check streaming FIFO capacity before buffering or allocating.
        let buffered_before = self.channels_state[0].in_buf.len();
        let projected_buf =
            buffered_before
                .checked_add(input_frames)
                .ok_or(TimePitchError::CheckedOverflow {
                    field: "buffered_input_frames",
                })?;
        if projected_buf > MAX_BUFFERED_INPUT_FRAMES {
            return Err(TimePitchError::LimitExceeded {
                limit: "MAX_BUFFERED_INPUT_FRAMES",
                actual: projected_buf as u64,
                max: MAX_BUFFERED_INPUT_FRAMES as u64,
            });
        }
        let _est_projected =
            checked_projected_output_frames(projected_buf, self.config.time_ratio, MAX_TIME_RATIO)?;

        let mut budget = WorkBudget::default_budget();
        let planar = deinterleave_and_validate(input, ch_count, &mut budget)?;

        // Stage channel states so any budget exhaustion or error rolls back atomically.
        let mut next_states = self.channels_state.clone();
        let mut ch_outputs: Vec<Vec<f64>> = Vec::with_capacity(ch_count);

        for (c, state) in next_states.iter_mut().enumerate() {
            budget.charge(1)?;
            state.in_buf.extend(planar[c].iter().copied());
            let emitted = run_wsola_channel_hops(
                state,
                &self.window,
                self.config.frame_size,
                self.config.search_window,
                self.config.time_ratio,
                false,
                &mut budget,
            )?;
            ch_outputs.push(emitted);
        }

        let out_frames = ch_outputs.first().map_or(0, Vec::len);
        for ch_out in &ch_outputs {
            if ch_out.len() != out_frames {
                return Err(TimePitchError::ShapeMismatch {
                    detail: "channel output frame mismatch in WSOLA".to_string(),
                });
            }
        }

        let out = interleave_canonical_output(&ch_outputs, out_frames, ch_count, &mut budget)?;

        // Commit atomically.
        self.channels_state = next_states;
        self.total_in_frames = self.total_in_frames.saturating_add(input_frames as u64);
        self.target_out_frames_f += (input_frames as f64) * self.config.time_ratio;
        self.total_out_frames = self.total_out_frames.saturating_add(out_frames as u64);

        Ok(out)
    }

    /// Flush remaining buffered audio at the end of a stream, emitting the exact
    /// remaining target frames and resetting streaming cursors.
    ///
    /// On error, state remains unchanged.
    pub fn flush(&mut self) -> Result<Vec<f64>, TimePitchError> {
        if self.total_in_frames == 0 && self.channels_state[0].in_buf.is_empty() {
            return Ok(Vec::new());
        }

        let target_total = self.target_out_frames_f.round().max(0.0) as u64;
        let remaining_u64 = target_total.saturating_sub(self.total_out_frames);
        if remaining_u64 > MAX_OUTPUT_FRAMES as u64 {
            return Err(TimePitchError::LimitExceeded {
                limit: "MAX_OUTPUT_FRAMES",
                actual: remaining_u64,
                max: MAX_OUTPUT_FRAMES as u64,
            });
        }
        let remaining_frames = remaining_u64 as usize;

        let ch_count = self.config.channels;
        let mut budget = WorkBudget::default_budget();
        let mut next_states = self.channels_state.clone();
        let mut ch_outputs: Vec<Vec<f64>> = Vec::with_capacity(ch_count);

        let frame_size = self.config.frame_size;
        let hs = frame_size / 2;
        let search_window = self.config.search_window;

        for state in &mut next_states {
            budget.charge(1)?;
            let mut out_ch = run_wsola_channel_hops(
                state,
                &self.window,
                frame_size,
                search_window,
                self.config.time_ratio,
                true,
                &mut budget,
            )?;

            // Emit hops with zero-padding until we reach `remaining_frames`.
            while out_ch.len() < remaining_frames {
                budget.charge(1)?;
                let a_nom_global = state.next_a_pos.round().max(0.0) as u64;
                let a_nom_local = a_nom_global.saturating_sub(state.in_base) as usize;
                let needed = a_nom_local
                    .saturating_add(search_window)
                    .saturating_add(frame_size);
                if state.in_buf.len() < needed {
                    let pad = needed - state.in_buf.len();
                    budget.charge(pad as u64)?;
                    state.in_buf.resize(needed, 0.0);
                }
                let mut hop_out = run_wsola_channel_hops(
                    state,
                    &self.window,
                    frame_size,
                    search_window,
                    self.config.time_ratio,
                    true,
                    &mut budget,
                )?;
                if hop_out.is_empty() {
                    // Fallback: emit remaining OLA tail cleanly.
                    let need = remaining_frames - out_ch.len();
                    let take = need.min(hs);
                    for i in 0..take {
                        budget.charge(1)?;
                        let sample = if state.ola_norm[i] > 1.0e-12 {
                            state.ola_buf[i] / state.ola_norm[i]
                        } else {
                            state.ola_buf[i]
                        };
                        out_ch.push(canonicalize_output_sample(sample)?);
                    }
                    if take < need {
                        out_ch.resize(remaining_frames, 0.0);
                    }
                    break;
                }
                out_ch.append(&mut hop_out);
            }
            out_ch.truncate(remaining_frames);
            ch_outputs.push(out_ch);
        }

        let out = interleave_canonical_output(&ch_outputs, remaining_frames, ch_count, &mut budget)?;

        for state in &mut next_states {
            state.reset();
        }
        self.channels_state = next_states;
        self.total_in_frames = 0;
        self.total_out_frames = 0;
        self.target_out_frames_f = 0.0;

        Ok(out)
    }

    /// Single-shot offline WSOLA rendering helper: validates input and output bounds
    /// upfront before allocating, processes `input`, and flushes cleanly.
    pub fn render_offline(config: WsolaConfig, input: &[f64]) -> Result<Vec<f64>, TimePitchError> {
        let validated = config.validate()?;
        let ch_count = validated.channels;
        if !input.len().is_multiple_of(ch_count) {
            return Err(TimePitchError::ShapeMismatch {
                detail: format!(
                    "input length {} is not divisible by channels ({ch_count})",
                    input.len()
                ),
            });
        }
        let input_frames = input.len() / ch_count;
        let _est = checked_output_frames(input_frames, validated.time_ratio)?;
        if input_frames == 0 {
            return Ok(Vec::new());
        }
        let mut proc = Self::new(validated)?;
        let mut out = proc.process(input)?;
        let mut tail = proc.flush()?;
        out.append(&mut tail);
        Ok(out)
    }
}

/// Run as many complete WSOLA synthesis hops as `state.in_buf` allows.
/// When `allow_edge_search` is true, candidate offsets stop at `in_buf.len() - frame_size`.
fn run_wsola_channel_hops(
    state: &mut WsolaChannelState,
    window: &[f64],
    frame_size: usize,
    search_window: usize,
    time_ratio: f64,
    allow_edge_search: bool,
    budget: &mut WorkBudget,
) -> Result<Vec<f64>, TimePitchError> {
    let hs = frame_size / 2;
    let ha_f = (hs as f64) / time_ratio;
    let mut emitted = Vec::new();

    loop {
        budget.charge(1)?;
        let a_nom_global = state.next_a_pos.round().max(0.0) as u64;
        if a_nom_global < state.in_base {
            break;
        }
        let a_nom_local = (a_nom_global - state.in_base) as usize;

        let required_end = if allow_edge_search {
            a_nom_local.saturating_add(frame_size)
        } else {
            a_nom_local
                .saturating_add(search_window)
                .saturating_add(frame_size)
        };
        if state.in_buf.len() < required_end {
            break;
        }

        if !state.initialized {
            // Initial frame: emit leading half directly for exact unity gain at sample 0,
            // and prime OLA tail + natural continuation reference.
            for &sample in state.in_buf.iter().take(hs) {
                budget.charge(1)?;
                emitted.push(canonicalize_output_sample(sample)?);
            }
            for i in 0..hs {
                budget.charge(1)?;
                let idx = hs + i;
                state.ola_buf[i] = state.in_buf[idx] * window[idx];
                state.ola_norm[i] = window[idx];
                state.ref_overlap[i] = state.in_buf[idx];
            }
            for i in hs..frame_size {
                state.ola_buf[i] = 0.0;
                state.ola_norm[i] = 0.0;
            }
            state.initialized = true;
            state.next_a_pos += ha_f;
            trim_consumed_input(state, search_window, budget)?;
            continue;
        }

        // Bounded WSOLA normalized cross-correlation search around `a_nom_local`.
        let max_valid_start = state.in_buf.len() - frame_size;
        let min_cand = a_nom_local.saturating_sub(search_window);
        let max_cand = a_nom_local
            .saturating_add(search_window)
            .min(max_valid_start);

        if min_cand > max_cand {
            break;
        }

        let mut e_ref = 0.0_f64;
        for &r in &state.ref_overlap {
            budget.charge(1)?;
            e_ref += r * r;
        }

        let mut best_cand = a_nom_local.clamp(min_cand, max_cand);
        let mut best_score = f64::NEG_INFINITY;
        let mut best_dist = usize::MAX;

        for cand in min_cand..=max_cand {
            budget.charge(1)?;
            let mut num = 0.0_f64;
            let mut e_cand = 0.0_f64;
            for k in 0..hs {
                budget.charge(1)?;
                let c_val = state.in_buf[cand + k];
                let r_val = state.ref_overlap[k];
                num += c_val * r_val;
                e_cand += c_val * c_val;
            }
            let score = if e_ref <= 1.0e-24 && e_cand <= 1.0e-24 {
                1.0
            } else {
                let denom = (e_cand * e_ref).sqrt();
                if denom <= 1.0e-24 || !denom.is_finite() {
                    0.0
                } else {
                    num / denom
                }
            };
            let dist = cand.abs_diff(a_nom_local);
            if score > best_score + 1.0e-12
                || ((score - best_score).abs() <= 1.0e-12 && dist < best_dist)
            {
                best_score = score;
                best_cand = cand;
                best_dist = dist;
            }
        }

        // Overlap-add best candidate frame with periodic Hann window.
        for (i, &w) in window.iter().enumerate().take(frame_size) {
            budget.charge(1)?;
            state.ola_buf[i] += state.in_buf[best_cand + i] * w;
            state.ola_norm[i] += w;
        }

        // Emit finalized `hs` samples with COLA normalization.
        for i in 0..hs {
            budget.charge(1)?;
            let val = if state.ola_norm[i] > 1.0e-12 {
                state.ola_buf[i] / state.ola_norm[i]
            } else {
                state.ola_buf[i]
            };
            emitted.push(canonicalize_output_sample(flush_denormal_unchecked(val))?);
        }

        // Shift OLA buffer left by `hs`.
        for i in 0..hs {
            budget.charge(1)?;
            state.ola_buf[i] = state.ola_buf[i + hs];
            state.ola_norm[i] = state.ola_norm[i + hs];
            state.ola_buf[i + hs] = 0.0;
            state.ola_norm[i + hs] = 0.0;
        }

        // Update natural continuation reference (`[best_cand + hs .. best_cand + frame_size]`).
        for i in 0..hs {
            budget.charge(1)?;
            state.ref_overlap[i] = state.in_buf[best_cand + hs + i];
        }

        state.next_a_pos += ha_f;
        trim_consumed_input(state, search_window, budget)?;
    }

    Ok(emitted)
}

#[inline]
fn trim_consumed_input(
    state: &mut WsolaChannelState,
    search_window: usize,
    budget: &mut WorkBudget,
) -> Result<(), TimePitchError> {
    let keep_from = (state.next_a_pos.floor().max(0.0) as u64).saturating_sub(search_window as u64);
    if keep_from > state.in_base {
        let drop_count = ((keep_from - state.in_base) as usize).min(state.in_buf.len());
        if drop_count > 0 {
            budget.charge(drop_count as u64)?;
            for _ in 0..drop_count {
                state.in_buf.pop_front();
            }
            state.in_base = state.in_base.saturating_add(drop_count as u64);
        }
    }
    Ok(())
}