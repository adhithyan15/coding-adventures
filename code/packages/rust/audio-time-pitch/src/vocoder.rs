//! STFT-based Phase-Locked Phase Vocoder with transient phase-reset and
//! formant-agnostic resample+stretch pitch shifting (`AUD02`).
//!
//! - Delegates per-frame real FFT / IFFT to [`dsp_fft::rfft_scalar`] and
//!   [`dsp_fft::irfft_scalar`].
//! - Uses [`dsp_stft::WindowType`] for analysis/synthesis windowing.
//! - Implements Laroche & Dolson identity phase-locking around spectral magnitude
//!   peaks in `O(num_bins)` iterative passes (zero nested loops, `CWE-674` safe).
//! - Implements spectral-flux transient detection with synthesis phase reset.
//! - Pitch shifting in `[-24.0, +24.0]` semitones via time-stretching by
//!   `time_ratio * 2^(semitones / 12)` followed by 16-tap Hann-windowed
//!   anti-aliased sinc resampling.

use std::collections::VecDeque;
use std::f64::consts::PI;

use dsp_fft::{irfft_scalar, rfft_scalar};
use dsp_stft::WindowType;

use crate::error::{
    canonicalize_output_sample, checked_output_frames, checked_projected_output_frames,
    checked_scaled_frames, deinterleave_and_validate, flush_denormal_unchecked,
    interleave_canonical_output, validate_channels, validate_frame_size, validate_pitch_semitones,
    validate_sample_rate, validate_time_ratio, validate_transient_threshold, TimePitchError,
    WorkBudget, MAX_BUFFERED_INPUT_FRAMES, MAX_OUTPUT_FRAMES, MAX_TIME_RATIO,
};

/// Half-width of the 16-tap Hann-windowed sinc resampler (`k in -7..=8`).
const SINC_HALF_TAPS: isize = 8;

/// Maximum combined phase-vocoder internal stretch (`MAX_TIME_RATIO * 2^(24/12) = 16.0`).
const MAX_PV_STRETCH: f64 = MAX_TIME_RATIO * 4.0;

/// Minimum window-squared COLA normalization sum before dividing `ola_buf[i]`.
/// Steady-state overlap (`<= N/4` hop) sums to `>= 1.14` across all supported windows,
/// so values `<= 1e-3` only occur in unoverlapped boundary tapers where dividing would
/// amplify `f32` IFFT roundoff noise.
const COLA_NORM_FLOOR: f64 = 1.0e-3;

/// Configuration for [`PhaseVocoder`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaseVocoderConfig {
    /// Audio sample rate in Hertz (`[8_000.0, 384_000.0]`).
    pub sample_rate_hz: f64,
    /// Interleaved channel count (`1..=16`).
    pub channels: usize,
    /// Time-stretch ratio (`output_len / input_len` in `[0.25, 4.0]`).
    pub time_ratio: f64,
    /// Pitch shift in semitones (`[-24.0, +24.0]`, formant-agnostic).
    pub pitch_semitones: f64,
    /// Power-of-two STFT frame size in `[64, 8_192]`.
    pub frame_size: usize,
    /// Analysis/synthesis window function (default `WindowType::Hann`).
    pub window: WindowType,
    /// Enable Laroche & Dolson identity phase-locking around spectral peaks.
    pub phase_locking: bool,
    /// Enable spectral-flux transient detection with phase reset.
    pub transient_reset: bool,
    /// Positive spectral-flux jump multiplier over moving average (`[1.0, 20.0]`).
    pub transient_threshold: f64,
}

impl Default for PhaseVocoderConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            channels: 1,
            time_ratio: 1.0,
            pitch_semitones: 0.0,
            frame_size: 1_024,
            window: WindowType::Hann,
            phase_locking: true,
            transient_reset: true,
            transient_threshold: 2.5,
        }
    }
}

impl PhaseVocoderConfig {
    /// Validate all configuration bounds upfront (**CWE-20 / CWE-369 / CWE-400**).
    pub fn validate(&self) -> Result<Self, TimePitchError> {
        let sample_rate_hz = validate_sample_rate(self.sample_rate_hz)?;
        let channels = validate_channels(self.channels)?;
        let time_ratio = validate_time_ratio(self.time_ratio)?;
        let pitch_semitones = validate_pitch_semitones(self.pitch_semitones)?;
        let frame_size = validate_frame_size(self.frame_size)?;
        let transient_threshold = validate_transient_threshold(self.transient_threshold)?;
        Ok(Self {
            sample_rate_hz,
            channels,
            time_ratio,
            pitch_semitones,
            frame_size,
            window: self.window,
            phase_locking: self.phase_locking,
            transient_reset: self.transient_reset,
            transient_threshold,
        })
    }
}

