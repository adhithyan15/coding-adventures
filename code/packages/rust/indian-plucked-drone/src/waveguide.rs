//! Continuous fractional-delay digital waveguide plucked string (`IND02`).
//!
//! ## Architecture
//!
//! Each string uses a pre-allocated circular delay line (bounded by
//! [`crate::MAX_DELAY_SAMPLES`]) with smooth linear fractional-delay
//! interpolation, zipper-free pitch-bend and frequency-glide smoothers, a
//! passive one-pole loop damping filter, and an optional [`JawariBridge`].
//!
//! - **Zero fret-step artifacts**: Fractional delay length `L = sr / f_eff` is
//!   interpolated continuously in `f64` with convex weights `(1 - frac, frac)`,
//!   supporting continuous *meend* string-pull pitch bends up to `+700` cents
//!   and smooth fretless slides.
//! - **Zero allocation on render**: All delay storage is allocated once in
//!   [`PluckedString::new`]; [`PluckedString::pluck`], [`PluckedString::process_sample`],
//!   and [`PluckedString::render_block`] never allocate.

use crate::error::{
    flush_denormal_unchecked, validate_block_len, validate_frequency, validate_range,
    validate_sample_rate, validate_unit_interval, IndianInstrumentError, SplitMix64,
    MAX_CONTROL_SECONDS, MAX_DELAY_SAMPLES, MIN_STRING_FREQ_HZ,
};
use crate::jawari::{JawariBridge, JawariConfig};

/// Construction parameters for a [`PluckedString`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StringParams {
    /// Fundamental pitch in Hertz.
    pub freq_hz: f64,
    /// Round-trip loop amplitude retention in `[0.5, 0.9999]`.
    pub decay: f64,
    /// One-pole loop lowpass brightness damping in `[0.0, 0.98]` (`0` = brightest).
    pub damping: f64,
    /// Normalized pluck point along the string in `[0.02, 0.5]`.
    pub pluck_pos: f64,
    /// Smoothing time constant in seconds for pitch bend / glide changes (`[0.0, 60.0]`).
    pub bend_smoothing_seconds: f64,
    /// Optional *jawari* curved-bridge termination.
    pub jawari: Option<JawariConfig>,
}

impl StringParams {
    /// Sensible default waveguide parameters for a melody string at `freq_hz`.
    pub fn melody(freq_hz: f64) -> Self {
        Self {
            freq_hz,
            decay: 0.9965,
            damping: 0.25,
            pluck_pos: 0.14,
            bend_smoothing_seconds: 0.012,
            jawari: Some(JawariConfig::sitar()),
        }
    }

    /// Validate parameters against `sample_rate_hz`.
    pub fn validate(&self, sample_rate_hz: f64) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let freq_hz = validate_frequency("freq_hz", self.freq_hz, sr)?;
        let decay = validate_range("decay", self.decay, 0.5, 0.9999)?;
        let damping = validate_range("damping", self.damping, 0.0, 0.98)?;
        let pluck_pos = validate_range("pluck_pos", self.pluck_pos, 0.02, 0.5)?;
        let bend_smoothing_seconds = validate_range(
            "bend_smoothing_seconds",
            self.bend_smoothing_seconds,
            0.0,
            MAX_CONTROL_SECONDS,
        )?;
        let jawari = match self.jawari {
            Some(j) => Some(j.validate()?),
            None => None,
        };
        Ok(Self {
            freq_hz,
            decay,
            damping,
            pluck_pos,
            bend_smoothing_seconds,
            jawari,
        })
    }
}

/// Digital waveguide string with continuous fractional delay and optional *jawari* bridge.
#[derive(Debug, Clone)]
pub struct PluckedString {
    sample_rate_hz: f64,
    delay_line: Vec<f64>,
    write_idx: usize,
    base_freq_hz: f64,
    current_freq_hz: f64,
    target_freq_hz: f64,
    freq_smooth_coeff: f64,
    target_bend_cents: f64,
    current_bend_cents: f64,
    bend_smooth_coeff: f64,
    decay: f64,
    damping: f64,
    pluck_pos: f64,
    lp_state: f64,
    dc_x1: f64,
    dc_y1: f64,
    jawari: Option<JawariBridge>,
    rng: SplitMix64,
}

