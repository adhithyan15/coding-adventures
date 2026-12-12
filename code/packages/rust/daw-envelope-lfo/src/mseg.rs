//! Multi-Stage Breakpoint Envelope (MSEG) with sustain & loop segments (`DAW01`).
//!
//! Enforces `MAX_STAGES = 32`, finite monotonic breakpoint times starting at
//! `0.0`, validated sustain/loop indices (rejecting zero-length loops), and
//! bounded iterative stage advancement (**CWE-20 / CWE-400 / CWE-835**).

use crate::curve::{shape_unit, CurveShape};
use crate::error::{
    checked_sum_samples, duration_to_samples, flush_denormal_unchecked, validate_block_len,
    validate_finite, validate_sample_rate, validate_unit_interval, EnvelopeLfoError, MAX_STAGES,
};

/// A single breakpoint in a [`MsegEnvelope`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MsegPoint {
    /// Monotonic cumulative timestamp in seconds (first point must be `0.0`).
    pub time_seconds: f64,
    /// Normalized target level in `[0.0, 1.0]`.
    pub level: f64,
    /// Curve applied on the segment **starting** at this point.
    pub curve: CurveShape,
}

/// Configuration for a [`MsegEnvelope`].
#[derive(Debug, Clone, PartialEq)]
pub struct MsegConfig {
    pub points: Vec<MsegPoint>,
    pub sustain_index: Option<usize>,
    pub loop_range: Option<(usize, usize)>,
}

/// Sample-accurate multi-stage breakpoint envelope generator.
#[derive(Debug, Clone)]
pub struct MsegEnvelope {
    sample_rate_hz: f64,
    points: Vec<MsegPoint>,
    segment_samples: Vec<u64>,
    sustain_index: Option<usize>,
    loop_range: Option<(usize, usize)>,
    segment_index: usize,
    sample_in_segment: u64,
    gate_on: bool,
    holding_sustain: bool,
    active: bool,
    level: f64,
}

