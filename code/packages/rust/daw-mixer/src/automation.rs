//! Sample-accurate parameter automation lanes (`DAW02`).
//!
//! Breakpoints are stored in monotonic non-decreasing timestamp order up to
//! [`MAX_AUTOMATION_POINTS`] (`65_536`). Segment interpolation supports:
//!
//! - [`AutomationCurve::Step`]: sample-and-hold until the next breakpoint.
//! - [`AutomationCurve::Linear`]: overflow-free linear interpolation.
//! - [`AutomationCurve::Exponential`]: smooth convex/concave exponential curve
//!   (`(exp(k·u) - 1) / (exp(k) - 1)` with `k = 4.0`) that handles signed values
//!   and zero crossings without division by zero.

use crate::error::{
    flush_denormal_unchecked, validate_finite, validate_frames, validate_sample_rate, MixerError,
    MAX_AUTOMATION_POINTS, MAX_AUTOMATION_SECONDS,
};

const EXP_CURVE_K: f64 = 4.0;

/// Interpolation law applied between an [`AutomationPoint`] and its successor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutomationCurve {
    /// Hold the starting value until the next breakpoint timestamp.
    Step,
    /// Linear ramp between adjacent breakpoints.
    #[default]
    Linear,
    /// Exponential curve between adjacent breakpoints.
    Exponential,
}

/// Single breakpoint in an [`AutomationLane`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutomationPoint {
    /// Timestamp in seconds (`0.0 <= time_seconds <= MAX_AUTOMATION_SECONDS`, finite).
    pub time_seconds: f64,
    /// Finite target parameter value at `time_seconds`.
    pub value: f64,
    /// Interpolation curve used for the segment starting at this point.
    pub curve: AutomationCurve,
}

/// Sample-accurate parameter automation lane bounded by [`MAX_AUTOMATION_POINTS`].
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationLane {
    default_value: f64,
    points: Vec<AutomationPoint>,
}

impl AutomationLane {
    /// Create an empty [`AutomationLane`] that evaluates to `default_value`.
    pub fn new(default_value: f64) -> Result<Self, MixerError> {
        let def = validate_finite("default_value", default_value)?;
        Ok(Self {
            default_value: def,
            points: Vec::new(),
        })
    }

