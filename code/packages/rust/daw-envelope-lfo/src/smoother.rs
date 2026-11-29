//! Zipper-free parameter smoothers with FTZ denormal flushing (`DAW01`).

use crate::error::{
    duration_to_samples, flush_denormal_unchecked, validate_block_len, validate_finite,
    validate_sample_rate, validate_stage_duration, EnvelopeLfoError,
};

const SETTLE_EPSILON: f64 = 1.0e-12;

/// Exponential one-pole parameter smoother (`y[n] = target + coeff * (y[n-1] - target)`).
///
/// Flushes intermediate differences and outputs below [`crate::SUBNORMAL_THRESHOLD`]
/// to `+0.0` (FTZ) and snaps cleanly to `target` within `1e-12` to prevent
/// CPU-stalling denormal tails.
#[derive(Debug, Clone)]
pub struct OnePoleSmoother {
    sample_rate_hz: f64,
    time_seconds: f64,
    coeff: f64,
    current: f64,
    target: f64,
}

impl OnePoleSmoother {
    /// Construct a [`OnePoleSmoother`] initialized at `initial_value`.
    pub fn new(
        sample_rate_hz: f64,
        time_seconds: f64,
        initial_value: f64,
    ) -> Result<Self, EnvelopeLfoError> {
        let rate = validate_sample_rate(sample_rate_hz)?;
        let time = validate_stage_duration("time_seconds", time_seconds)?;
        let init = flush_denormal_unchecked(validate_finite("initial_value", initial_value)?);
        let coeff = Self::compute_coeff(rate, time);
        Ok(Self {
            sample_rate_hz: rate,
            time_seconds: time,
            coeff,
            current: init,
            target: init,
        })
    }

    #[inline]
    fn compute_coeff(sample_rate_hz: f64, time_seconds: f64) -> f64 {
        if time_seconds == 0.0 {
            0.0
        } else {
            let samples = time_seconds * sample_rate_hz;
            if samples <= 0.0 || !samples.is_finite() {
                0.0
            } else {
                flush_denormal_unchecked((-1.0 / samples).exp())
            }
        }
    }

    /// Set a new target value without snapping `current`.
    pub fn set_target(&mut self, target: f64) -> Result<(), EnvelopeLfoError> {
        let t = flush_denormal_unchecked(validate_finite("target", target)?);
        self.target = t;
        if self.coeff == 0.0 {
            self.current = t;
        }
        Ok(())
    }

    /// Update the smoothing time constant in seconds.
    pub fn set_time(&mut self, time_seconds: f64) -> Result<(), EnvelopeLfoError> {
        let time = validate_stage_duration("time_seconds", time_seconds)?;
        self.time_seconds = time;
        self.coeff = Self::compute_coeff(self.sample_rate_hz, time);
        if self.coeff == 0.0 {
            self.current = self.target;
        }
        Ok(())
    }

    /// Immediately snap both `current` and `target` to `value`.
    pub fn reset(&mut self, value: f64) -> Result<(), EnvelopeLfoError> {
        let v = flush_denormal_unchecked(validate_finite("value", value)?);
        self.current = v;
        self.target = v;
        Ok(())
    }

    #[inline]
    pub fn current(&self) -> f64 {
        self.current
    }

    #[inline]
    pub fn target(&self) -> f64 {
        self.target
    }

    #[inline]
    pub fn is_settled(&self) -> bool {
        (self.current - self.target).abs() <= SETTLE_EPSILON
    }

    /// Advance by one sample and return the smoothed value.
    pub fn next_sample(&mut self) -> f64 {
        if self.coeff == 0.0 || (self.current - self.target).abs() <= SETTLE_EPSILON {
            self.current = self.target;
            return self.current;
        }
        let raw_diff = self.current - self.target;
        let next = if raw_diff.is_finite() {
            let diff = flush_denormal_unchecked(raw_diff);
            flush_denormal_unchecked(self.target + self.coeff * diff)
        } else {
            flush_denormal_unchecked((1.0 - self.coeff) * self.target + self.coeff * self.current)
        };
        self.current = next;
        self.current
    }

    /// Fill `output` with smoothed samples, bounded by [`crate::MAX_BLOCK_FRAMES`].
    pub fn process_block(&mut self, output: &mut [f64]) -> Result<(), EnvelopeLfoError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.next_sample();
        }
        Ok(())
    }
}