#[derive(Debug, Clone)]
struct VocoderChannelState {
    in_buf: VecDeque<f64>,
    in_base: u64,
    next_a_pos: f64,
    prev_a_pos: u64,
    next_s_pos: f64,
    prev_s_pos: u64,
    ola_buf: Vec<f64>,
    ola_norm: Vec<f64>,
    prev_phase: Vec<f64>,
    prev_synth_phase: Vec<f64>,
    prev_mag: Vec<f64>,
    flux_ema: f64,
    initialized: bool,
    pv_out_buf: VecDeque<f64>,
    pv_out_base: u64,
    resample_pos: f64,
}

impl VocoderChannelState {
    fn new(frame_size: usize) -> Self {
        let bins = frame_size / 2 + 1;
        Self {
            in_buf: VecDeque::new(),
            in_base: 0,
            next_a_pos: 0.0,
            prev_a_pos: 0,
            next_s_pos: 0.0,
            prev_s_pos: 0,
            ola_buf: vec![0.0; frame_size * 2],
            ola_norm: vec![0.0; frame_size * 2],
            prev_phase: vec![0.0; bins],
            prev_synth_phase: vec![0.0; bins],
            prev_mag: vec![0.0; bins],
            flux_ema: 0.0,
            initialized: false,
            pv_out_buf: VecDeque::new(),
            pv_out_base: 0,
            resample_pos: 0.0,
        }
    }

    fn reset(&mut self) {
        self.in_buf.clear();
        self.in_base = 0;
        self.next_a_pos = 0.0;
        self.prev_a_pos = 0;
        self.next_s_pos = 0.0;
        self.prev_s_pos = 0;
        self.ola_buf.fill(0.0);
        self.ola_norm.fill(0.0);
        self.prev_phase.fill(0.0);
        self.prev_synth_phase.fill(0.0);
        self.prev_mag.fill(0.0);
        self.flux_ema = 0.0;
        self.initialized = false;
        self.pv_out_buf.clear();
        self.pv_out_base = 0;
        self.resample_pos = 0.0;
    }
}

/// Build a periodic analysis/synthesis window matching `WindowType`.
fn build_periodic_window(window: WindowType, n: usize) -> Vec<f64> {
    let nf = n as f64;
    (0..n)
        .map(|i| {
            let x = i as f64;
            match window {
                WindowType::Rectangular => 1.0,
                WindowType::Hamming => 0.54 - 0.46 * (2.0 * PI * x / nf).cos(),
                WindowType::Hann => 0.5 * (1.0 - (2.0 * PI * x / nf).cos()),
                WindowType::Blackman => {
                    0.42 - 0.5 * (2.0 * PI * x / nf).cos() + 0.08 * (4.0 * PI * x / nf).cos()
                }
            }
        })
        .collect()
}

#[inline]
fn wrap_pi(angle: f64) -> f64 {
    let two_pi = 2.0 * PI;
    let mut a = (angle + PI).rem_euclid(two_pi) - PI;
    if a == -PI {
        a = PI;
    }
    a
}

/// Streaming-safe, phase-locked Phase Vocoder (`AUD02`).
#[derive(Debug, Clone)]
pub struct PhaseVocoder {
    config: PhaseVocoderConfig,
    window: Vec<f64>,
    channels_state: Vec<VocoderChannelState>,
    total_in_frames: u64,
    total_out_frames: u64,
    target_out_frames_f: f64,
    target_pv_frames_f: f64,
}

impl PhaseVocoder {
    /// Construct a new [`PhaseVocoder`] after validating `config`.
    pub fn new(config: PhaseVocoderConfig) -> Result<Self, TimePitchError> {
        let validated = config.validate()?;
        let window = build_periodic_window(validated.window, validated.frame_size);
        let channels_state = (0..validated.channels)
            .map(|_| VocoderChannelState::new(validated.frame_size))
            .collect();
        Ok(Self {
            config: validated,
            window,
            channels_state,
            total_in_frames: 0,
            total_out_frames: 0,
            target_out_frames_f: 0.0,
            target_pv_frames_f: 0.0,
        })
    }

