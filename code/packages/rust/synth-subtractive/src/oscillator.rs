//! Band-limited PolyBLEP / PolyBLAMP oscillators with PWM, deterministic
//! `SplitMix64` white noise, and stereo unison stacking (`MAX_UNISON = 8`).
//!
//! # Band-Limiting Strategy
//!
//! Naive geometric waveforms (`Saw`, `Square`, `Triangle`, `SubOsc`) contain
//! step or slope discontinuities whose harmonics fold back as aliasing above
//! Nyquist. Here:
//!
//! - **PolyBLEP** (Polynomial Band-Limited Step) smooths jump discontinuities
//!   over a two-sample window `[0, dt) U (1 - dt, 1)` on `Saw`, `Square` (both
//!   edges for PWM), and `SubOsc` (half-rate square).
//! - **PolyBLAMP** (Polynomial Band-Limited Ramp) smooths slope corners at
//!   `phase = 0.25` and `0.75` on `Triangle` with zero DC drift or phase lag.
//! - **`Sine`** evaluates `sin(2 * pi * phase)` directly.
//! - **`Noise`** samples a deterministic `SplitMix64` PRNG per voice.

use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

use crate::error::{
    flush_coeff, flush_denormal, validate_block_frames, validate_osc_frequency, validate_range,
    validate_sample_rate, validate_unison, validate_unit, SplitMix64, SynthError, MAX_DETUNE_CENTS,
    MAX_DUTY_CYCLE, MAX_UNISON, MIN_DUTY_CYCLE, MIN_OSC_FREQ_HZ, OSC_NYQUIST_RATIO,
};

/// Oscillator waveform selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OscWaveform {
    /// Band-limited PolyBLEP sawtooth wave (`-1.0..=1.0`).
    Saw,
    /// Band-limited PolyBLEP pulse/square wave with PWM duty cycle (`0.05..=0.95`).
    Square,
    /// Band-limited PolyBLAMP triangle wave (`-1.0..=1.0`).
    Triangle,
    /// Pure sinusoidal wave (`-1.0..=1.0`).
    Sine,
    /// Sub-octave (`0.5 * freq_hz`) band-limited PolyBLEP 50% square wave.
    SubOsc,
    /// Deterministic `SplitMix64` uniform white noise (`[-1.0, 1.0)`).
    Noise,
}

/// Configuration for [`PolyBlepOscillator`].
#[derive(Debug, Clone, PartialEq)]
pub struct PolyBlepOscConfig {
    /// Selected oscillator waveform.
    pub waveform: OscWaveform,
    /// Fundamental frequency in Hertz (`[MIN_OSC_FREQ_HZ, 0.495 * sr]`).
    pub freq_hz: f64,
    /// Pulse-width modulation duty cycle for [`OscWaveform::Square`] (`0.05..=0.95`).
    pub duty_cycle: f64,
    /// Number of stacked unison voices (`1..=MAX_UNISON`).
    pub unison_voices: usize,
    /// Total unison detune spread in cents (`0.0..=1200.0`).
    pub detune_cents: f64,
    /// Stereo panning width across unison voices (`0.0..=1.0`).
    pub stereo_spread: f64,
    /// Deterministic PRNG seed used by [`OscWaveform::Noise`].
    pub seed: u64,
}

impl Default for PolyBlepOscConfig {
    fn default() -> Self {
        Self {
            waveform: OscWaveform::Saw,
            freq_hz: 440.0,
            duty_cycle: 0.5,
            unison_voices: 1,
            detune_cents: 0.0,
            stereo_spread: 0.5,
            seed: 0x504F_4C59_424C_4550,
        }
    }
}