impl MsegEnvelope {
    /// Construct and validate an [`MsegEnvelope`].
    pub fn new(sample_rate_hz: f64, config: MsegConfig) -> Result<Self, EnvelopeLfoError> {
        let rate = validate_sample_rate(sample_rate_hz)?;
        let n = config.points.len();
        if n > MAX_STAGES {
            return Err(EnvelopeLfoError::LimitExceeded {
                limit: "MAX_STAGES",
                actual: n,
                max: MAX_STAGES,
            });
        }
        if n < 2 {
            return Err(EnvelopeLfoError::OutOfRange {
                field: "points",
                detail: format!("MSEG requires at least 2 breakpoints, got {n}"),
            });
        }

        let mut clean_points = Vec::with_capacity(n);
        let mut prev_t = 0.0_f64;
        for (i, pt) in config.points.iter().enumerate() {
            let t = validate_finite("time_seconds", pt.time_seconds)?;
            if t < 0.0 {
                return Err(EnvelopeLfoError::OutOfRange {
                    field: "time_seconds",
                    detail: format!("breakpoint {i} has negative time {t}"),
                });
            }
            if i == 0 && t != 0.0 {
                return Err(EnvelopeLfoError::OutOfRange {
                    field: "time_seconds",
                    detail: format!("first breakpoint must have time 0.0, got {t}"),
                });
            }
            if i > 0 && t < prev_t {
                return Err(EnvelopeLfoError::NonMonotonicTime { index: i });
            }
            let lvl = validate_unit_interval("level", pt.level)?;
            clean_points.push(MsegPoint {
                time_seconds: flush_denormal_unchecked(t),
                level: lvl,
                curve: pt.curve,
            });
            prev_t = t;
        }

        let mut segment_samples = Vec::with_capacity(n - 1);
        for i in 0..(n - 1) {
            let dt = clean_points[i + 1].time_seconds - clean_points[i].time_seconds;
            let samples = duration_to_samples("segment_duration", dt, rate)?;
            segment_samples.push(samples);
        }
        let _total = checked_sum_samples(&segment_samples)?;

        if let Some(s) = config.sustain_index {
            if s >= n {
                return Err(EnvelopeLfoError::InvalidLoopOrSustain {
                    detail: format!("sustain_index {s} out of bounds for {n} points"),
                });
            }
        }
        if let Some((start, end)) = config.loop_range {
            if start >= end || end >= n {
                return Err(EnvelopeLfoError::InvalidLoopOrSustain {
                    detail: format!(
                        "loop_range ({start}, {end}) must satisfy 0 <= start < end < {n}"
                    ),
                });
            }
            if let Some(s) = config.sustain_index {
                if end > s {
                    return Err(EnvelopeLfoError::InvalidLoopOrSustain {
                        detail: format!(
                            "loop_range end {end} cannot exceed sustain_index {s}"
                        ),
                    });
                }
            }
            let loop_len = checked_sum_samples(&segment_samples[start..end])?;
            if loop_len == 0 {
                return Err(EnvelopeLfoError::InvalidLoopOrSustain {
                    detail: "loop_range must span at least one sample".to_string(),
                });
            }
        }

        Ok(Self {
            sample_rate_hz: rate,
            points: clean_points,
            segment_samples,
            sustain_index: config.sustain_index,
            loop_range: config.loop_range,
            segment_index: 0,
            sample_in_segment: 0,
            gate_on: false,
            holding_sustain: false,
            active: false,
            level: 0.0,
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Current envelope level in `[0.0, 1.0]`.
    #[inline]
    pub fn level(&self) -> f64 {
        self.level
    }

    /// Whether the MSEG is currently playing or holding sustain.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Reset playback to idle at `0.0`.
    pub fn reset(&mut self) {
        self.segment_index = 0;
        self.sample_in_segment = 0;
        self.gate_on = false;
        self.holding_sustain = false;
        self.active = false;
        self.level = 0.0;
    }

    /// Trigger note-on starting from breakpoint `0`.
    pub fn note_on(&mut self) {
        self.segment_index = 0;
        self.sample_in_segment = 0;
        self.gate_on = true;
        self.holding_sustain = false;
        self.active = true;
        self.level = self.points[0].level;
        self.advance_zero_segments();
    }

    /// Release the gate, allowing playback to proceed past sustain/loop into the release tail.
    pub fn note_off(&mut self) {
        if !self.active || !self.gate_on {
            return;
        }
        self.gate_on = false;
        if self.holding_sustain {
            self.holding_sustain = false;
            if let Some(s) = self.sustain_index {
                if s >= self.points.len() - 1 {
                    self.level = self.points[self.points.len() - 1].level;
                    self.active = false;
                    return;
                }
                self.segment_index = s;
                self.sample_in_segment = 0;
                self.advance_zero_segments();
            }
        }
    }

    /// Skip zero-sample segments iteratively without ever looping infinitely (**CWE-835**).
    fn advance_zero_segments(&mut self) {
        let max_iters = self.points.len() + 2;
        for _ in 0..max_iters {
            if !self.active || self.holding_sustain {
                return;
            }
            if self.gate_on {
                if let Some((start, end)) = self.loop_range {
                    if self.segment_index >= end {
                        self.segment_index = start;
                        self.sample_in_segment = 0;
                        if self.segment_samples[start] == 0 {
                            self.level = self.points[start].level;
                        }
                        // loop_len is guaranteed >= 1 by constructor, so at least one segment is non-zero.
                    }
                }
                if self.sustain_index == Some(self.segment_index) {
                    self.holding_sustain = true;
                    self.level = self.points[self.segment_index].level;
                    return;
                }
            }
            if self.segment_index >= self.segment_samples.len() {
                self.level = self.points[self.points.len() - 1].level;
                self.active = false;
                return;
            }
            if self.segment_samples[self.segment_index] > 0 {
                return;
            }
            // Zero-sample segment: snap to segment's end breakpoint and advance.
            let next_pt = self.segment_index + 1;
            self.level = self.points[next_pt].level;
            self.segment_index = next_pt;
            self.sample_in_segment = 0;
        }
    }

    /// Advance one sample and return the level in `[0.0, 1.0]`.
    pub fn next_sample(&mut self) -> f64 {
        if !self.active {
            return self.level;
        }
        if self.holding_sustain {
            return self.level;
        }
        if self.segment_index >= self.segment_samples.len() {
            self.level = self.points[self.points.len() - 1].level;
            self.active = false;
            return self.level;
        }

        let seg_len = self.segment_samples[self.segment_index].max(1);
        let next_idx = self.sample_in_segment + 1;
        let u = (next_idx as f64) / (seg_len as f64);
        let p0 = &self.points[self.segment_index];
        let p1 = &self.points[self.segment_index + 1];
        let shaped = shape_unit(u, p0.curve);
        let val = p0.level + (p1.level - p0.level) * shaped;
        let out = flush_denormal_unchecked(val.clamp(0.0, 1.0));
        self.level = out;
        self.sample_in_segment = next_idx;

        if self.sample_in_segment >= seg_len {
            self.level = p1.level;
            self.segment_index += 1;
            self.sample_in_segment = 0;
            self.advance_zero_segments();
        }
        out
    }

    /// Fill `output` with sample-accurate MSEG values, bounded by [`crate::MAX_BLOCK_FRAMES`].
    pub fn process_block(&mut self, output: &mut [f64]) -> Result<(), EnvelopeLfoError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.next_sample();
        }
        Ok(())
    }
}