    /// Return the active validated configuration.
    pub fn config(&self) -> PhaseVocoderConfig {
        self.config
    }

    /// Total input frames accepted since construction / `reset`.
    pub fn total_in_frames(&self) -> u64 {
        self.total_in_frames
    }

    /// Total output frames emitted since construction / `reset`.
    pub fn total_out_frames(&self) -> u64 {
        self.total_out_frames
    }

    /// Update `time_ratio` atomically, re-pricing unconsumed input and PV tails
    /// (leaves state unchanged on error).
    pub fn set_time_ratio(&mut self, ratio: f64) -> Result<(), TimePitchError> {
        let r = validate_time_ratio(ratio)?;
        self.reprice_targets(r, self.config.pitch_semitones);
        self.config.time_ratio = r;
        Ok(())
    }

    /// Update `pitch_semitones` atomically, re-pricing unconsumed input and PV
    /// tails (leaves state unchanged on error).
    pub fn set_pitch_semitones(&mut self, semitones: f64) -> Result<(), TimePitchError> {
        let p = validate_pitch_semitones(semitones)?;
        self.reprice_targets(self.config.time_ratio, p);
        self.config.pitch_semitones = p;
        Ok(())
    }

    fn reprice_targets(&mut self, new_ratio: f64, new_semitones: f64) {
        let s0 = &self.channels_state[0];
        let new_pitch_factor = 2.0_f64.powf(new_semitones / 12.0);
        let new_pv_stretch = new_ratio * new_pitch_factor;
        let unconsumed_in = (self.total_in_frames as f64) - s0.next_a_pos;
        let emitted_pv_end = (s0.pv_out_base as f64) + (s0.pv_out_buf.len() as f64);
        // When initialized, the first hop had hs_actual=0, so `s0.next_s_pos`
        // holds the PV end including the hop already staged in `ola_buf`.
        let staged_pv_end = if s0.initialized {
            emitted_pv_end.max(s0.next_s_pos)
        } else {
            emitted_pv_end
        };
        let unconsumed_pv = (staged_pv_end - s0.resample_pos).max(0.0);
        self.target_pv_frames_f = staged_pv_end + unconsumed_in * new_pv_stretch;
        self.target_out_frames_f =
            (self.total_out_frames as f64) + (unconsumed_pv / new_pitch_factor) + unconsumed_in * new_ratio;
    }

    /// Reset all streaming buffers and phase accumulators.
    pub fn reset(&mut self) {
        for ch in &mut self.channels_state {
            ch.reset();
        }
        self.total_in_frames = 0;
        self.total_out_frames = 0;
        self.target_out_frames_f = 0.0;
        self.target_pv_frames_f = 0.0;
    }

    /// Effective pitch frequency ratio `2^(pitch_semitones / 12)`.
    #[inline]
    fn pitch_factor(&self) -> f64 {
        2.0_f64.powf(self.config.pitch_semitones / 12.0)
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
        let _est_out = checked_output_frames(input_frames, self.config.time_ratio)?;

        let pitch_factor = self.pitch_factor();
        let pv_stretch = self.config.time_ratio * pitch_factor;
        let _est_pv = checked_scaled_frames(input_frames, pv_stretch, MAX_PV_STRETCH)?;

        if input_frames == 0 {
            return Ok(Vec::new());
        }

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
        let _est_projected_out =
            checked_projected_output_frames(projected_buf, self.config.time_ratio, MAX_TIME_RATIO)?;
        let _est_projected_pv =
            checked_projected_output_frames(projected_buf, pv_stretch, MAX_PV_STRETCH)?;

        let mut budget = WorkBudget::default_budget();
        let planar = deinterleave_and_validate(input, ch_count, &mut budget)?;

        let mut next_states = self.channels_state.clone();
        let mut ch_outputs: Vec<Vec<f64>> = Vec::with_capacity(ch_count);

        for (c, state) in next_states.iter_mut().enumerate() {
            budget.charge(1)?;
            state.in_buf.extend(planar[c].iter().copied());
            run_pv_channel_hops(state, &self.window, &self.config, pv_stretch, &mut budget)?;
            let resampled = resample_channel(state, pitch_factor, false, None, &mut budget)?;
            ch_outputs.push(resampled);
        }

        let out_frames = ch_outputs.first().map_or(0, Vec::len);
        for ch_out in &ch_outputs {
            if ch_out.len() != out_frames {
                return Err(TimePitchError::ShapeMismatch {
                    detail: "channel output frame mismatch in PhaseVocoder".to_string(),
                });
            }
        }

        let out = interleave_canonical_output(&ch_outputs, out_frames, ch_count, &mut budget)?;

        self.channels_state = next_states;
        self.total_in_frames = self.total_in_frames.saturating_add(input_frames as u64);
        self.target_out_frames_f += (input_frames as f64) * self.config.time_ratio;
        self.target_pv_frames_f += (input_frames as f64) * pv_stretch;
        self.total_out_frames = self.total_out_frames.saturating_add(out_frames as u64);

        Ok(out)
    }

