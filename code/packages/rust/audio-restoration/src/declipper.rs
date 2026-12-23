//! Peak De-Clip (`DeClipper`, `AUD03 §3`).
//!
//! ## Literate Design Overview
//!
//! Hard-clipped peaks flatten waveform crests at `±threshold` (`[0.1, 1.0]`).
//! [`DeClipper`] detects contiguous same-sign clipped runs `[start..end]` with
//! `1 <= len <= max_clip_run <= MAX_CLIP_RUN (128)` that have unclipped left
//! and right anchors, then reconstructs the missing dome using a cubic Hermite
//! spline driven by the local pre-clip and post-clip slopes (`m0`, `m1`):
//!
//! - Clamped to a physically bounded envelope around the anchors so extreme
//!   slopes can never blow up or produce non-finite values.
//! - Runs longer than `max_clip_run`, all-clipped buffers, and flat-zero
//!   inputs pass through deterministically with guaranteed finite FTZ outputs.

use crate::error::{
    db_to_linear_clamped, finish_output_sample, flush_denormal_unchecked, validate_finite_range,
    validate_mono_samples_with_budget, RestorationError, WorkBudget, MAX_CLIP_RUN,
    MAX_CLIP_THRESHOLD, MIN_CLIP_THRESHOLD,
};

/// Configuration for [`DeClipper`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeClipperConfig {
    /// Absolute sample threshold in `[0.1, 1.0]` above which samples are treated as clipped (default `0.98`).
    pub threshold: f64,
    /// Maximum contiguous clipped run length repaired in `1..=MAX_CLIP_RUN` (`128`, default `128`).
    pub max_clip_run: usize,
    /// Optional post-reconstruction headroom attenuation in dB (`[-24.0, 0.0]`, default `0.0`).
    pub gain_headroom_db: f64,
}

impl Default for DeClipperConfig {
    fn default() -> Self {
        Self {
            threshold: 0.98,
            max_clip_run: MAX_CLIP_RUN,
            gain_headroom_db: 0.0,
        }
    }
}

/// Bounded cubic Hermite / slope-constrained De-Clipper (`AUD03 §3`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeClipper {
    config: DeClipperConfig,
    post_gain: f64,
    last_repaired_samples: usize,
}