    /// Construct an [`AutomationLane`] from validated monotonic breakpoints.
    pub fn from_points(
        default_value: f64,
        points: &[AutomationPoint],
    ) -> Result<Self, MixerError> {
        let def = validate_finite("default_value", default_value)?;
        if points.len() > MAX_AUTOMATION_POINTS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_AUTOMATION_POINTS",
                actual: points.len(),
                max: MAX_AUTOMATION_POINTS,
            });
        }
        let mut clean = Vec::with_capacity(points.len());
        let mut prev_t: Option<f64> = None;
        for (idx, p) in points.iter().enumerate() {
            let cp = validate_point(*p)?;
            if let Some(pt) = prev_t {
                if cp.time_seconds < pt {
                    return Err(MixerError::NonMonotonicTime { index: idx });
                }
            }
            prev_t = Some(cp.time_seconds);
            clean.push(cp);
        }
        Ok(Self {
            default_value: def,
            points: clean,
        })
    }

    /// Default value emitted when the lane has no breakpoints.
    #[inline]
    pub fn default_value(&self) -> f64 {
        self.default_value
    }

    /// Validated breakpoints in non-decreasing timestamp order.
    #[inline]
    pub fn points(&self) -> &[AutomationPoint] {
        &self.points
    }

    /// Append a breakpoint, enforcing capacity, finiteness, and monotonic time.
    pub fn add_point(&mut self, point: AutomationPoint) -> Result<(), MixerError> {
        if self.points.len() >= MAX_AUTOMATION_POINTS {
            return Err(MixerError::LimitExceeded {
                limit: "MAX_AUTOMATION_POINTS",
                actual: self.points.len() + 1,
                max: MAX_AUTOMATION_POINTS,
            });
        }
        let cp = validate_point(point)?;
        if let Some(last) = self.points.last() {
            if cp.time_seconds < last.time_seconds {
                return Err(MixerError::NonMonotonicTime {
                    index: self.points.len(),
                });
            }
        }
        self.points.push(cp);
        Ok(())
    }

    /// Evaluate the automation lane at `time_seconds`.
    ///
    /// - Before the first point, returns the first point's value.
    /// - At or after the last point, returns the last point's value.
    /// - Uses binary search (`O(log N)`) and overflow-free segment interpolation.
    pub fn value_at_time(&self, time_seconds: f64) -> Result<f64, MixerError> {
        let t = validate_timestamp("time_seconds", time_seconds)?;
        if self.points.is_empty() {
            return Ok(self.default_value);
        }
        if t < self.points[0].time_seconds {
            return Ok(self.points[0].value);
        }
        let last_idx = self.points.len() - 1;
        if t >= self.points[last_idx].time_seconds {
            return Ok(self.points[last_idx].value);
        }

        // `idx` is the first point strictly after `t`; thus `idx >= 1`.
        let idx = self.points.partition_point(|p| p.time_seconds <= t);
        let p0 = self.points[idx - 1];
        let p1 = self.points[idx];
        let dt = p1.time_seconds - p0.time_seconds;
        if dt <= 0.0 || !dt.is_finite() {
            return Ok(p0.value);
        }
        let u = ((t - p0.time_seconds) / dt).clamp(0.0, 1.0);
        interpolate_segment(p0.value, p1.value, u, p0.curve)
    }

    /// Render a sample-accurate block of automation values starting at `start_time_seconds`.
    ///
    /// Evaluates `t[i] = start_time_seconds + (i as f64) / sample_rate_hz`.
    /// Atomic: `out` is only mutated after every sample evaluates cleanly.
    pub fn render_block(
        &self,
        start_time_seconds: f64,
        sample_rate_hz: f64,
        out: &mut [f64],
    ) -> Result<(), MixerError> {
        let t0 = validate_timestamp("start_time_seconds", start_time_seconds)?;
        let sr = validate_sample_rate(sample_rate_hz)?;
        let frames = validate_frames(out.len())?;

        let mut rendered = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = t0 + (i as f64) / sr;
            if !t.is_finite() {
                return Err(MixerError::NonFiniteOutput);
            }
            rendered.push(self.value_at_time_unbounded_upper(t)?);
        }
        out.copy_from_slice(&rendered);
        Ok(())
    }

    fn value_at_time_unbounded_upper(&self, t: f64) -> Result<f64, MixerError> {
        if !t.is_finite() || t < 0.0 {
            return Err(MixerError::NonFiniteOutput);
        }
        if self.points.is_empty() {
            return Ok(self.default_value);
        }
        if t < self.points[0].time_seconds {
            return Ok(self.points[0].value);
        }
        let last_idx = self.points.len() - 1;
        if t >= self.points[last_idx].time_seconds {
            return Ok(self.points[last_idx].value);
        }
        let idx = self.points.partition_point(|p| p.time_seconds <= t);
        let p0 = self.points[idx - 1];
        let p1 = self.points[idx];
        let dt = p1.time_seconds - p0.time_seconds;
        if dt <= 0.0 || !dt.is_finite() {
            return Ok(p0.value);
        }
        let u = ((t - p0.time_seconds) / dt).clamp(0.0, 1.0);
        interpolate_segment(p0.value, p1.value, u, p0.curve)
    }
}

fn validate_timestamp(field: &'static str, t: f64) -> Result<f64, MixerError> {
    if !t.is_finite() {
        return Err(MixerError::NonFiniteInput { field });
    }
    if !(0.0..=MAX_AUTOMATION_SECONDS).contains(&t) {
        return Err(MixerError::OutOfRange {
            field,
            detail: format!("{t} not in [0.0, {MAX_AUTOMATION_SECONDS}]"),
        });
    }
    Ok(flush_denormal_unchecked(t))
}

fn validate_point(point: AutomationPoint) -> Result<AutomationPoint, MixerError> {
    let time_seconds = validate_timestamp("time_seconds", point.time_seconds)?;
    let value = validate_finite("value", point.value)?;
    Ok(AutomationPoint {
        time_seconds,
        value,
        curve: point.curve,
    })
}

/// Overflow-free segment interpolation over `u ∈ [0.0, 1.0]`.
fn interpolate_segment(
    v0: f64,
    v1: f64,
    u: f64,
    curve: AutomationCurve,
) -> Result<f64, MixerError> {
    if v0 == v1 {
        return Ok(flush_denormal_unchecked(v0));
    }
    let s = match curve {
        AutomationCurve::Step => {
            if u >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        AutomationCurve::Linear => u,
        AutomationCurve::Exponential => {
            let denom = EXP_CURVE_K.exp_m1();
            ((EXP_CURVE_K * u).exp_m1() / denom).clamp(0.0, 1.0)
        }
    };
    if s == 0.0 {
        return Ok(flush_denormal_unchecked(v0));
    }
    if s == 1.0 {
        return Ok(flush_denormal_unchecked(v1));
    }

    let diff = v1 - v0;
    let raw = if diff.is_finite() {
        v0 + diff * s
    } else {
        // Convex combination avoids `(v1 - v0)` overflow for large opposite-sign values.
        (1.0 - s) * v0 + s * v1
    };
    if !raw.is_finite() {
        return Err(MixerError::NonFiniteOutput);
    }
    Ok(flush_denormal_unchecked(raw))
}