    /// Flush remaining buffered audio at end of stream and emit exact remaining
    /// target frames, resetting streaming cursors.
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

        let pitch_factor = self.pitch_factor();
        let pv_stretch = self.config.time_ratio * pitch_factor;
        let target_pv_total = self.target_pv_frames_f.round().max(0.0) as u64;
        let needed_pv_total = target_pv_total.saturating_add((SINC_HALF_TAPS as u64) + 16);

        let ch_count = self.config.channels;
        let frame_size = self.config.frame_size;
        let mut budget = WorkBudget::default_budget();
        let mut next_states = self.channels_state.clone();
        let mut ch_outputs: Vec<Vec<f64>> = Vec::with_capacity(ch_count);

        for state in &mut next_states {
            budget.charge(1)?;
            let remaining_pv = needed_pv_total.saturating_sub(state.pv_out_base);
            if remaining_pv > (MAX_OUTPUT_FRAMES as u64) + 64 {
                return Err(TimePitchError::LimitExceeded {
                    limit: "MAX_OUTPUT_FRAMES",
                    actual: remaining_pv,
                    max: MAX_OUTPUT_FRAMES as u64,
                });
            }
            // Pad input tail with zeros so all remaining PV frames complete.
            while state.pv_out_base.saturating_add(state.pv_out_buf.len() as u64) < needed_pv_total
            {
                budget.charge(1)?;
                let a_nom_global = state.next_a_pos.round().max(0.0) as u64;
                let a_nom_local = a_nom_global.saturating_sub(state.in_base) as usize;
                let min_len = a_nom_local.saturating_add(frame_size);
                if state.in_buf.len() < min_len {
                    let pad = min_len - state.in_buf.len();
                    budget.charge(pad as u64)?;
                    state.in_buf.resize(min_len, 0.0);
                }
                let before = state.pv_out_buf.len();
                run_pv_channel_hops(state, &self.window, &self.config, pv_stretch, &mut budget)?;
                if state.pv_out_buf.len() == before {
                    // Drain final OLA tail.
                    let missing = (needed_pv_total
                        .saturating_sub(state.pv_out_base.saturating_add(state.pv_out_buf.len() as u64)))
                        as usize;
                    let take = missing.min(frame_size);
                    for i in 0..take {
                        budget.charge(1)?;
                        let v = if state.ola_norm[i] > COLA_NORM_FLOOR {
                            state.ola_buf[i] / state.ola_norm[i]
                        } else {
                            state.ola_buf[i]
                        };
                        state.pv_out_buf.push_back(flush_denormal_unchecked(v));
                    }
                    if take < missing {
                        let pad = missing - take;
                        budget.charge(pad as u64)?;
                        state.pv_out_buf.resize(state.pv_out_buf.len() + pad, 0.0);
                    }
                    break;
                }
            }

            let mut out_ch = resample_channel(
                state,
                pitch_factor,
                true,
                Some(remaining_frames),
                &mut budget,
            )?;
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
        self.target_pv_frames_f = 0.0;

        Ok(out)
    }