impl DeClipper {
    /// Construct a validated [`DeClipper`].
    pub fn new(config: DeClipperConfig) -> Result<Self, RestorationError> {
        let threshold = validate_finite_range(
            "threshold",
            config.threshold,
            MIN_CLIP_THRESHOLD,
            MAX_CLIP_THRESHOLD,
        )?;
        if config.max_clip_run == 0 {
            return Err(RestorationError::ZeroDimension {
                field: "max_clip_run",
            });
        }
        if config.max_clip_run > MAX_CLIP_RUN {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_CLIP_RUN",
                actual: config.max_clip_run as u64,
                max: MAX_CLIP_RUN as u64,
            });
        }
        let gain_headroom_db =
            validate_finite_range("gain_headroom_db", config.gain_headroom_db, -24.0, 0.0)?;
        let post_gain = db_to_linear_clamped(gain_headroom_db);

        Ok(Self {
            config: DeClipperConfig {
                threshold,
                max_clip_run: config.max_clip_run,
                gain_headroom_db,
            },
            post_gain,
            last_repaired_samples: 0,
        })
    }

    /// Configured parameters.
    #[inline]
    pub fn config(&self) -> DeClipperConfig {
        self.config
    }

    /// Number of samples reconstructed during the last successful call.
    #[inline]
    pub fn last_repaired_samples(&self) -> usize {
        self.last_repaired_samples
    }

    /// Process a mono slice, returning a de-clipped buffer (atomic on error).
    pub fn process(&mut self, input: &[f64]) -> Result<Vec<f64>, RestorationError> {
        let mut out = input.to_vec();
        let mut budget = WorkBudget::default();
        self.process_with_budget(&mut out, &mut budget)?;
        Ok(out)
    }

    /// Process a mono slice in-place atomically.
    pub fn process_inplace(&mut self, samples: &mut [f64]) -> Result<(), RestorationError> {
        let mut budget = WorkBudget::default();
        self.process_with_budget(samples, &mut budget)
    }

    pub(crate) fn process_with_budget(
        &mut self,
        samples: &mut [f64],
        budget: &mut WorkBudget,
    ) -> Result<(), RestorationError> {
        validate_mono_samples_with_budget(samples, "sample", budget)?;
        let n = samples.len();
        if n == 0 {
            self.last_repaired_samples = 0;
            return Ok(());
        }

        let thresh = self.config.threshold;
        budget.charge(n as u64)?;
        let mut staged: Vec<f64> = samples
            .iter()
            .map(|&s| flush_denormal_unchecked(s))
            .collect();
        let mut repaired = 0usize;
        let mut idx = 0usize;

        while idx < n {
            budget.charge(1)?;
            let s = staged[idx];
            if s.abs() < thresh {
                idx += 1;
                continue;
            }
            let sign_pos = s >= 0.0;
            let start = idx;
            while idx < n && staged[idx].abs() >= thresh && (staged[idx] >= 0.0) == sign_pos {
                budget.charge(1)?;
                idx += 1;
            }
            let end = idx;
            let run_len = end - start;
            if run_len > self.config.max_clip_run || start == 0 || end >= n {
                continue;
            }

            // Both anchors exist and are unclipped (or opposite sign).
            let y0 = flush_denormal_unchecked(samples[start - 1]);
            let y1 = flush_denormal_unchecked(samples[end]);
            let m0 = if start >= 2 && samples[start - 2].abs() < thresh {
                y0 - flush_denormal_unchecked(samples[start - 2])
            } else {
                0.0
            };
            let m1 = if end + 1 < n && samples[end + 1].abs() < thresh {
                flush_denormal_unchecked(samples[end + 1]) - y1
            } else {
                0.0
            };

            let l_span = (run_len + 1) as f64;
            let max_delta = 0.5 * l_span * (m0.abs() + m1.abs());
            let run_peak = staged[start..end]
                .iter()
                .map(|x| x.abs())
                .fold(thresh, f64::max);
            let base_hi = y0.abs().max(y1.abs()).max(run_peak) + max_delta;

            for k in 0..run_len {
                budget.charge(1)?;
                let t = ((k + 1) as f64) / l_span;
                let t2 = t * t;
                let t3 = t2 * t;
                let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                let h10 = t3 - 2.0 * t2 + t;
                let h01 = -2.0 * t3 + 3.0 * t2;
                let h11 = t3 - t2;

                let raw = h00 * y0 + h10 * (l_span * m0) + h01 * y1 + h11 * (l_span * m1);
                let orig = staged[start + k];
                let constrained = if sign_pos {
                    // For a positive clipped crest, ensure dome stays >= original clipped floor
                    // when incoming/outgoing slopes form a crest, and cap overshoot.
                    let floor = if m0 > 0.0 && m1 < 0.0 { orig } else { -base_hi };
                    raw.clamp(floor, base_hi)
                } else {
                    let ceil = if m0 < 0.0 && m1 > 0.0 { orig } else { base_hi };
                    raw.clamp(-base_hi, ceil)
                };
                staged[start + k] = constrained;
                repaired += 1;
            }
        }

        if (self.post_gain - 1.0).abs() > 1.0e-15 {
            for slot in &mut staged {
                budget.charge(1)?;
                *slot = finish_output_sample(*slot * self.post_gain)?;
            }
        } else {
            for slot in &mut staged {
                budget.charge(1)?;
                *slot = finish_output_sample(*slot)?;
            }
        }

        self.last_repaired_samples = repaired;
        samples.copy_from_slice(&staged);
        Ok(())
    }
}
