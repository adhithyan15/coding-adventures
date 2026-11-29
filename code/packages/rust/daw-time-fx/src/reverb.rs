//! 8-Channel Unitary Hadamard / Householder Feedback Delay Network Reverb (`FdnReverb`).
//!
//! Uses 8 mutually prime (distinct prime) delay lengths scaled by sample rate
//! and room size, per-line RT60 decay gains (`g_i < 1.0`), 1-pole high-frequency
//! damping, unitary 8x8 feedback mixing (`Hadamard` or `Householder`), optional
//! pre-delay, FTZ denormal flushing, and a proved Lyapunov passive energy decay
//! invariant.

use crate::error::{
    convex_mix, finalize_energy_sq, flush_denormal, lowpass_pole, seconds_to_samples_checked,
    validate_block_mutable, validate_channels, validate_nyquist_freq, validate_positive_bounded,
    validate_range, validate_sample_rate, RingDelayLine, StagedDelayView, TimeFxError,
    FDN_CHANNELS, MAX_PRE_DELAY_MS, MAX_ROOM_SIZE, MAX_RT60_SECONDS, MIN_ROOM_SIZE,
    MIN_RT60_SECONDS, SUBNORMAL_THRESHOLD,
};

/// Reference prime delay lengths in samples at `48_000 Hz` (`~23 ms` to `~66 ms`).
const REF_PRIMES_48K: [usize; FDN_CHANNELS] = [1103, 1327, 1559, 1801, 2089, 2411, 2777, 3187];

/// Unitary 8x8 Hadamard normalization factor `1 / sqrt(8)`.
const INV_SQRT_8: f64 = std::f64::consts::FRAC_1_SQRT_2 * 0.5;

/// Unitary 8x8 feedback scattering matrix topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FdnMatrix {
    /// Normalized 8x8 Walsh-Hadamard orthogonal matrix (`H_8 / sqrt(8)`).
    Hadamard,
    /// Normalized 8x8 Householder reflection matrix (`I - 0.25 * 1 * 1^T`).
    Householder,
}

/// Configuration for [`FdnReverb`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FdnReverbConfig {
    /// Unitary 8x8 scattering matrix (`Hadamard` or `Householder`).
    pub matrix: FdnMatrix,
    /// Reverberation decay time (-60 dB) in seconds (`MIN_RT60_SECONDS..=MAX_RT60_SECONDS`).
    pub rt60_seconds: f64,
    /// Room size multiplier scaling the 8 prime delay lengths (`MIN_ROOM_SIZE..=MAX_ROOM_SIZE`).
    pub room_size: f64,
    /// Optional 1-pole high-frequency damping cutoff in Hz (`< 0.495 * sample_rate_hz`).
    pub damping_hz: Option<f64>,
    /// Pre-delay before tank injection in milliseconds (`0.0..=MAX_PRE_DELAY_MS`).
    pub pre_delay_ms: f64,
    /// Dry/wet mix in `[0.0, 1.0]`.
    pub mix: f64,
}

impl Default for FdnReverbConfig {
    fn default() -> Self {
        Self {
            matrix: FdnMatrix::Hadamard,
            rt60_seconds: 1.8,
            room_size: 1.0,
            damping_hz: None,
            pre_delay_ms: 12.0,
            mix: 0.25,
        }
    }
}

/// 8-Channel Unitary Feedback Delay Network Reverb (`DAW06`).
#[derive(Debug, Clone, PartialEq)]
pub struct FdnReverb {
    sample_rate_hz: f64,
    channels: usize,
    config: FdnReverbConfig,
    delay_lengths: [usize; FDN_CHANNELS],
    line_gains: [f64; FDN_CHANNELS],
    damping_alpha: f64,
    pre_delay_samples: f64,
    pre_delay_lines: Vec<RingDelayLine>,
    tank_lines: Vec<RingDelayLine>,
    lp_state: [f64; FDN_CHANNELS],
}