impl PluckedString {
    /// Construct a new [`PluckedString`] with pre-allocated bounded delay line.
    pub fn new(
        sample_rate_hz: f64,
        params: StringParams,
        seed: u64,
    ) -> Result<Self, IndianInstrumentError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let validated = params.validate(sr)?;
        let max_delay = ((sr / MIN_STRING_FREQ_HZ).ceil() as usize + 8).min(MAX_DELAY_SAMPLES);
        let jawari = match validated.jawari {
            Some(cfg) => Some(JawariBridge::new(cfg)?),
            None => None,
        };
        let bend_coeff = Self::smoothing_coeff(sr, validated.bend_smoothing_seconds);
        Ok(Self {
            sample_rate_hz: sr,
            delay_line: vec![0.0; max_delay],
            write_idx: 0,
            base_freq_hz: validated.freq_hz,
            current_freq_hz: validated.freq_hz,
            target_freq_hz: validated.freq_hz,
            freq_smooth_coeff: bend_coeff,
            target_bend_cents: 0.0,
            current_bend_cents: 0.0,
            bend_smooth_coeff: bend_coeff,
            decay: validated.decay,
            damping: validated.damping,
            pluck_pos: validated.pluck_pos,
            lp_state: 0.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
            jawari,
            rng: SplitMix64::new(seed),
        })
    }

    #[inline]
    fn smoothing_coeff(sample_rate_hz: f64, time_seconds: f64) -> f64 {
        if time_seconds <= 0.0 {
            0.0
        } else {
            let samples = time_seconds * sample_rate_hz;
            if samples <= 1.0 {
                0.0
            } else {
                flush_denormal_unchecked((-1.0 / samples).exp())
            }
        }
    }

    /// Return the configured sample rate in Hz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Return the nominal base frequency in Hz.
    #[inline]
    pub fn base_freq_hz(&self) -> f64 {
        self.base_freq_hz
    }

    /// Return the instantaneous effective pitch in Hz including glide and *meend*/*gamaka*.
    #[inline]
    pub fn effective_freq_hz(&self) -> f64 {
        let raw = self.current_freq_hz * (self.current_bend_cents / 1200.0).exp2();
        raw.clamp(MIN_STRING_FREQ_HZ, self.sample_rate_hz * 0.45)
    }

    /// Return the current delay line length in fractional samples (compensating for loop LP and jawari delay).
    #[inline]
    pub fn current_delay_samples(&self) -> f64 {
        let max_usable = (self.delay_line.len().saturating_sub(3)) as f64;
        let raw_delay = self.sample_rate_hz / self.effective_freq_hz();
        let lp_group_delay = self.damping / (1.0 - self.damping).max(0.02);
        let jawari_group_delay = self
            .jawari
            .as_ref()
            .map_or(0.0, JawariBridge::nominal_group_delay_samples);
        let total_filter_delay = (lp_group_delay + jawari_group_delay).min(raw_delay * 0.35);
        (raw_delay - total_filter_delay).clamp(2.0, max_usable)
    }

    /// Return current *meend*/pitch bend in cents.
    #[inline]
    pub fn current_bend_cents(&self) -> f64 {
        self.current_bend_cents
    }

    /// Set continuous pitch bend target in cents within `[min_cents, max_cents]`.
    pub fn set_pitch_bend_cents_bounded(
        &mut self,
        cents: f64,
        min_cents: f64,
        max_cents: f64,
    ) -> Result<(), IndianInstrumentError> {
        let c = validate_range("bend_cents", cents, min_cents, max_cents)?;
        self.target_bend_cents = c;
        if self.bend_smooth_coeff == 0.0 {
            self.current_bend_cents = c;
        }
        Ok(())
    }

    /// Set pitch bend immediately (used when driving per-sample control curves).
    pub fn set_pitch_bend_immediate_bounded(
        &mut self,
        cents: f64,
        min_cents: f64,
        max_cents: f64,
    ) -> Result<(), IndianInstrumentError> {
        let c = validate_range("bend_cents", cents, min_cents, max_cents)?;
        self.target_bend_cents = c;
        self.current_bend_cents = c;
        Ok(())
    }

    /// Set a new target fundamental frequency with optional fretless glide duration.
    pub fn set_target_frequency(
        &mut self,
        freq_hz: f64,
        glide_seconds: f64,
    ) -> Result<(), IndianInstrumentError> {
        let f = validate_frequency("freq_hz", freq_hz, self.sample_rate_hz)?;
        let glide = validate_range("glide_seconds", glide_seconds, 0.0, MAX_CONTROL_SECONDS)?;
        self.base_freq_hz = f;
        self.target_freq_hz = f;
        self.freq_smooth_coeff = Self::smoothing_coeff(self.sample_rate_hz, glide);
        if self.freq_smooth_coeff == 0.0 {
            self.current_freq_hz = f;
        }
        Ok(())
    }

    /// Update round-trip decay and damping factors.
    pub fn set_decay_and_damping(
        &mut self,
        decay: f64,
        damping: f64,
    ) -> Result<(), IndianInstrumentError> {
        let dec = validate_range("decay", decay, 0.5, 0.9999)?;
        let damp = validate_range("damping", damping, 0.0, 0.98)?;
        self.decay = dec;
        self.damping = damp;
        Ok(())
    }

    /// Access mutable *jawari* bridge if configured.
    #[inline]
    pub fn jawari_mut(&mut self) -> Option<&mut JawariBridge> {
        self.jawari.as_mut()
    }

    /// Access immutable *jawari* bridge if configured.
    #[inline]
    pub fn jawari(&self) -> Option<&JawariBridge> {
        self.jawari.as_ref()
    }

    /// Pluck the string with normalized `velocity` (`[0.0, 1.0]`) and optional overrides.
    ///
    /// Performs zero heap allocation: writes a deterministic pluck-position-combed
    /// excitation burst directly into the pre-allocated circular delay line.
    pub fn pluck(
        &mut self,
        velocity: f64,
        pluck_pos_override: Option<f64>,
        brightness_override: Option<f64>,
    ) -> Result<(), IndianInstrumentError> {
        let vel = validate_unit_interval("velocity", velocity)?;
        let pos = match pluck_pos_override {
            Some(p) => validate_range("pluck_pos", p, 0.02, 0.5)?,
            None => self.pluck_pos,
        };
        let bright = match brightness_override {
            Some(b) => validate_unit_interval("brightness", b)?,
            None => 0.78,
        };

        if vel == 0.0 {
            return Ok(());
        }

        let len = self.delay_line.len();
        let period = (self.current_delay_samples().round() as usize).clamp(4, len - 2);
        let comb_delay = ((period as f64) * pos).round().clamp(1.0, (period - 1) as f64) as usize;

        // Pass 1: excite the current period window with smoothed, pluck-combed burst.
        // Use soft limiting so rapid re-plucks remain bounded in [-1.0, 1.0].
        let lp_alpha = 0.08 + 0.75 * (1.0 - bright);
        let mut lp = 0.0;
        let mut prev_noise = 0.0;
        for i in 0..period {
            let n = self.rng.next_bipolar();
            lp = (1.0 - lp_alpha) * n + lp_alpha * lp;
            // Subtle half-sine envelope taper so pluck starts smoothly without DC click.
            let win = (std::f64::consts::PI * (i as f64 + 0.5) / (period as f64)).sin();
            let raw = vel * (0.75 * lp + 0.25 * (lp - prev_noise)) * (0.35 + 0.65 * win);
            prev_noise = lp;

            let idx = (self.write_idx + len - period + i) % len;
            let comb_idx = if i >= comb_delay {
                Some((self.write_idx + len - period + i - comb_delay) % len)
            } else {
                None
            };
            let existing = self.delay_line[idx];
            let comb_sub = comb_idx.map_or(0.0, |ci| 0.45 * self.delay_line[ci]);
            let combined = existing + raw - comb_sub;
            // Soft algebraic saturation keeping |sample| <= 1.0 without allocation.
            let bounded = combined / (1.0 + 0.25 * combined.abs());
            self.delay_line[idx] = flush_denormal_unchecked(bounded.clamp(-1.0, 1.0));
        }
        Ok(())
    }

    /// Inject a sharp plectrum (*java* / *mezrab*) micro-transient directly into the delay head.
    pub fn inject_transient(&mut self, impulse: f64) {
        let x = flush_denormal_unchecked(impulse).clamp(-1.0, 1.0);
        if x == 0.0 {
            return;
        }
        let len = self.delay_line.len();
        let idx = (self.write_idx + len - 1) % len;
        let combined = (self.delay_line[idx] + x).clamp(-1.0, 1.0);
        self.delay_line[idx] = flush_denormal_unchecked(combined);
    }

    /// Reset delay buffer and filter states to `0.0`.
    pub fn reset(&mut self) {
        self.delay_line.fill(0.0);
        self.write_idx = 0;
        self.lp_state = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.current_freq_hz = self.target_freq_hz;
        self.current_bend_cents = self.target_bend_cents;
        if let Some(j) = &mut self.jawari {
            j.reset();
        }
    }

    /// Compute total instantaneous squared energy stored in the delay line.
    pub fn energy(&self) -> f64 {
        let mut sum = 0.0;
        for &s in &self.delay_line {
            sum += s * s;
        }
        flush_denormal_unchecked(sum)
    }

    /// Advance the waveguide by one sample, optionally injecting `external_input`
    /// (for sympathetic *taraf* bridge coupling).
    ///
    /// Returns `(bridge_force_output, dc_blocked_audio_output)`.
    #[inline]
    pub fn tick_with_excitation(&mut self, external_input: f64) -> (f64, f64) {
        // Update zipper-free smoothers for pitch bend and fretless glide.
        if self.bend_smooth_coeff > 0.0 {
            self.current_bend_cents = flush_denormal_unchecked(
                self.target_bend_cents
                    + self.bend_smooth_coeff * (self.current_bend_cents - self.target_bend_cents),
            );
        }
        if self.freq_smooth_coeff > 0.0 {
            self.current_freq_hz = flush_denormal_unchecked(
                self.target_freq_hz
                    + self.freq_smooth_coeff * (self.current_freq_hz - self.target_freq_hz),
            );
        }

        let len = self.delay_line.len();
        let delay = self.current_delay_samples();
        let int_delay = delay.floor() as usize;
        let frac = delay - (int_delay as f64);

        let idx0 = (self.write_idx + len - int_delay) % len;
        let idx1 = (idx0 + len - 1) % len;
        let delayed = (1.0 - frac) * self.delay_line[idx0] + frac * self.delay_line[idx1];

        // Passive one-pole loop damping + round-trip decay.
        let lp = (1.0 - self.damping) * delayed + self.damping * self.lp_state;
        self.lp_state = flush_denormal_unchecked(lp);
        let loop_wave = flush_denormal_unchecked(lp * self.decay);

        // Optional passive jawari bridge reflection.
        let (reflected, bridge_tap) = match &mut self.jawari {
            Some(j) => j.reflect(loop_wave),
            None => (loop_wave, loop_wave),
        };

        let ext = flush_denormal_unchecked(external_input).clamp(-1.0, 1.0);
        let next_write = flush_denormal_unchecked((reflected + ext).clamp(-2.0, 2.0));
        self.delay_line[self.write_idx] = next_write;
        self.write_idx = (self.write_idx + 1) % len;

        // First-order DC blocker on the acoustic output tap.
        let dc_out = bridge_tap - self.dc_x1 + 0.995 * self.dc_y1;
        self.dc_x1 = bridge_tap;
        self.dc_y1 = flush_denormal_unchecked(dc_out);

        (
            flush_denormal_unchecked(bridge_tap),
            flush_denormal_unchecked(self.dc_y1),
        )
    }

    /// Advance the waveguide by one sample and return the acoustic output sample.
    #[inline]
    pub fn process_sample(&mut self) -> f64 {
        self.tick_with_excitation(0.0).1
    }

    /// Fill `output` with synthesized samples, bounded by [`crate::MAX_BLOCK_SAMPLES`].
    ///
    /// Transactional: returns `Err` without mutating state if `output.len() > MAX_BLOCK_SAMPLES`.
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), IndianInstrumentError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unplucked_string_emits_exact_zero() {
        let mut s = PluckedString::new(48_000.0, StringParams::melody(220.0), 0x1234).unwrap();
        let mut buf = [0.0; 512];
        s.render_block(&mut buf).unwrap();
        assert!(buf.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn plucked_string_decays_monotonically_in_tail() {
        let mut s = PluckedString::new(48_000.0, StringParams::melody(261.63), 0x5678).unwrap();
        s.pluck(0.9, None, None).unwrap();
        let mut first = [0.0; 2048];
        let mut mid = [0.0; 2048];
        let mut tail = [0.0; 2048];
        s.render_block(&mut first).unwrap();
        for _ in 0..10 {
            s.render_block(&mut mid).unwrap();
        }
        for _ in 0..30 {
            s.render_block(&mut tail).unwrap();
        }
        let rms = |xs: &[f64]| (xs.iter().map(|v| v * v).sum::<f64>() / xs.len() as f64).sqrt();
        assert!(rms(&first) > 0.01);
        assert!(rms(&mid) < rms(&first));
        assert!(rms(&tail) < rms(&mid));
    }

    #[test]
    fn continuous_meend_smoothly_changes_delay_without_steps() {
        let mut s = PluckedString::new(48_000.0, StringParams::melody(261.63), 0x9999).unwrap();
        let mut prev_delay = s.current_delay_samples();
        for step in 1..=70 {
            let cents = (step as f64) * 10.0;
            s.set_pitch_bend_immediate_bounded(cents, 0.0, 700.0).unwrap();
            let d = s.current_delay_samples();
            assert!(d < prev_delay, "delay must decrease smoothly during upward meend");
            assert!(
                (prev_delay - d) < 2.0,
                "unexpected step jump in delay: {prev_delay} -> {d}"
            );
            prev_delay = d;
        }
    }
}