    /// Single-shot offline Phase Vocoder rendering helper.
    pub fn render_offline(
        config: PhaseVocoderConfig,
        input: &[f64],
    ) -> Result<Vec<f64>, TimePitchError> {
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
        let pitch_factor = 2.0_f64.powf(validated.pitch_semitones / 12.0);
        let _est_pv =
            checked_scaled_frames(input_frames, validated.time_ratio * pitch_factor, MAX_PV_STRETCH)?;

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

/// Execute all complete STFT/ISTFT phase-vocoder hops available in `state.in_buf`.
fn run_pv_channel_hops(
    state: &mut VocoderChannelState,
    window: &[f64],
    config: &PhaseVocoderConfig,
    pv_stretch: f64,
    budget: &mut WorkBudget,
) -> Result<(), TimePitchError> {
    let frame_size = config.frame_size;
    let bins = frame_size / 2 + 1;
    let base_hop = (frame_size / 4).max(1) as f64;
    let (ha_f, hs_f) = if pv_stretch >= 1.0 {
        (base_hop / pv_stretch, base_hop)
    } else {
        (base_hop, base_hop * pv_stretch)
    };

    let mut windowed_f32 = vec![0.0_f32; frame_size];
    let mut mag = vec![0.0_f64; bins];
    let mut phase = vec![0.0_f64; bins];
    let mut synth_phase = vec![0.0_f64; bins];
    let mut is_peak = vec![false; bins];
    let mut nearest_peak = vec![0_usize; bins];
    let mut spec_out_f32 = vec![0.0_f32; bins * 2];

    loop {
        budget.charge(1)?;
        let a_curr = state.next_a_pos.round().max(0.0) as u64;
        if a_curr < state.in_base {
            break;
        }
        let a_local = (a_curr - state.in_base) as usize;
        if a_local.saturating_add(frame_size) > state.in_buf.len() {
            break;
        }

        let s_curr = state.next_s_pos.round().max(0.0) as u64;
        let hs_actual = if !state.initialized {
            0_usize
        } else {
            ((s_curr.saturating_sub(state.prev_s_pos)) as usize).min(frame_size / 2)
        };
        let ha_actual = if !state.initialized {
            0_usize
        } else {
            (a_curr.saturating_sub(state.prev_a_pos)) as usize
        };

        // 1. Apply analysis window and convert to f32 for `dsp_fft::rfft_scalar`.
        for i in 0..frame_size {
            budget.charge(1)?;
            windowed_f32[i] = (state.in_buf[a_local + i] * window[i]) as f32;
        }
        let spectrum = rfft_scalar(&windowed_f32)
            .map_err(|e| TimePitchError::DspBackendError(e.to_string()))?;

        // 2. Polar decomposition + positive spectral flux calculation.
        let mut pos_flux = 0.0_f64;
        let mut total_mag = 0.0_f64;
        for k in 0..bins {
            budget.charge(1)?;
            let re = spectrum[2 * k] as f64;
            let im = spectrum[2 * k + 1] as f64;
            if !re.is_finite() || !im.is_finite() {
                return Err(TimePitchError::NonFiniteOutput);
            }
            let m = re.hypot(im);
            mag[k] = m;
            phase[k] = im.atan2(re);
            total_mag += m;
            if state.initialized && m > state.prev_mag[k] {
                pos_flux += m - state.prev_mag[k];
            }
        }

        // 3. Transient detection & phase advancement / identity phase-locking.
        let is_transient = if !state.initialized {
            state.flux_ema = pos_flux;
            false
        } else {
            let baseline = state.flux_ema.max(1.0e-6);
            let detected = config.transient_reset
                && total_mag > 1.0e-6
                && pos_flux > config.transient_threshold * baseline;
            state.flux_ema = 0.85 * state.flux_ema + 0.15 * pos_flux;
            detected
        };

        if !state.initialized || is_transient {
            for k in 0..bins {
                budget.charge(1)?;
                synth_phase[k] = phase[k];
            }
        } else if config.phase_locking {
            // Identify spectral peaks in O(bins).
            for k in 0..bins {
                budget.charge(1)?;
                let left_ok = k == 0 || mag[k] >= mag[k - 1];
                let right_ok = k + 1 == bins || mag[k] >= mag[k + 1];
                is_peak[k] = left_ok && right_ok;
            }
            // Nearest-peak assignment in two O(bins) sweeps (no nested loops).
            let mut last_peak = 0_usize;
            for k in 0..bins {
                budget.charge(1)?;
                if is_peak[k] {
                    last_peak = k;
                }
                nearest_peak[k] = last_peak;
            }
            let mut next_peak = bins - 1;
            for k in (0..bins).rev() {
                budget.charge(1)?;
                if is_peak[k] {
                    next_peak = k;
                }
                let lp = nearest_peak[k];
                if !is_peak[lp] || (is_peak[next_peak] && next_peak.abs_diff(k) < k.abs_diff(lp)) {
                    nearest_peak[k] = next_peak;
                }
            }
            // Advance phase at peaks only (CWE-369 guard on `ha_actual == 0`).
            let nf = frame_size as f64;
            for k in 0..bins {
                budget.charge(1)?;
                if is_peak[k] {
                    let omega_k = 2.0 * PI * (k as f64) / nf;
                    let inst_freq = if ha_actual > 0 {
                        let ha_f64 = ha_actual as f64;
                        let expected = omega_k * ha_f64;
                        let dphi = wrap_pi(phase[k] - state.prev_phase[k] - expected);
                        omega_k + dphi / ha_f64
                    } else {
                        omega_k
                    };
                    synth_phase[k] =
                        wrap_pi(state.prev_synth_phase[k] + inst_freq * (hs_actual as f64));
                }
            }
            // Identity phase-locking: non-peak bins track their peak's phase offset.
            for k in 0..bins {
                budget.charge(1)?;
                if !is_peak[k] {
                    let p = nearest_peak[k];
                    synth_phase[k] = wrap_pi(synth_phase[p] + (phase[k] - phase[p]));
                }
            }
        } else {
            // Standard non-locked bin-by-bin phase vocoder.
            let nf = frame_size as f64;
            for k in 0..bins {
                budget.charge(1)?;
                let omega_k = 2.0 * PI * (k as f64) / nf;
                let inst_freq = if ha_actual > 0 {
                    let ha_f64 = ha_actual as f64;
                    let expected = omega_k * ha_f64;
                    let dphi = wrap_pi(phase[k] - state.prev_phase[k] - expected);
                    omega_k + dphi / ha_f64
                } else {
                    omega_k
                };
                synth_phase[k] =
                    wrap_pi(state.prev_synth_phase[k] + inst_freq * (hs_actual as f64));
            }
        }

        // 4. Reconstruct complex half-spectrum & run `dsp_fft::irfft_scalar`.
        for k in 0..bins {
            budget.charge(1)?;
            let m = mag[k];
            if k == 0 || (frame_size.is_multiple_of(2) && k + 1 == bins) {
                spec_out_f32[2 * k] = (m * synth_phase[k].cos()) as f32;
                spec_out_f32[2 * k + 1] = 0.0_f32;
            } else {
                spec_out_f32[2 * k] = (m * synth_phase[k].cos()) as f32;
                spec_out_f32[2 * k + 1] = (m * synth_phase[k].sin()) as f32;
            }
        }
        let time_frame = irfft_scalar(&spec_out_f32, frame_size as u32)
            .map_err(|e| TimePitchError::DspBackendError(e.to_string()))?;

        // 5. Synthesis windowing + overlap-add into `ola_buf[hs_actual .. hs_actual + frame_size]`.
        for i in 0..frame_size {
            budget.charge(1)?;
            let s = time_frame[i] as f64;
            if !s.is_finite() {
                return Err(TimePitchError::NonFiniteOutput);
            }
            let w = window[i];
            state.ola_buf[hs_actual + i] += s * w;
            state.ola_norm[hs_actual + i] += w * w;
        }

        // 6. Emit finalized `hs_actual` samples and shift OLA buffer left.
        let projected_pv_len = state.pv_out_buf.len().saturating_add(hs_actual);
        if projected_pv_len > MAX_OUTPUT_FRAMES + 64 {
            return Err(TimePitchError::LimitExceeded {
                limit: "MAX_OUTPUT_FRAMES",
                actual: projected_pv_len as u64,
                max: MAX_OUTPUT_FRAMES as u64,
            });
        }
        for i in 0..hs_actual {
            budget.charge(1)?;
            let v = if state.ola_norm[i] > COLA_NORM_FLOOR {
                state.ola_buf[i] / state.ola_norm[i]
            } else {
                state.ola_buf[i]
            };
            state.pv_out_buf.push_back(flush_denormal_unchecked(v));
        }
        if hs_actual > 0 {
            let total_ola = state.ola_buf.len();
            for i in 0..(total_ola - hs_actual) {
                budget.charge(1)?;
                state.ola_buf[i] = state.ola_buf[i + hs_actual];
                state.ola_norm[i] = state.ola_norm[i + hs_actual];
            }
            for i in (total_ola - hs_actual)..total_ola {
                state.ola_buf[i] = 0.0;
                state.ola_norm[i] = 0.0;
            }
        }

        state.prev_phase.copy_from_slice(&phase);
        state.prev_synth_phase.copy_from_slice(&synth_phase);
        state.prev_mag.copy_from_slice(&mag);
        state.prev_a_pos = a_curr;
        state.prev_s_pos = s_curr;
        state.next_a_pos += ha_f;
        state.next_s_pos += hs_f;
        state.initialized = true;

        // Trim consumed input prefix in O(drop_count) using VecDeque::pop_front.
        let keep_from = state.next_a_pos.floor().max(0.0) as u64;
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
    }

    Ok(())
}

/// Resample `state.pv_out_buf` at step `pitch_factor` using a 16-tap Hann-windowed
/// anti-aliased sinc filter (or 1:1 pass-through when `pitch_factor == 1.0`).
fn resample_channel(
    state: &mut VocoderChannelState,
    pitch_factor: f64,
    is_flush: bool,
    max_emit: Option<usize>,
    budget: &mut WorkBudget,
) -> Result<Vec<f64>, TimePitchError> {
    if (pitch_factor - 1.0).abs() <= 1.0e-12 {
        // Drop any lookbehind samples retained from an earlier pitch != 0 pass so
        // switching pitch != 0 -> pitch == 0 never replays already-emitted audio.
        let target_base = state.resample_pos.round().max(0.0) as u64;
        if target_base > state.pv_out_base {
            let skip = ((target_base - state.pv_out_base) as usize).min(state.pv_out_buf.len());
            if skip > 0 {
                budget.charge(skip as u64)?;
                for _ in 0..skip {
                    state.pv_out_buf.pop_front();
                }
                state.pv_out_base = state.pv_out_base.saturating_add(skip as u64);
            }
        }
        if state.pv_out_base < target_base {
            return Ok(Vec::new());
        }

        let take = match max_emit {
            Some(m) => state.pv_out_buf.len().min(m),
            None => state.pv_out_buf.len(),
        };
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            budget.charge(1)?;
            let s = state.pv_out_buf.pop_front().unwrap_or(0.0);
            out.push(canonicalize_output_sample(s)?);
        }
        state.pv_out_base = state.pv_out_base.saturating_add(take as u64);
        state.resample_pos = state.pv_out_base as f64;
        return Ok(out);
    }

    let fc = (1.0 / pitch_factor).min(1.0);
    let mut out = Vec::new();
    let limit = max_emit.unwrap_or(usize::MAX);

    while out.len() < limit {
        budget.charge(1)?;
        let pos = state.resample_pos;
        let center_global = pos.floor().max(0.0) as u64;
        let frac = pos - (center_global as f64);
        let right_needed = center_global.saturating_add(SINC_HALF_TAPS as u64);
        let avail_end = state.pv_out_base.saturating_add(state.pv_out_buf.len() as u64);

        if right_needed >= avail_end && !is_flush {
            break;
        }

        let mut acc = 0.0_f64;
        let mut weight_sum = 0.0_f64;
        for k in (-SINC_HALF_TAPS + 1)..=SINC_HALF_TAPS {
            budget.charge(1)?;
            let idx_i = (center_global as i128) + (k as i128);
            let sample = if idx_i < (state.pv_out_base as i128) || idx_i >= (avail_end as i128) {
                0.0
            } else {
                state.pv_out_buf[(idx_i - (state.pv_out_base as i128)) as usize]
            };
            let x = (k as f64) - frac;
            let win = if x.abs() >= (SINC_HALF_TAPS as f64) {
                0.0
            } else {
                0.5 * (1.0 + (PI * x / (SINC_HALF_TAPS as f64)).cos())
            };
            let sinc = if x.abs() < 1.0e-12 {
                fc
            } else {
                (PI * fc * x).sin() / (PI * x)
            };
            let w = sinc * win;
            acc += sample * w;
            weight_sum += w;
        }

        let val = if weight_sum.abs() > 1.0e-12 {
            acc / weight_sum
        } else {
            0.0
        };
        out.push(canonicalize_output_sample(val)?);
        state.resample_pos += pitch_factor;

        let keep_from = (state.resample_pos.floor().max(0.0) as u64)
            .saturating_sub(SINC_HALF_TAPS as u64);
        if keep_from > state.pv_out_base {
            let drop_count = ((keep_from - state.pv_out_base) as usize).min(state.pv_out_buf.len());
            if drop_count > 0 {
                budget.charge(drop_count as u64)?;
                for _ in 0..drop_count {
                    state.pv_out_buf.pop_front();
                }
                state.pv_out_base = state.pv_out_base.saturating_add(drop_count as u64);
            }
        }
    }

    Ok(out)
}