impl FdnReverb {
    /// Creates a new [`FdnReverb`] with 8 mutually prime delay lines.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        config: FdnReverbConfig,
    ) -> Result<Self, TimeFxError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let (damping_hz, pre_delay_cap) = validate_reverb_config(sr, &config)?;

        let delay_lengths = compute_prime_delay_lengths(sr, config.room_size);
        let mut line_gains = [0.0; FDN_CHANNELS];
        let mut tank_lines = Vec::with_capacity(FDN_CHANNELS);
        for i in 0..FDN_CHANNELS {
            let d = delay_lengths[i];
            let exp_arg = -3.0 * (d as f64) / (sr * config.rt60_seconds);
            // Strictly passive and FTZ-clean: g_i == 0.0 or g_i in [SUBNORMAL_THRESHOLD, 0.999_999].
            let g_raw = 10.0_f64.powf(exp_arg).min(0.999_999);
            line_gains[i] = if g_raw < SUBNORMAL_THRESHOLD {
                0.0
            } else {
                g_raw
            };
            tank_lines.push(RingDelayLine::new(d)?);
        }

        let mut pre_delay_lines = Vec::with_capacity(ch);
        for _ in 0..ch {
            pre_delay_lines.push(RingDelayLine::new(pre_delay_cap)?);
        }

        let damping_alpha = lowpass_pole(damping_hz, sr);
        let pre_delay_samples = config.pre_delay_ms * 0.001 * sr;

        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config,
            delay_lengths,
            line_gains,
            damping_alpha,
            pre_delay_samples,
            pre_delay_lines,
            tank_lines,
            lp_state: [0.0; FDN_CHANNELS],
        })
    }

    /// Resets pre-delay lines, all 8 FDN tank lines, and damping filter states to zero.
    pub fn reset(&mut self) {
        for line in &mut self.pre_delay_lines {
            line.reset();
        }
        for line in &mut self.tank_lines {
            line.reset();
        }
        self.lp_state = [0.0; FDN_CHANNELS];
    }

    /// Returns the configured sample rate in Hz.
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the channel count.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Returns the active configuration.
    pub fn config(&self) -> FdnReverbConfig {
        self.config
    }

    /// Returns the 8 mutually prime delay lengths in samples.
    pub fn delay_lengths(&self) -> [usize; FDN_CHANNELS] {
        self.delay_lengths
    }

    /// Returns the 8 per-line RT60 decay gains (`0.0 <= g_i < 1.0`, FTZ-flushed so
    /// `g_i == 0.0 || g_i >= SUBNORMAL_THRESHOLD`).
    pub fn line_gains(&self) -> [f64; FDN_CHANNELS] {
        self.line_gains
    }

    /// Computes the exact tank + damping Lyapunov energy `V[n]` over active delay slots
    /// and 1-pole filter states (proved monotonically non-increasing on zero input),
    /// clamped to `f64::MAX` and FTZ-flushed.
    pub fn tank_energy(&self) -> f64 {
        let lp_weight = if self.damping_alpha < 1.0 {
            self.damping_alpha / (1.0 - self.damping_alpha)
        } else {
            0.0
        };
        let mut total = 0.0;
        for i in 0..FDN_CHANNELS {
            total += self.tank_lines[i].active_energy_sq(self.delay_lengths[i]);
            let lp = self.lp_state[i];
            if lp_weight > 0.0 && lp != 0.0 {
                total += lp_weight * (lp * lp);
            }
        }
        finalize_energy_sq(total)
    }

    /// Processes a multichannel block in-place with strict transactional error atomicity.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), TimeFxError> {
        let frames = validate_block_mutable(channels, self.channels)?;
        if frames == 0 {
            return Ok(());
        }

        let mut pre_views: Vec<StagedDelayView<'_>> = self
            .pre_delay_lines
            .iter()
            .map(|l| l.staged_view(frames))
            .collect();
        let mut tank_views: Vec<StagedDelayView<'_>> = self
            .tank_lines
            .iter()
            .map(|l| l.staged_view(frames))
            .collect();
        let mut next_lp = self.lp_state;
        let mut staged_out = vec![vec![0.0; frames]; self.channels];

        let one_minus_a = 1.0 - self.damping_alpha;
        let a = self.damping_alpha;
        let mix = self.config.mix;

        for f in 0..frames {
            // 1. Pre-delay caller channels and inject orthogonally into the 8 tank channels.
            let mut inject = [0.0_f64; FDN_CHANNELS];
            for (c, pre) in pre_views.iter_mut().enumerate() {
                let dry = channels[c][f];
                let delayed_in = pre.read_fractional(self.pre_delay_samples, Some(dry))?;
                pre.push(dry)?;
                let spread = delayed_in / (self.channels as f64).sqrt();
                for (i, slot) in inject.iter_mut().enumerate() {
                    let sign = if ((i >> (c % 3)) & 1) == 0 { 1.0 } else { -1.0 };
                    *slot += sign * spread * INV_SQRT_8;
                }
            }

            // 2. Read the 8 prime delay lines, apply RT60 gain + 1-pole damping.
            let mut damped = [0.0_f64; FDN_CHANNELS];
            for i in 0..FDN_CHANNELS {
                let x_i = tank_views[i].read_int(self.delay_lengths[i]);
                let w_i = self.line_gains[i] * x_i;
                let y_i = flush_denormal(one_minus_a * w_i + a * next_lp[i])?;
                next_lp[i] = y_i;
                damped[i] = y_i;
            }

            // 3. Apply unitary 8x8 scattering matrix (Hadamard or Householder).
            let scattered = apply_unitary_matrix(self.config.matrix, &damped)?;

            // 4. Push `inject[i] + scattered[i]` back into delay lines.
            for i in 0..FDN_CHANNELS {
                tank_views[i].push(inject[i] + scattered[i])?;
            }

            // 5. Tap decorrelated wet outputs per channel and mix with dry.
            for c in 0..self.channels {
                let dry = channels[c][f];
                let wet = tap_channel_output(&damped, c)?;
                staged_out[c][f] = convex_mix(dry, wet, mix)?;
            }
        }

        let staged_pre: Vec<Vec<f64>> = pre_views.into_iter().map(|v| v.staged).collect();
        let staged_tank: Vec<Vec<f64>> = tank_views.into_iter().map(|v| v.staged).collect();
        for (c, writes) in staged_pre.iter().enumerate() {
            self.pre_delay_lines[c].commit_staged(writes);
            channels[c].copy_from_slice(&staged_out[c]);
        }
        for (i, writes) in staged_tank.iter().enumerate() {
            self.tank_lines[i].commit_staged(writes);
        }
        self.lp_state = next_lp;
        Ok(())
    }
}