/// Sample-accurate linear ramp parameter smoother.
#[derive(Debug, Clone)]
pub struct LinearRampSmoother {
    sample_rate_hz: f64,
    time_seconds: f64,
    ramp_samples: u64,
    remaining: u64,
    current: f64,
    target: f64,
    step: f64,
}

impl LinearRampSmoother {
    /// Construct a [`LinearRampSmoother`] initialized at `initial_value`.
    pub fn new(
        sample_rate_hz: f64,
        time_seconds: f64,
        initial_value: f64,
    ) -> Result<Self, EnvelopeLfoError> {
        let rate = validate_sample_rate(sample_rate_hz)?;
        let time = validate_stage_duration("time_seconds", time_seconds)?;
        let ramp_samples = duration_to_samples("time_seconds", time, rate)?;
        let init = flush_denormal_unchecked(validate_finite("initial_value", initial_value)?);
        Ok(Self {
            sample_rate_hz: rate,
            time_seconds: time,
            ramp_samples,
            remaining: 0,
            current: init,
            target: init,
            step: 0.0,
        })
    }

    /// Set a new target value, ramping linearly over `ramp_samples` (or snapping if `0`).
    pub fn set_target(&mut self, target: f64) -> Result<(), EnvelopeLfoError> {
        let t = flush_denormal_unchecked(validate_finite("target", target)?);
        if self.ramp_samples == 0 {
            self.target = t;
            self.current = t;
            self.remaining = 0;
            self.step = 0.0;
            return Ok(());
        }
        let step = Self::compute_step(self.current, t, self.ramp_samples)?;
        self.target = t;
        self.remaining = self.ramp_samples;
        self.step = step;
        Ok(())
    }

    #[inline]
    fn compute_step(current: f64, target: f64, ramp_samples: u64) -> Result<f64, EnvelopeLfoError> {
        let n = ramp_samples as f64;
        let diff = target - current;
        let step = if diff.is_finite() {
            diff / n
        } else if ramp_samples >= 2 {
            (target / n) - (current / n)
        } else {
            0.0
        };
        if !step.is_finite() {
            return Err(EnvelopeLfoError::NonFiniteOutput);
        }
        Ok(step)
    }

    /// Update the ramp duration in seconds.
    pub fn set_time(&mut self, time_seconds: f64) -> Result<(), EnvelopeLfoError> {
        let time = validate_stage_duration("time_seconds", time_seconds)?;
        let ramp_samples = duration_to_samples("time_seconds", time, self.sample_rate_hz)?;
        if ramp_samples == 0 {
            self.time_seconds = time;
            self.ramp_samples = 0;
            self.current = self.target;
            self.remaining = 0;
            self.step = 0.0;
            return Ok(());
        }
        if self.remaining > 0 {
            let step = Self::compute_step(self.current, self.target, ramp_samples)?;
            self.remaining = ramp_samples;
            self.step = step;
        }
        self.time_seconds = time;
        self.ramp_samples = ramp_samples;
        Ok(())
    }

    /// Immediately snap both `current` and `target` to `value`.
    pub fn reset(&mut self, value: f64) -> Result<(), EnvelopeLfoError> {
        let v = flush_denormal_unchecked(validate_finite("value", value)?);
        self.current = v;
        self.target = v;
        self.remaining = 0;
        self.step = 0.0;
        Ok(())
    }

    #[inline]
    pub fn current(&self) -> f64 {
        self.current
    }

    #[inline]
    pub fn target(&self) -> f64 {
        self.target
    }

    #[inline]
    pub fn is_settled(&self) -> bool {
        self.remaining == 0
    }

    /// Advance by one sample and return the linearly interpolated value.
    pub fn next_sample(&mut self) -> f64 {
        if self.remaining == 0 {
            return self.current;
        }
        if self.remaining == 1 {
            self.remaining = 0;
            self.step = 0.0;
            self.current = self.target;
            return self.current;
        }
        self.remaining -= 1;
        self.current = flush_denormal_unchecked(self.current + self.step);
        self.current
    }

    /// Fill `output` with linearly ramped samples, bounded by [`crate::MAX_BLOCK_FRAMES`].
    pub fn process_block(&mut self, output: &mut [f64]) -> Result<(), EnvelopeLfoError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.next_sample();
        }
        Ok(())
    }
}
