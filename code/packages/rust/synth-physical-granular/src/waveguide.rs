//! Extended Karplus-Strong plucked-string and bidirectional digital waveguide
//! physical models (`SYN03`).
//!
//! Both models provide:
//! - Selectable fractional delay tuning: 1st-order [`FractionalDelayMode::ThiranAllpass`]
//!   (exact sample-by-sample Lyapunov energy passivity) or 4-point centered
//!   [`FractionalDelayMode::LagrangeCubic`] (smooth *meend* pitch glides).
//! - Bridge 1-pole lowpass damping with strict `|g| < 1.0` (`MAX_BRIDGE_GAIN = 0.999_999`)
//!   and proved passive energy decay via `total_energy_sq()`.
//! - Pick-position comb filtering (`pick_position in 0.0..=1.0`).
//! - Continuous pitch-bend / *meend* frequency glides (`set_frequency`,
//!   `set_pitch_bend_semitones`, and per-sample `process_block_with_freq`).
//! - Strict transactional `process_block` atomicity and FTZ (`1e-30`).

use std::f64::consts::TAU;

use crate::error::{
    flush_coeff, flush_denormal, lowpass_pole_from_hz, ms_to_samples_checked, validate_block_frames,
    validate_bridge_gain, validate_nyquist_freq, validate_range, validate_sample_rate,
    validate_slice_finite, RingDelayLine, ScaledSqAccum, SplitMix64, StagedDelayView, SynthError,
    MAX_GLIDE_MS, MAX_PLUCK_AMPLITUDE, MAX_STRING_DELAY_SAMPLES, NYQUIST_GUARD_RATIO,
};

const MAX_SEMITONE_BEND: f64 = 48.0;

/// Fractional delay interpolation/filtering mode for string waveguides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FractionalDelayMode {
    /// 1st-order Thiran allpass filter (`|c| <= 1/3 < 1`), guaranteeing exact
    /// sample-by-sample Lyapunov energy passivity at fixed frequency.
    #[default]
    ThiranAllpass,
    /// 4-point centered cubic Lagrange interpolation, optimized for artifact-free
    /// continuous *meend* / pitch-bend glides across integer delay boundaries.
    LagrangeCubic,
}

/// Configuration for [`KarplusStrongString`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KarplusStrongConfig {
    /// Fundamental pitch in Hertz (`min_frequency_hz <= f < 0.495 * sample_rate_hz`).
    pub frequency_hz: f64,
    /// Optional lower pitch bound for delay-line allocation during pitch bends.
    pub min_frequency_hz: Option<f64>,
    /// Bridge loop damping gain (`|damping_gain| < 1.0`).
    pub damping_gain: f64,
    /// Normalized bridge brightness (`0.0` = dark lowpass, `1.0` = bright/unfiltered).
    pub brightness: f64,
    /// Optional explicit 1-pole bridge lowpass cutoff in Hz (`< 0.495 * sample_rate_hz`).
    pub bridge_cutoff_hz: Option<f64>,
    /// Normalized pluck/pick position (`0.0..=1.0`), shaping comb notches.
    pub pick_position: f64,
    /// Fractional delay tuning mode (`ThiranAllpass` or `LagrangeCubic`).
    pub fractional_mode: FractionalDelayMode,
    /// Default portamento / *meend* glide duration in milliseconds (`0.0..=10_000.0`).
    pub glide_ms: f64,
}