/// Validates [`FdnReverbConfig`] and returns `(damping_hz, pre_delay_cap_samples)`.
fn validate_reverb_config(
    sample_rate_hz: f64,
    config: &FdnReverbConfig,
) -> Result<(f64, usize), TimeFxError> {
    validate_positive_bounded(
        "rt60_seconds",
        config.rt60_seconds,
        MIN_RT60_SECONDS,
        MAX_RT60_SECONDS,
    )?;
    validate_range("room_size", config.room_size, MIN_ROOM_SIZE, MAX_ROOM_SIZE)?;
    let damping_hz = match config.damping_hz {
        Some(hz) => validate_nyquist_freq("damping_hz", hz, sample_rate_hz)?,
        None => (0.35 * sample_rate_hz).min(6_000.0),
    };
    validate_range("pre_delay_ms", config.pre_delay_ms, 0.0, MAX_PRE_DELAY_MS)?;
    validate_range("mix", config.mix, 0.0, 1.0)?;

    let pre_cap =
        seconds_to_samples_checked("pre_delay_ms", config.pre_delay_ms * 0.001, sample_rate_hz)?
            .max(2);
    Ok((damping_hz, pre_cap))
}

/// Generates 8 strictly distinct prime delay lengths scaled by sample rate and room size.
fn compute_prime_delay_lengths(sample_rate_hz: f64, room_size: f64) -> [usize; FDN_CHANNELS] {
    let scale = (sample_rate_hz / 48_000.0) * room_size;
    let mut out = [0_usize; FDN_CHANNELS];
    let mut min_next = 2_usize;

    for (i, &ref_p) in REF_PRIMES_48K.iter().enumerate() {
        let scaled = ((ref_p as f64) * scale).round() as usize;
        let candidate = next_prime(scaled.max(min_next));
        out[i] = candidate;
        min_next = candidate + 1;
    }
    out
}