/// Evaluates the 2-sample PolyBLEP residual at normalized phase `t in [0, 1)`
/// and phase increment `dt = freq / sr`.
#[inline]
pub(crate) fn poly_blep(t: f64, dt: f64) -> f64 {
    if dt <= 0.0 || dt >= 0.5 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// Evaluates the 2-sample PolyBLAMP residual at normalized corner distance `t in [0, 1)`
/// and phase increment `dt = freq / sr`.
#[inline]
pub(crate) fn poly_blamp(t: f64, dt: f64) -> f64 {
    if dt <= 0.0 || dt >= 0.5 {
        return 0.0;
    }
    if t < dt {
        let x = 1.0 - (t / dt);
        (dt / 6.0) * x * x * x
    } else if t > 1.0 - dt {
        let x = 1.0 - ((1.0 - t) / dt);
        (dt / 6.0) * x * x * x
    } else {
        0.0
    }
}

/// Evaluates a single-voice waveform sample at `(phase, sub_phase)` and phase increment `dt`.
#[inline]
fn eval_waveform(
    waveform: OscWaveform,
    phase: f64,
    sub_phase: f64,
    dt: f64,
    duty_cycle: f64,
    rng: &mut SplitMix64,
) -> f64 {
    match waveform {
        OscWaveform::Saw => (2.0 * phase - 1.0) - poly_blep(phase, dt),
        OscWaveform::Square => {
            let naive = if phase < duty_cycle { 1.0 } else { -1.0 };
            let falling_phase = if phase >= duty_cycle {
                phase - duty_cycle
            } else {
                phase + 1.0 - duty_cycle
            };
            naive + poly_blep(phase, dt) - poly_blep(falling_phase, dt)
        }
        OscWaveform::Triangle => {
            let naive = if phase < 0.25 {
                4.0 * phase
            } else if phase < 0.75 {
                2.0 - 4.0 * phase
            } else {
                4.0 * phase - 4.0
            };
            let p_top = if phase >= 0.25 {
                phase - 0.25
            } else {
                phase + 0.75
            };
            let p_bot = if phase >= 0.75 {
                phase - 0.75
            } else {
                phase + 0.25
            };
            naive - 8.0 * poly_blamp(p_top, dt) + 8.0 * poly_blamp(p_bot, dt)
        }
        OscWaveform::Sine => (TAU * phase).sin(),
        OscWaveform::SubOsc => {
            let sub_dt = 0.5 * dt;
            let naive = if sub_phase < 0.5 { 1.0 } else { -1.0 };
            let falling = if sub_phase >= 0.5 {
                sub_phase - 0.5
            } else {
                sub_phase + 0.5
            };
            naive + poly_blep(sub_phase, sub_dt) - poly_blep(falling, sub_dt)
        }
        OscWaveform::Noise => rng.next_bipolar_f64(),
    }
}

#[derive(Debug, Clone)]
struct UnisonVoiceState {
    phase: f64,
    sub_phase: f64,
    freq_ratio: f64,
    left_gain: f64,
    right_gain: f64,
    rng: SplitMix64,
}

/// Band-limited PolyBLEP / PolyBLAMP oscillator with stereo unison up to [`MAX_UNISON`].
#[derive(Debug, Clone)]
pub struct PolyBlepOscillator {
    sample_rate_hz: f64,
    config: PolyBlepOscConfig,
    voices: [UnisonVoiceState; MAX_UNISON],
}

impl PolyBlepOscillator {
    /// Creates a validated [`PolyBlepOscillator`].
    pub fn new(sample_rate_hz: f64, config: PolyBlepOscConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_osc_frequency(config.freq_hz, sr)?;
        validate_range("duty_cycle", config.duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE)?;
        validate_unison(config.unison_voices)?;
        validate_range("detune_cents", config.detune_cents, 0.0, MAX_DETUNE_CENTS)?;
        validate_unit("stereo_spread", config.stereo_spread)?;

        let mut osc = Self {
            sample_rate_hz: sr,
            config,
            voices: std::array::from_fn(|i| UnisonVoiceState {
                phase: 0.0,
                sub_phase: 0.0,
                freq_ratio: 1.0,
                left_gain: FRAC_1_SQRT_2,
                right_gain: FRAC_1_SQRT_2,
                rng: SplitMix64::new(i as u64),
            }),
        };
        osc.rebuild_unison_layout();
        osc.reset();
        Ok(osc)
    }

    /// Returns the configured sample rate in Hertz.
    #[must_use]
    pub const fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the current oscillator configuration.
    #[must_use]
    pub const fn config(&self) -> &PolyBlepOscConfig {
        &self.config
    }

    /// Resets oscillator phases and noise generators deterministically.
    pub fn reset(&mut self) {
        let count = self.config.unison_voices;
        for i in 0..MAX_UNISON {
            let init_phase = if count > 1 && i < count {
                (i as f64) / (count as f64)
            } else {
                0.0
            };
            self.voices[i].phase = init_phase;
            self.voices[i].sub_phase = 0.5 * init_phase;
            let voice_seed = self
                .config
                .seed
                .wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            self.voices[i].rng = SplitMix64::new(voice_seed);
        }
    }

    /// Updates fundamental frequency in Hertz (**CWE-20 / CWE-369**).
    pub fn set_frequency(&mut self, freq_hz: f64) -> Result<(), SynthError> {
        let valid = validate_osc_frequency(freq_hz, self.sample_rate_hz)?;
        self.config.freq_hz = valid;
        Ok(())
    }

    /// Updates square-wave PWM duty cycle (`0.05..=0.95`) (**CWE-20**).
    pub fn set_duty_cycle(&mut self, duty_cycle: f64) -> Result<(), SynthError> {
        let valid = validate_range("duty_cycle", duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE)?;
        self.config.duty_cycle = valid;
        Ok(())
    }

    /// Updates waveform type without resetting phase continuity.
    pub fn set_waveform(&mut self, waveform: OscWaveform) {
        self.config.waveform = waveform;
    }

    /// Updates unison voice count, detune spread, and stereo spread (**CWE-20 / CWE-400**).
    pub fn set_unison(
        &mut self,
        unison_voices: usize,
        detune_cents: f64,
        stereo_spread: f64,
    ) -> Result<(), SynthError> {
        validate_unison(unison_voices)?;
        validate_range("detune_cents", detune_cents, 0.0, MAX_DETUNE_CENTS)?;
        validate_unit("stereo_spread", stereo_spread)?;
        self.config.unison_voices = unison_voices;
        self.config.detune_cents = detune_cents;
        self.config.stereo_spread = stereo_spread;
        self.rebuild_unison_layout();
        Ok(())
    }

    fn rebuild_unison_layout(&mut self) {
        let n = self.config.unison_voices;
        for i in 0..MAX_UNISON {
            if i >= n {
                self.voices[i].freq_ratio = 1.0;
                self.voices[i].left_gain = 0.0;
                self.voices[i].right_gain = 0.0;
                continue;
            }
            if n == 1 {
                self.voices[i].freq_ratio = 1.0;
                self.voices[i].left_gain = FRAC_1_SQRT_2;
                self.voices[i].right_gain = FRAC_1_SQRT_2;
            } else {
                let pos = (2.0 * (i as f64) / ((n - 1) as f64)) - 1.0;
                let cents = pos * (self.config.detune_cents * 0.5);
                let ratio = 2.0_f64.powf(cents / 1200.0);
                let pan = pos * self.config.stereo_spread;
                let theta = (pan + 1.0) * 0.25 * PI;
                self.voices[i].freq_ratio = flush_coeff(ratio);
                self.voices[i].left_gain = flush_coeff(theta.cos());
                self.voices[i].right_gain = flush_coeff(theta.sin());
            }
        }
    }

    /// Internal per-sample evaluation with externally modulated `freq_hz` and `duty_cycle`.
    /// Caller guarantees finite values already clamped into safe bounds.
    #[inline]
    pub(crate) fn render_frame_modulated(&mut self, freq_hz: f64, duty_cycle: f64) -> (f64, f64) {
        let n = self.config.unison_voices;
        let inv_n = 1.0 / (n as f64);
        let max_hz = OSC_NYQUIST_RATIO * self.sample_rate_hz;
        let inv_sr = 1.0 / self.sample_rate_hz;
        let wf = self.config.waveform;

        let mut sum_l = 0.0_f64;
        let mut sum_r = 0.0_f64;

        for v in &mut self.voices[..n] {
            let voice_freq = (freq_hz * v.freq_ratio).clamp(MIN_OSC_FREQ_HZ, max_hz);
            let dt = flush_coeff(voice_freq * inv_sr);
            let sample = eval_waveform(wf, v.phase, v.sub_phase, dt, duty_cycle, &mut v.rng);
            sum_l += sample * v.left_gain;
            sum_r += sample * v.right_gain;

            let mut next_phase = v.phase + dt;
            if next_phase >= 1.0 {
                next_phase -= 1.0;
            }
            v.phase = next_phase;

            let mut next_sub = v.sub_phase + 0.5 * dt;
            if next_sub >= 1.0 {
                next_sub -= 1.0;
            }
            v.sub_phase = next_sub;
        }

        (flush_coeff(sum_l * inv_n), flush_coeff(sum_r * inv_n))
    }

    /// Advances the oscillator by one frame and returns `(left, right)` stereo samples.
    #[inline]
    pub fn next_stereo_sample(&mut self) -> Result<(f64, f64), SynthError> {
        let (l, r) = self.render_frame_modulated(self.config.freq_hz, self.config.duty_cycle);
        Ok((flush_denormal(l)?, flush_denormal(r)?))
    }

    /// Advances the oscillator by one frame and returns a mono equal-power sum.
    #[inline]
    pub fn next_sample(&mut self) -> Result<f64, SynthError> {
        let (l, r) = self.next_stereo_sample()?;
        flush_denormal((l + r) * FRAC_1_SQRT_2)
    }

    /// Renders a mono block transactionally: never mutates `out` or `self` on error.
    pub fn process_block(&mut self, out: &mut [f64]) -> Result<(), SynthError> {
        let frames = validate_block_frames(out.len())?;
        if frames == 0 {
            return Ok(());
        }
        let mut staged = self.clone();
        let mut buf = Vec::with_capacity(frames);
        for _ in 0..frames {
            buf.push(staged.next_sample()?);
        }
        *self = staged;
        out.copy_from_slice(&buf);
        Ok(())
    }

    /// Renders a stereo block transactionally: never mutates `left`, `right`, or `self` on error.
    pub fn render_stereo_block(
        &mut self,
        left: &mut [f64],
        right: &mut [f64],
    ) -> Result<(), SynthError> {
        if left.len() != right.len() {
            return Err(SynthError::ShapeMismatch {
                detail: format!("left len {} != right len {}", left.len(), right.len()),
            });
        }
        let frames = validate_block_frames(left.len())?;
        if frames == 0 {
            return Ok(());
        }
        let mut staged = self.clone();
        let mut out_l = Vec::with_capacity(frames);
        let mut out_r = Vec::with_capacity(frames);
        for _ in 0..frames {
            let (l, r) = staged.next_stereo_sample()?;
            out_l.push(l);
            out_r.push(r);
        }
        *self = staged;
        left.copy_from_slice(&out_l);
        right.copy_from_slice(&out_r);
        Ok(())
    }
}