impl Default for KarplusStrongConfig {
    fn default() -> Self {
        Self {
            frequency_hz: 220.0,
            min_frequency_hz: None,
            damping_gain: 0.996,
            brightness: 0.5,
            bridge_cutoff_hz: None,
            pick_position: 0.25,
            fractional_mode: FractionalDelayMode::ThiranAllpass,
            glide_ms: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
struct TuningState {
    active_int_delay: usize,
    frac_delay: f64,
    thiran_c: f64,
    total_delay_samples: f64,
}

fn resolve_min_freq(
    sample_rate_hz: f64,
    initial_freq_hz: f64,
    min_frequency_hz: Option<f64>,
) -> Result<(f64, usize), SynthError> {
    let hard_floor = (sample_rate_hz / (MAX_STRING_DELAY_SAMPLES as f64)).max(1.0e-5);
    let max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz;
    validate_nyquist_freq("frequency_hz", initial_freq_hz, sample_rate_hz, hard_floor)?;

    let min_freq = match min_frequency_hz {
        Some(f) => {
            validate_nyquist_freq("min_frequency_hz", f, sample_rate_hz, hard_floor)?;
            if f > initial_freq_hz {
                return Err(SynthError::OutOfRange {
                    field: "min_frequency_hz",
                    detail: format!("{f} must be <= frequency_hz ({initial_freq_hz})"),
                });
            }
            f
        }
        None => {
            let candidate = 10.0_f64
                .min(initial_freq_hz * 0.5)
                .min(0.25 * sample_rate_hz)
                .max(hard_floor);
            candidate.min(max_hz * 0.99)
        }
    };

    let raw_max = (sample_rate_hz / min_freq).ceil();
    if !raw_max.is_finite() || raw_max > (usize::MAX as f64) {
        return Err(SynthError::CheckedOverflow {
            field: "max_delay_samples",
        });
    }
    let max_delay_samples = (raw_max as usize).max(4);
    if max_delay_samples > MAX_STRING_DELAY_SAMPLES {
        return Err(SynthError::LimitExceeded {
            limit: "MAX_STRING_DELAY_SAMPLES",
            actual: max_delay_samples,
            max: MAX_STRING_DELAY_SAMPLES,
        });
    }
    Ok((min_freq, max_delay_samples))
}

fn resolve_lowpass_pole(
    sample_rate_hz: f64,
    brightness: f64,
    bridge_cutoff_hz: Option<f64>,
) -> Result<f64, SynthError> {
    validate_range("brightness", brightness, 0.0, 1.0)?;
    match bridge_cutoff_hz {
        Some(hz) => {
            let min_hz = (1.0e-6 * sample_rate_hz).max(1.0e-4);
            validate_nyquist_freq("bridge_cutoff_hz", hz, sample_rate_hz, min_hz)?;
            Ok(lowpass_pole_from_hz(hz, sample_rate_hz))
        }
        None => Ok(flush_coeff((1.0 - brightness) * 0.90)),
    }
}

fn compute_ks_tuning(
    sample_rate_hz: f64,
    freq_hz: f64,
    lp_pole: f64,
    max_delay_samples: usize,
) -> TuningState {
    let period = sample_rate_hz / freq_hz;
    let omega = TAU * freq_hz / sample_rate_hz;
    let d_lp = if lp_pole > 0.0 && omega > 1.0e-9 {
        let phase = (lp_pole * omega.sin()).atan2(1.0 - lp_pole * omega.cos());
        (phase / omega).max(0.0)
    } else if lp_pole > 0.0 {
        lp_pole / (1.0 - lp_pole)
    } else {
        0.0
    };
    let d_target = (period - d_lp).clamp(1.5, max_delay_samples as f64);
    let d_int = ((d_target - 0.5).floor() as usize).clamp(1, max_delay_samples);
    let delta = (d_target - (d_int as f64)).clamp(0.5, 1.5);
    let thiran_c = flush_coeff((1.0 - delta) / (1.0 + delta));
    TuningState {
        active_int_delay: d_int,
        frac_delay: d_target,
        thiran_c,
        total_delay_samples: period,
    }
}

fn build_comb_pluck_burst(
    len: usize,
    amplitude: f64,
    pick_position: f64,
    delay_samples: f64,
    seed: u64,
) -> Vec<f64> {
    let n = len.max(2);
    let mut rng = SplitMix64::new(seed);
    let mut raw = Vec::with_capacity(n);
    let mut sum = 0.0;
    for _ in 0..n {
        let v = rng.next_bipolar();
        raw.push(v);
        sum += v;
    }
    let mean = sum / (n as f64);
    for v in &mut raw {
        *v -= mean;
    }

    let pick_delay = ((pick_position * delay_samples).round() as usize).min(n);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let combed = if pick_delay > 0 && pick_delay < n {
            0.5 * (raw[i] - raw[(i + n - pick_delay) % n])
        } else {
            raw[i]
        };
        out.push(flush_coeff(combed * amplitude));
    }
    out
}

/// Extended Karplus-Strong plucked-string physical model (`SYN03`).
#[derive(Debug, Clone)]
pub struct KarplusStrongString {
    sample_rate_hz: f64,
    min_frequency_hz: f64,
    current_freq_hz: f64,
    target_freq_hz: f64,
    glide_ratio: f64,
    glide_remaining: usize,
    damping_gain: f64,
    lp_pole: f64,
    pick_position: f64,
    fractional_mode: FractionalDelayMode,
    delay: RingDelayLine,
    tuning: TuningState,
    ap_state: f64,
    lp_state: f64,
    pick_history: RingDelayLine,
}

impl KarplusStrongString {
    /// Creates a new [`KarplusStrongString`] at `sample_rate_hz`.
    pub fn new(sample_rate_hz: f64, config: KarplusStrongConfig) -> Result<Self, SynthError> {
        validate_sample_rate(sample_rate_hz)?;
        let (min_frequency_hz, max_delay_samples) =
            resolve_min_freq(sample_rate_hz, config.frequency_hz, config.min_frequency_hz)?;
        let damping_gain = validate_bridge_gain("damping_gain", config.damping_gain)?;
        let lp_pole =
            resolve_lowpass_pole(sample_rate_hz, config.brightness, config.bridge_cutoff_hz)?;
        let pick_position = validate_range("pick_position", config.pick_position, 0.0, 1.0)?;
        let _ = ms_to_samples_checked("glide_ms", config.glide_ms, sample_rate_hz, usize::MAX)?;
        if config.glide_ms > MAX_GLIDE_MS {
            return Err(SynthError::OutOfRange {
                field: "glide_ms",
                detail: format!("{} not in [0.0, {MAX_GLIDE_MS}]", config.glide_ms),
            });
        }

        let delay = RingDelayLine::new(max_delay_samples)?;
        let pick_history = RingDelayLine::new(max_delay_samples)?;
        let tuning = compute_ks_tuning(
            sample_rate_hz,
            config.frequency_hz,
            lp_pole,
            max_delay_samples,
        );

        Ok(Self {
            sample_rate_hz,
            min_frequency_hz,
            current_freq_hz: config.frequency_hz,
            target_freq_hz: config.frequency_hz,
            glide_ratio: 1.0,
            glide_remaining: 0,
            damping_gain,
            lp_pole,
            pick_position,
            fractional_mode: config.fractional_mode,
            delay,
            tuning,
            ap_state: 0.0,
            lp_state: 0.0,
            pick_history,
        })
    }

    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    #[inline]
    pub fn frequency_hz(&self) -> f64 {
        self.current_freq_hz
    }

    #[inline]
    pub fn target_frequency_hz(&self) -> f64 {
        self.target_freq_hz
    }

    #[inline]
    pub fn min_frequency_hz(&self) -> f64 {
        self.min_frequency_hz
    }

    #[inline]
    pub fn bridge_gain(&self) -> f64 {
        self.damping_gain
    }

    #[inline]
    pub fn lowpass_pole(&self) -> f64 {
        self.lp_pole
    }

    #[inline]
    pub fn thiran_coeff(&self) -> f64 {
        self.tuning.thiran_c
    }

    /// Resets delay memory and filter states to zero.
    pub fn reset(&mut self) {
        self.delay.reset();
        self.pick_history.reset();
        self.ap_state = 0.0;
        self.lp_state = 0.0;
    }

    /// Sets a new target frequency with optional continuous *meend* glide duration (`glide_ms`).
    pub fn set_frequency(&mut self, freq_hz: f64, glide_ms: f64) -> Result<(), SynthError> {
        validate_nyquist_freq("frequency_hz", freq_hz, self.sample_rate_hz, self.min_frequency_hz)?;
        validate_range("glide_ms", glide_ms, 0.0, MAX_GLIDE_MS)?;
        let glide_samples =
            ms_to_samples_checked("glide_ms", glide_ms, self.sample_rate_hz, usize::MAX)?;
        self.target_freq_hz = freq_hz;
        if glide_samples == 0 {
            self.current_freq_hz = freq_hz;
            self.glide_ratio = 1.0;
            self.glide_remaining = 0;
            self.tuning = compute_ks_tuning(
                self.sample_rate_hz,
                freq_hz,
                self.lp_pole,
                self.delay.max_delay_samples(),
            );
        } else {
            self.glide_ratio = (freq_hz / self.current_freq_hz).powf(1.0 / (glide_samples as f64));
            self.glide_remaining = glide_samples;
        }
        Ok(())
    }

    /// Applies continuous pitch bend in semitones relative to `base_freq_hz`.
    pub fn set_pitch_bend_semitones(
        &mut self,
        base_freq_hz: f64,
        semitones: f64,
        glide_ms: f64,
    ) -> Result<(), SynthError> {
        validate_nyquist_freq(
            "base_freq_hz",
            base_freq_hz,
            self.sample_rate_hz,
            self.min_frequency_hz,
        )?;
        validate_range(
            "semitones",
            semitones,
            -MAX_SEMITONE_BEND,
            MAX_SEMITONE_BEND,
        )?;
        let bent = base_freq_hz * 2.0_f64.powf(semitones / 12.0);
        if !bent.is_finite() {
            return Err(SynthError::NonFiniteOutput);
        }
        self.set_frequency(bent, glide_ms)
    }

    /// Updates the pick-position comb filter (`0.0..=1.0`).
    pub fn set_pick_position(&mut self, pick_position: f64) -> Result<(), SynthError> {
        self.pick_position = validate_range("pick_position", pick_position, 0.0, 1.0)?;
        Ok(())
    }

    /// Updates bridge damping gain (`|damping_gain| < 1.0`).
    pub fn set_damping_gain(&mut self, damping_gain: f64) -> Result<(), SynthError> {
        self.damping_gain = validate_bridge_gain("damping_gain", damping_gain)?;
        Ok(())
    }

    /// Plucks the string with a deterministic `SplitMix64` burst shaped by the pick-position comb.
    pub fn pluck(&mut self, amplitude: f64, seed: u64) -> Result<(), SynthError> {
        validate_range(
            "amplitude",
            amplitude,
            -MAX_PLUCK_AMPLITUDE,
            MAX_PLUCK_AMPLITUDE,
        )?;
        let burst = build_comb_pluck_burst(
            self.tuning.active_int_delay,
            amplitude,
            self.pick_position,
            self.tuning.total_delay_samples,
            seed,
        );
        self.ap_state = 0.0;
        self.lp_state = 0.0;
        for sample in burst {
            self.delay.push(sample);
        }
        Ok(())
    }

    /// Injects an external excitation slice through the pick-position comb filter.
    pub fn pluck_with_excitation(&mut self, excitation: &[f64]) -> Result<(), SynthError> {
        validate_block_frames(excitation.len())?;
        validate_slice_finite("excitation", excitation)?;
        let mut staged = self.clone();
        let pick_delay = ((staged.pick_position * staged.tuning.total_delay_samples).round()
            as usize)
            .min(staged.delay.max_delay_samples());
        for &raw in excitation {
            let x = flush_denormal(raw)?;
            staged.pick_history.push(x);
            let combed = if pick_delay > 0 {
                0.5 * x - 0.5 * staged.pick_history.read_int(pick_delay + 1)
            } else {
                x
            };
            let prev = staged.delay.read_int(1);
            staged.delay.push(flush_denormal(prev + combed)?);
        }
        *self = staged;
        Ok(())
    }

    /// Renders `output.len()` frames, optionally injecting `excitation` through the
    /// pick-position comb filter. Strictly transactional on error.
    pub fn process_block(
        &mut self,
        excitation: Option<&[f64]>,
        output: &mut [f64],
    ) -> Result<(), SynthError> {
        let frames = validate_block_frames(output.len())?;
        if let Some(exc) = excitation {
            if exc.len() != frames {
                return Err(SynthError::ShapeMismatch {
                    detail: format!("excitation len {} != output len {frames}", exc.len()),
                });
            }
            validate_slice_finite("excitation", exc)?;
        }
        if frames == 0 {
            return Ok(());
        }

        self.process_staged(excitation, None, output)
    }

    /// Renders `output.len()` frames with a per-sample frequency curve (`*meend*` / pitch bend).
    /// Strictly transactional on error.
    pub fn process_block_with_freq(
        &mut self,
        freq_hz_curve: &[f64],
        excitation: Option<&[f64]>,
        output: &mut [f64],
    ) -> Result<(), SynthError> {
        let frames = validate_block_frames(output.len())?;
        if freq_hz_curve.len() != frames {
            return Err(SynthError::ShapeMismatch {
                detail: format!(
                    "freq_hz_curve len {} != output len {frames}",
                    freq_hz_curve.len()
                ),
            });
        }
        for &f in freq_hz_curve {
            validate_nyquist_freq("freq_hz_curve", f, self.sample_rate_hz, self.min_frequency_hz)?;
        }
        if let Some(exc) = excitation {
            if exc.len() != frames {
                return Err(SynthError::ShapeMismatch {
                    detail: format!("excitation len {} != output len {frames}", exc.len()),
                });
            }
            validate_slice_finite("excitation", exc)?;
        }
        if frames == 0 {
            return Ok(());
        }

        self.process_staged(excitation, Some(freq_hz_curve), output)
    }

    fn process_staged(
        &mut self,
        excitation: Option<&[f64]>,
        freq_curve: Option<&[f64]>,
        output: &mut [f64],
    ) -> Result<(), SynthError> {
        let frames = output.len();
        let mut out_staged = Vec::with_capacity(frames);
        let mut delay_view = StagedDelayView::new(&self.delay, frames);
        let mut pick_view = StagedDelayView::new(&self.pick_history, frames);

        let mut ap_state = self.ap_state;
        let mut lp_state = self.lp_state;
        let mut current_freq_hz = self.current_freq_hz;
        let mut target_freq_hz = self.target_freq_hz;
        let mut glide_remaining = self.glide_remaining;
        let mut tuning = self.tuning.clone();
        let max_d = self.delay.max_delay_samples();

        for i in 0..frames {
            if let Some(curve) = freq_curve {
                current_freq_hz = curve[i];
                target_freq_hz = curve[i];
                glide_remaining = 0;
                tuning = compute_ks_tuning(self.sample_rate_hz, current_freq_hz, self.lp_pole, max_d);
            } else if glide_remaining > 0 {
                glide_remaining -= 1;
                current_freq_hz = if glide_remaining == 0 {
                    target_freq_hz
                } else {
                    (current_freq_hz * self.glide_ratio)
                        .clamp(self.min_frequency_hz, NYQUIST_GUARD_RATIO * self.sample_rate_hz)
                };
                tuning = compute_ks_tuning(self.sample_rate_hz, current_freq_hz, self.lp_pole, max_d);
            }

            let exc_combed = match excitation {
                Some(exc) => {
                    let raw_exc = flush_denormal(exc[i])?;
                    pick_view.push(raw_exc)?;
                    let pick_d = ((self.pick_position * tuning.total_delay_samples).round()
                        as usize)
                        .min(max_d);
                    if pick_d > 0 {
                        flush_denormal(0.5 * raw_exc - 0.5 * pick_view.read_int(pick_d + 1))?
                    } else {
                        raw_exc
                    }
                }
                None => 0.0,
            };

            let y_ap = match self.fractional_mode {
                FractionalDelayMode::ThiranAllpass => {
                    let x_d = delay_view.read_int(tuning.active_int_delay);
                    let w = flush_denormal(x_d - tuning.thiran_c * ap_state)?;
                    let y = flush_denormal(tuning.thiran_c * w + ap_state)?;
                    ap_state = w;
                    y
                }
                FractionalDelayMode::LagrangeCubic => {
                    delay_view.read_lagrange_cubic(tuning.frac_delay)?
                }
            };

            let lp_next = if self.lp_pole > 0.0 {
                flush_denormal((1.0 - self.lp_pole) * y_ap + self.lp_pole * lp_state)?
            } else {
                y_ap
            };
            lp_state = lp_next;

            let fb = flush_denormal(self.damping_gain * lp_next)?;
            let next_in = flush_denormal(fb + exc_combed)?;
            delay_view.push(next_in)?;
            out_staged.push(y_ap);
        }

        // Commit only after all frames succeed.
        let staged_delay = delay_view.into_staged();
        let staged_pick = pick_view.into_staged();
        self.delay.commit(staged_delay);
        self.pick_history.commit(staged_pick);
        self.ap_state = ap_state;
        self.lp_state = lp_state;
        self.current_freq_hz = current_freq_hz;
        self.target_freq_hz = target_freq_hz;
        self.glide_remaining = glide_remaining;
        if glide_remaining == 0 {
            self.glide_ratio = 1.0;
        }
        self.tuning = tuning;
        output.copy_from_slice(&out_staged);
        Ok(())
    }

    /// Returns the total Lyapunov energy squared stored in the active delay window,
    /// Thiran allpass state, and bridge lowpass state.
    ///
    /// At fixed frequency with zero external excitation and `FractionalDelayMode::ThiranAllpass`,
    /// `total_energy_sq()` is provably non-increasing on every single sample.
    pub fn total_energy_sq(&self) -> f64 {
        let mut acc = ScaledSqAccum::default();
        let active_window = match self.fractional_mode {
            FractionalDelayMode::ThiranAllpass => self.tuning.active_int_delay,
            FractionalDelayMode::LagrangeCubic => {
                (self.tuning.frac_delay.floor() as usize) + 2
            }
        };
        self.delay.accumulate_energy(active_window, &mut acc);
        if self.fractional_mode == FractionalDelayMode::ThiranAllpass {
            let w_ap = 1.0 - self.tuning.thiran_c * self.tuning.thiran_c;
            acc.add_weighted_sq(w_ap, self.ap_state);
        }
        if self.lp_pole > 0.0 {
            let w_lp = self.lp_pole / (1.0 - self.lp_pole);
            acc.add_weighted_sq(w_lp, self.lp_state);
        }
        acc.finish()
    }
}

/// Configuration for [`BidirectionalWaveguide`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BidirectionalWaveguideConfig {
    /// Fundamental pitch in Hertz (`min_frequency_hz <= f < 0.495 * sample_rate_hz`).
    pub frequency_hz: f64,
    /// Optional lower pitch bound for delay-line allocation during pitch bends.
    pub min_frequency_hz: Option<f64>,
    /// Bridge reflection damping gain (`|bridge_damping_gain| < 1.0`).
    pub bridge_damping_gain: f64,
    /// Nut reflection gain (`|nut_reflection_gain| <= 1.0`, default `-1.0` rigid clamp).
    pub nut_reflection_gain: f64,
    /// Normalized bridge brightness (`0.0..=1.0`).
    pub brightness: f64,
    /// Optional explicit 1-pole bridge lowpass cutoff in Hz (`< 0.495 * sample_rate_hz`).
    pub bridge_cutoff_hz: Option<f64>,
    /// Normalized pluck/excitation position along the waveguide (`0.0..=1.0`).
    pub pick_position: f64,
    /// Normalized pickup observation position along the waveguide (`0.0..=1.0`).
    pub pickup_position: f64,
    /// Fractional delay tuning mode (`ThiranAllpass` or `LagrangeCubic`).
    pub fractional_mode: FractionalDelayMode,
    /// Default portamento / *meend* glide duration in milliseconds (`0.0..=10_000.0`).
    pub glide_ms: f64,
}

impl Default for BidirectionalWaveguideConfig {
    fn default() -> Self {
        Self {
            frequency_hz: 220.0,
            min_frequency_hz: None,
            bridge_damping_gain: 0.995,
            nut_reflection_gain: -1.0,
            brightness: 0.6,
            bridge_cutoff_hz: None,
            pick_position: 0.25,
            pickup_position: 0.15,
            fractional_mode: FractionalDelayMode::ThiranAllpass,
            glide_ms: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
struct BiTuningState {
    right_int: usize,
    left_int: usize,
    left_frac: f64,
    d_target: f64,
    thiran_c: f64,
    total_delay_samples: f64,
}

fn compute_bi_tuning(
    sample_rate_hz: f64,
    freq_hz: f64,
    lp_pole: f64,
    max_half_delay: usize,
) -> BiTuningState {
    let period = sample_rate_hz / freq_hz;
    let omega = TAU * freq_hz / sample_rate_hz;
    let d_lp = if lp_pole > 0.0 && omega > 1.0e-9 {
        let phase = (lp_pole * omega.sin()).atan2(1.0 - lp_pole * omega.cos());
        (phase / omega).max(0.0)
    } else if lp_pole > 0.0 {
        lp_pole / (1.0 - lp_pole)
    } else {
        0.0
    };
    let d_target = (period - d_lp).clamp(1.5, (max_half_delay * 2) as f64);
    let right_int = ((d_target * 0.5).floor() as usize).clamp(1, max_half_delay);
    let left_total = (d_target - (right_int as f64)).clamp(0.5, max_half_delay as f64);
    let left_int = if left_total >= 1.5 {
        ((left_total - 0.5).floor() as usize).min(max_half_delay)
    } else {
        0
    };
    let delta = (left_total - (left_int as f64)).clamp(0.5, 1.5);
    let thiran_c = flush_coeff((1.0 - delta) / (1.0 + delta));
    BiTuningState {
        right_int,
        left_int,
        left_frac: left_total,
        d_target,
        thiran_c,
        total_delay_samples: period,
    }
}

/// Bidirectional digital waveguide modeling coupled right-going and left-going
/// traveling waves with nut/bridge reflections (`SYN03`).
#[derive(Debug, Clone)]
pub struct BidirectionalWaveguide {
    sample_rate_hz: f64,
    min_frequency_hz: f64,
    current_freq_hz: f64,
    target_freq_hz: f64,
    glide_ratio: f64,
    glide_remaining: usize,
    bridge_damping_gain: f64,
    nut_reflection_gain: f64,
    lp_pole: f64,
    pick_position: f64,
    pickup_position: f64,
    fractional_mode: FractionalDelayMode,
    right_line: RingDelayLine,
    left_line: RingDelayLine,
    pick_history: RingDelayLine,
    tuning: BiTuningState,
    ap_state: f64,
    lp_state: f64,
}

impl BidirectionalWaveguide {
    /// Creates a new [`BidirectionalWaveguide`] at `sample_rate_hz`.
    pub fn new(
        sample_rate_hz: f64,
        config: BidirectionalWaveguideConfig,
    ) -> Result<Self, SynthError> {
        validate_sample_rate(sample_rate_hz)?;
        let (min_frequency_hz, max_total_delay) =
            resolve_min_freq(sample_rate_hz, config.frequency_hz, config.min_frequency_hz)?;
        let bridge_damping_gain =
            validate_bridge_gain("bridge_damping_gain", config.bridge_damping_gain)?;
        let nut_reflection_gain =
            flush_coeff(validate_range("nut_reflection_gain", config.nut_reflection_gain, -1.0, 1.0)?);
        let lp_pole =
            resolve_lowpass_pole(sample_rate_hz, config.brightness, config.bridge_cutoff_hz)?;
        let pick_position = validate_range("pick_position", config.pick_position, 0.0, 1.0)?;
        let pickup_position =
            validate_range("pickup_position", config.pickup_position, 0.0, 1.0)?;
        let _ = ms_to_samples_checked("glide_ms", config.glide_ms, sample_rate_hz, usize::MAX)?;
        if config.glide_ms > MAX_GLIDE_MS {
            return Err(SynthError::OutOfRange {
                field: "glide_ms",
                detail: format!("{} not in [0.0, {MAX_GLIDE_MS}]", config.glide_ms),
            });
        }

        let max_half_delay = max_total_delay.div_ceil(2).max(4);
        let right_line = RingDelayLine::new(max_half_delay)?;
        let left_line = RingDelayLine::new(max_half_delay)?;
        let pick_history = RingDelayLine::new(max_total_delay)?;
        let tuning = compute_bi_tuning(
            sample_rate_hz,
            config.frequency_hz,
            lp_pole,
            max_half_delay,
        );

        Ok(Self {
            sample_rate_hz,
            min_frequency_hz,
            current_freq_hz: config.frequency_hz,
            target_freq_hz: config.frequency_hz,
            glide_ratio: 1.0,
            glide_remaining: 0,
            bridge_damping_gain,
            nut_reflection_gain,
            lp_pole,
            pick_position,
            pickup_position,
            fractional_mode: config.fractional_mode,
            right_line,
            left_line,
            pick_history,
            tuning,
            ap_state: 0.0,
            lp_state: 0.0,
        })
    }

    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    #[inline]
    pub fn frequency_hz(&self) -> f64 {
        self.current_freq_hz
    }

    #[inline]
    pub fn target_frequency_hz(&self) -> f64 {
        self.target_freq_hz
    }

    #[inline]
    pub fn bridge_gain(&self) -> f64 {
        self.bridge_damping_gain
    }

    #[inline]
    pub fn nut_reflection_gain(&self) -> f64 {
        self.nut_reflection_gain
    }

    #[inline]
    pub fn lowpass_pole(&self) -> f64 {
        self.lp_pole
    }

    #[inline]
    pub fn thiran_coeff(&self) -> f64 {
        self.tuning.thiran_c
    }

    /// Resets both traveling-wave delay lines and filter states to zero.
    pub fn reset(&mut self) {
        self.right_line.reset();
        self.left_line.reset();
        self.pick_history.reset();
        self.ap_state = 0.0;
        self.lp_state = 0.0;
    }

    /// Sets a new target frequency with optional continuous *meend* glide duration (`glide_ms`).
    pub fn set_frequency(&mut self, freq_hz: f64, glide_ms: f64) -> Result<(), SynthError> {
        validate_nyquist_freq("frequency_hz", freq_hz, self.sample_rate_hz, self.min_frequency_hz)?;
        validate_range("glide_ms", glide_ms, 0.0, MAX_GLIDE_MS)?;
        let glide_samples =
            ms_to_samples_checked("glide_ms", glide_ms, self.sample_rate_hz, usize::MAX)?;
        self.target_freq_hz = freq_hz;
        if glide_samples == 0 {
            self.current_freq_hz = freq_hz;
            self.glide_ratio = 1.0;
            self.glide_remaining = 0;
            self.tuning = compute_bi_tuning(
                self.sample_rate_hz,
                freq_hz,
                self.lp_pole,
                self.right_line.max_delay_samples(),
            );
        } else {
            self.glide_ratio = (freq_hz / self.current_freq_hz).powf(1.0 / (glide_samples as f64));
            self.glide_remaining = glide_samples;
        }
        Ok(())
    }

    /// Applies continuous pitch bend in semitones relative to `base_freq_hz`.
    pub fn set_pitch_bend_semitones(
        &mut self,
        base_freq_hz: f64,
        semitones: f64,
        glide_ms: f64,
    ) -> Result<(), SynthError> {
        validate_nyquist_freq(
            "base_freq_hz",
            base_freq_hz,
            self.sample_rate_hz,
            self.min_frequency_hz,
        )?;
        validate_range(
            "semitones",
            semitones,
            -MAX_SEMITONE_BEND,
            MAX_SEMITONE_BEND,
        )?;
        let bent = base_freq_hz * 2.0_f64.powf(semitones / 12.0);
        if !bent.is_finite() {
            return Err(SynthError::NonFiniteOutput);
        }
        self.set_frequency(bent, glide_ms)
    }

    /// Plucks the waveguide with a pick-position-shaped traveling-wave excitation.
    pub fn pluck(&mut self, amplitude: f64, seed: u64) -> Result<(), SynthError> {
        validate_range(
            "amplitude",
            amplitude,
            -MAX_PLUCK_AMPLITUDE,
            MAX_PLUCK_AMPLITUDE,
        )?;
        let r_len = self.tuning.right_int.max(1);
        let l_len = self.tuning.left_int;
        let total_len = (r_len + l_len).max(2);
        let burst = build_comb_pluck_burst(
            total_len,
            0.5 * amplitude,
            self.pick_position,
            self.tuning.total_delay_samples,
            seed,
        );
        self.ap_state = 0.0;
        self.lp_state = 0.0;
        self.right_line.reset();
        self.left_line.reset();
        for &s in &burst[..r_len] {
            self.right_line.push(s);
        }
        if l_len > 0 {
            for &s in &burst[r_len..r_len + l_len] {
                self.left_line.push(-s);
            }
        }
        Ok(())
    }

    /// Renders `output.len()` frames, optionally injecting `excitation`.
    /// Strictly transactional on error.
    pub fn process_block(
        &mut self,
        excitation: Option<&[f64]>,
        output: &mut [f64],
    ) -> Result<(), SynthError> {
        let frames = validate_block_frames(output.len())?;
        if let Some(exc) = excitation {
            if exc.len() != frames {
                return Err(SynthError::ShapeMismatch {
                    detail: format!("excitation len {} != output len {frames}", exc.len()),
                });
            }
            validate_slice_finite("excitation", exc)?;
        }
        if frames == 0 {
            return Ok(());
        }
        self.process_staged(excitation, None, output)
    }

    /// Renders `output.len()` frames with a per-sample frequency curve (`*meend*` / pitch bend).
    /// Strictly transactional on error.
    pub fn process_block_with_freq(
        &mut self,
        freq_hz_curve: &[f64],
        excitation: Option<&[f64]>,
        output: &mut [f64],
    ) -> Result<(), SynthError> {
        let frames = validate_block_frames(output.len())?;
        if freq_hz_curve.len() != frames {
            return Err(SynthError::ShapeMismatch {
                detail: format!(
                    "freq_hz_curve len {} != output len {frames}",
                    freq_hz_curve.len()
                ),
            });
        }
        for &f in freq_hz_curve {
            validate_nyquist_freq("freq_hz_curve", f, self.sample_rate_hz, self.min_frequency_hz)?;
        }
        if let Some(exc) = excitation {
            if exc.len() != frames {
                return Err(SynthError::ShapeMismatch {
                    detail: format!("excitation len {} != output len {frames}", exc.len()),
                });
            }
            validate_slice_finite("excitation", exc)?;
        }
        if frames == 0 {
            return Ok(());
        }
        self.process_staged(excitation, Some(freq_hz_curve), output)
    }

    fn process_staged(
        &mut self,
        excitation: Option<&[f64]>,
        freq_curve: Option<&[f64]>,
        output: &mut [f64],
    ) -> Result<(), SynthError> {
        let frames = output.len();
        let mut out_staged = Vec::with_capacity(frames);
        let mut right_view = StagedDelayView::new(&self.right_line, frames);
        let mut left_view = StagedDelayView::new(&self.left_line, frames);
        let mut pick_view = StagedDelayView::new(&self.pick_history, frames);

        let mut ap_state = self.ap_state;
        let mut lp_state = self.lp_state;
        let mut current_freq_hz = self.current_freq_hz;
        let mut target_freq_hz = self.target_freq_hz;
        let mut glide_remaining = self.glide_remaining;
        let mut tuning = self.tuning.clone();
        let max_half = self.right_line.max_delay_samples();
        let max_pick = self.pick_history.max_delay_samples();

        for i in 0..frames {
            if let Some(curve) = freq_curve {
                current_freq_hz = curve[i];
                target_freq_hz = curve[i];
                glide_remaining = 0;
                tuning = compute_bi_tuning(self.sample_rate_hz, current_freq_hz, self.lp_pole, max_half);
            } else if glide_remaining > 0 {
                glide_remaining -= 1;
                current_freq_hz = if glide_remaining == 0 {
                    target_freq_hz
                } else {
                    (current_freq_hz * self.glide_ratio)
                        .clamp(self.min_frequency_hz, NYQUIST_GUARD_RATIO * self.sample_rate_hz)
                };
                tuning = compute_bi_tuning(self.sample_rate_hz, current_freq_hz, self.lp_pole, max_half);
            }

            let exc = match excitation {
                Some(e) => {
                    let raw_exc = flush_denormal(e[i])?;
                    pick_view.push(raw_exc)?;
                    let pick_d = ((self.pick_position * tuning.total_delay_samples).round()
                        as usize)
                        .min(max_pick);
                    if pick_d > 0 {
                        flush_denormal(0.5 * raw_exc - 0.5 * pick_view.read_int(pick_d + 1))?
                    } else {
                        raw_exc
                    }
                }
                None => 0.0,
            };

            let x_r = right_view.read_int(tuning.right_int);
            let y_ap = match self.fractional_mode {
                FractionalDelayMode::ThiranAllpass => {
                    let w = flush_denormal(x_r - tuning.thiran_c * ap_state)?;
                    let y = flush_denormal(tuning.thiran_c * w + ap_state)?;
                    ap_state = w;
                    y
                }
                FractionalDelayMode::LagrangeCubic => {
                    if tuning.left_int >= 1 {
                        x_r
                    } else {
                        right_view.read_lagrange_cubic(tuning.d_target)?
                    }
                }
            };

            let lp_next = if self.lp_pole > 0.0 {
                flush_denormal((1.0 - self.lp_pole) * y_ap + self.lp_pole * lp_state)?
            } else {
                y_ap
            };
            lp_state = lp_next;

            let bridge_reflected = flush_denormal(-self.bridge_damping_gain * lp_next)?;

            let x_l = if tuning.left_int > 0 {
                match self.fractional_mode {
                    FractionalDelayMode::ThiranAllpass => left_view.read_int(tuning.left_int),
                    FractionalDelayMode::LagrangeCubic => {
                        left_view.read_lagrange_cubic(tuning.left_frac)?
                    }
                }
            } else {
                bridge_reflected
            };

            let nut_reflected = flush_denormal(self.nut_reflection_gain * x_l)?;
            let right_in = flush_denormal(nut_reflected + 0.5 * exc)?;
            let left_in = flush_denormal(bridge_reflected + 0.5 * exc)?;

            let pickup_r_tap = ((self.pickup_position * (tuning.right_int as f64)).round()
                as usize)
                .clamp(1, tuning.right_int);
            let pickup_r = right_view.read_int(pickup_r_tap);
            let pickup_l = if tuning.left_int > 0 {
                let l_tap = (((1.0 - self.pickup_position) * (tuning.left_int as f64)).round()
                    as usize)
                    .clamp(1, tuning.left_int);
                left_view.read_int(l_tap)
            } else {
                bridge_reflected
            };
            let out_sample = flush_denormal(pickup_r + pickup_l)?;

            right_view.push(right_in)?;
            if tuning.left_int > 0 {
                left_view.push(left_in)?;
            } else {
                left_view.push(0.0)?;
            }
            out_staged.push(out_sample);
        }

        let staged_right = right_view.into_staged();
        let staged_left = left_view.into_staged();
        let staged_pick = pick_view.into_staged();
        self.right_line.commit(staged_right);
        self.left_line.commit(staged_left);
        self.pick_history.commit(staged_pick);
        self.ap_state = ap_state;
        self.lp_state = lp_state;
        self.current_freq_hz = current_freq_hz;
        self.target_freq_hz = target_freq_hz;
        self.glide_remaining = glide_remaining;
        if glide_remaining == 0 {
            self.glide_ratio = 1.0;
        }
        self.tuning = tuning;
        output.copy_from_slice(&out_staged);
        Ok(())
    }

    /// Returns the total Lyapunov energy squared stored across both waveguides,
    /// the Thiran allpass state, and the bridge lowpass state.
    pub fn total_energy_sq(&self) -> f64 {
        let mut acc = ScaledSqAccum::default();
        let right_window = match self.fractional_mode {
            FractionalDelayMode::ThiranAllpass => self.tuning.right_int,
            FractionalDelayMode::LagrangeCubic => {
                if self.tuning.left_int > 0 {
                    self.tuning.right_int
                } else {
                    (self.tuning.d_target.floor() as usize) + 2
                }
            }
        };
        self.right_line.accumulate_energy(right_window, &mut acc);
        let left_window = match self.fractional_mode {
            FractionalDelayMode::ThiranAllpass => self.tuning.left_int,
            FractionalDelayMode::LagrangeCubic => {
                if self.tuning.left_int > 0 {
                    (self.tuning.left_frac.floor() as usize) + 2
                } else {
                    0
                }
            }
        };
        if left_window > 0 {
            self.left_line.accumulate_energy(left_window, &mut acc);
        }
        if self.fractional_mode == FractionalDelayMode::ThiranAllpass {
            let w_ap = 1.0 - self.tuning.thiran_c * self.tuning.thiran_c;
            acc.add_weighted_sq(w_ap, self.ap_state);
        }
        if self.lp_pole > 0.0 {
            let w_lp = self.lp_pole / (1.0 - self.lp_pole);
            acc.add_weighted_sq(w_lp, self.lp_state);
        }
        acc.finish()
    }
}