#[inline]
fn next_prime(mut n: usize) -> usize {
    if n <= 2 {
        return 2;
    }
    if n.is_multiple_of(2) {
        n += 1;
    }
    while !is_prime(n) {
        n += 2;
    }
    n
}

#[inline]
fn is_prime(n: usize) -> bool {
    if n < 2 {
        return false;
    }
    if n == 2 || n == 3 {
        return true;
    }
    if n.is_multiple_of(2) || n.is_multiple_of(3) {
        return false;
    }
    let mut d = 5_usize;
    while d * d <= n {
        if n.is_multiple_of(d) || n.is_multiple_of(d + 2) {
            return false;
        }
        d += 6;
    }
    true
}

/// Applies the selected unitary 8x8 scattering matrix with overflow-safe pre-scaling.
fn apply_unitary_matrix(
    matrix: FdnMatrix,
    x: &[f64; FDN_CHANNELS],
) -> Result<[f64; FDN_CHANNELS], TimeFxError> {
    let max_abs = x.iter().fold(0.0_f64, |acc, &v| acc.max(v.abs()));
    let scale = if max_abs > 1.0e290 { 0.125 } else { 1.0 };
    let mut work = [0.0_f64; FDN_CHANNELS];
    for i in 0..FDN_CHANNELS {
        work[i] = x[i] * scale;
    }

    match matrix {
        FdnMatrix::Hadamard => {
            // Fast Walsh-Hadamard Transform (radix-2, 3 stages).
            let mut step = 1_usize;
            while step < FDN_CHANNELS {
                let mut i = 0;
                while i < FDN_CHANNELS {
                    for j in i..(i + step) {
                        let a = work[j];
                        let b = work[j + step];
                        work[j] = a + b;
                        work[j + step] = a - b;
                    }
                    i += step * 2;
                }
                step *= 2;
            }
            for slot in &mut work {
                *slot *= INV_SQRT_8;
            }
        }
        FdnMatrix::Householder => {
            let sum: f64 = work.iter().sum();
            let offset = 0.25 * sum;
            for slot in &mut work {
                *slot -= offset;
            }
        }
    }

    let mut out = [0.0_f64; FDN_CHANNELS];
    for i in 0..FDN_CHANNELS {
        let rescaled = if scale < 1.0 {
            let limit = f64::MAX * scale;
            if work[i] >= limit {
                f64::MAX
            } else if work[i] <= -limit {
                -f64::MAX
            } else {
                work[i] / scale
            }
        } else {
            work[i]
        };
        out[i] = flush_denormal(rescaled)?;
    }
    Ok(out)
}

/// Extracts a balanced, norm-bounded output tap for caller `channel` from the 8 tank lines.
fn tap_channel_output(damped: &[f64; FDN_CHANNELS], channel: usize) -> Result<f64, TimeFxError> {
    let max_abs = damped.iter().fold(0.0_f64, |acc, &v| acc.max(v.abs()));
    let scale = if max_abs > 1.0e290 { 0.125 } else { 1.0 };
    let mut sum = 0.0;
    for (i, &val) in damped.iter().enumerate() {
        let bit_a = ((i >> (channel % 3)) & 1) as i32;
        let bit_b = if channel >= 8 { ((i >> 2) & 1) as i32 } else { 0 };
        let sign = if (bit_a ^ bit_b) == 0 { 1.0 } else { -1.0 };
        sum += sign * (val * scale) * INV_SQRT_8;
    }
    let out = if scale < 1.0 {
        let limit = f64::MAX * scale;
        if sum >= limit {
            f64::MAX
        } else if sum <= -limit {
            -f64::MAX
        } else {
            sum / scale
        }
    } else {
        sum
    };
    flush_denormal(out)
}
