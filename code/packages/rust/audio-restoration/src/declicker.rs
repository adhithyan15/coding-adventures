//! De-Click / De-Pop (`DeClicker`, `AUD03 §3`).
//!
//! ## Literate Design Overview
//!
//! Vinyl ticks, digital clock glitches, and microphone pops appear as brief
//! high-kurtosis impulses against locally smooth audio.
//!
//! [`DeClicker`] detects and repairs impulses in strict `O(N)` time and
//! bounded memory with zero `Vec::drain` `O(N^2)` memmove:
//!
//! 1. **Sliding `VecDeque` Ring Window**: An odd-length window of width
//!    `window_size` (`5..=65`, default `15`) slides across the input using
//!    `VecDeque::pop_front()` / `push_back()` together with a sorted window
//!    array maintained via binary search (`O(W)` per sample), clamping at
//!    buffer edges to preserve full width `min(window_size, n) >= 5`.
//! 2. **Exact `O(W)` Two-Pointer MAD**: Because `sorted[0..m]` is ordered,
//!    distances `|sorted[k] - med|` radiate monotonically outward from the
//!    middle, yielding the exact Median Absolute Deviation (`mad`) via a
//!    single `O(W)` merge pass with zero heap allocations inside the loop.
//! 3. **Bounded Interpolation (`<= MAX_CLICK_RUN = 128`)**: Impulses exceeding
//!    `threshold_sigma * (1.4826 * mad + mad_floor)` are grouped into contiguous
//!    runs. Runs of length `1..=max_click_len` (`<= 128`) are repaired via
//!    overshoot-clamped cubic Hermite interpolation (or linear/boundary hold
//!    at edges); longer runs are preserved so sustained transients stay intact.

use std::collections::VecDeque;

use crate::error::{
    finish_output_sample, flush_denormal_unchecked, validate_finite_range,
    validate_mono_samples_with_budget, RestorationError, WorkBudget, MAX_CLICK_RUN, MAX_CLICK_WINDOW,
};

/// Configuration for [`DeClicker`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeClickerConfig {
    /// MAD threshold multiplier `k` in `[2.0, 30.0]` (default `6.0`).
    pub threshold_sigma: f64,
    /// Minimum MAD noise floor in `[1.0e-7, 0.1]` preventing false triggers on silence (default `1.0e-4`).
    pub mad_floor: f64,
    /// Odd sliding-window width in `[5, 65]` (default `15`).
    pub window_size: usize,
    /// Maximum repaired click run length in `1..=MAX_CLICK_RUN` (`128`, default `64`).
    pub max_click_len: usize,
}

impl Default for DeClickerConfig {
    fn default() -> Self {
        Self {
            threshold_sigma: 6.0,
            mad_floor: 1.0e-4,
            window_size: 15,
            max_click_len: 64,
        }
    }
}

/// Sliding-window `O(N)` De-Click / De-Pop processor (`AUD03 §2`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeClicker {
    config: DeClickerConfig,
    last_repaired_samples: usize,
}

/// Maintain a sorted sliding window backed by a `VecDeque` ring buffer.
struct SlidingMedianMad {
    ring: VecDeque<f64>,
    sorted: Vec<f64>,
    capacity: usize,
}

impl SlidingMedianMad {
    fn new(capacity: usize) -> Self {
        Self {
            ring: VecDeque::with_capacity(capacity),
            sorted: Vec::with_capacity(capacity),
            capacity,
        }
    }

    fn push(&mut self, val: f64) {
        if self.ring.len() == self.capacity {
            if let Some(old) = self.ring.pop_front() {
                let idx = self.sorted.partition_point(|&x| x < old);
                if idx < self.sorted.len() {
                    self.sorted.remove(idx);
                }
            }
        }
        self.ring.push_back(val);
        let ins = self.sorted.partition_point(|&x| x < val);
        self.sorted.insert(ins, val);
    }

    /// Return `(median, mad)` in `O(W)` using the two-way outward merge from `mid`.
    fn median_and_mad(&self) -> (f64, f64) {
        let m = self.sorted.len();
        if m == 0 {
            return (0.0, 0.0);
        }
        let med = if m % 2 == 1 {
            self.sorted[m / 2]
        } else {
            0.5 * (self.sorted[m / 2 - 1] + self.sorted[m / 2])
        };

        // Left elements sorted[..left_end] are <= med (closest at left_end - 1);
        // Right elements sorted[right_start..] are >= med (closest at right_start).
        let (mut l_idx, mut has_l, mut r_idx) = if m % 2 == 1 {
            let mid = m / 2;
            (mid.saturating_sub(1), mid > 0, mid + 1)
        } else {
            let mid = m / 2;
            (mid - 1, true, mid)
        };

        let target_k = m / 2;
        let mut prev_dev = 0.0_f64;
        let mut cur_dev = 0.0_f64;
        let mut picked = 0usize;

        if m % 2 == 1 {
            // Distance 0.0 from the odd center element is at rank 0.
            picked = 1;
            cur_dev = 0.0;
        }

        while picked <= target_k {
            let l_dist = if has_l {
                (med - self.sorted[l_idx]).abs()
            } else {
                f64::INFINITY
            };
            let r_dist = if r_idx < m {
                (self.sorted[r_idx] - med).abs()
            } else {
                f64::INFINITY
            };

            prev_dev = cur_dev;
            if l_dist <= r_dist {
                cur_dev = l_dist;
                if l_idx == 0 {
                    has_l = false;
                } else {
                    l_idx -= 1;
                }
            } else {
                cur_dev = r_dist;
                r_idx += 1;
            }
            picked += 1;
        }

        let mad = if m % 2 == 1 {
            cur_dev
        } else {
            0.5 * (prev_dev + cur_dev)
        };
        (med, mad)
    }
}

impl DeClicker {
    /// Construct a validated [`DeClicker`].
    pub fn new(config: DeClickerConfig) -> Result<Self, RestorationError> {
        let threshold_sigma =
            validate_finite_range("threshold_sigma", config.threshold_sigma, 2.0, 30.0)?;
        let mad_floor = validate_finite_range("mad_floor", config.mad_floor, 1.0e-7, 0.1)?;
        if config.window_size == 0 {
            return Err(RestorationError::ZeroDimension {
                field: "window_size",
            });
        }
        if config.window_size < 5 {
            return Err(RestorationError::InvalidParameter {
                field: "window_size",
                reason: format!("window_size {} must be at least 5", config.window_size),
            });
        }
        if config.window_size > MAX_CLICK_WINDOW {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_CLICK_WINDOW",
                actual: config.window_size as u64,
                max: MAX_CLICK_WINDOW as u64,
            });
        }
        if config.window_size.is_multiple_of(2) {
            return Err(RestorationError::InvalidParameter {
                field: "window_size",
                reason: format!("window_size must be odd, got {}", config.window_size),
            });
        }
        if config.max_click_len == 0 {
            return Err(RestorationError::ZeroDimension {
                field: "max_click_len",
            });
        }
        if config.max_click_len > MAX_CLICK_RUN {
            return Err(RestorationError::LimitExceeded {
                limit: "MAX_CLICK_RUN",
                actual: config.max_click_len as u64,
                max: MAX_CLICK_RUN as u64,
            });
        }
        Ok(Self {
            config: DeClickerConfig {
                threshold_sigma,
                mad_floor,
                window_size: config.window_size,
                max_click_len: config.max_click_len,
            },
            last_repaired_samples: 0,
        })
    }

    /// Configured parameters.
    #[inline]
    pub fn config(&self) -> DeClickerConfig {
        self.config
    }

    /// Number of samples repaired during the most recent successful call.
    #[inline]
    pub fn last_repaired_samples(&self) -> usize {
        self.last_repaired_samples
    }

    /// Process a mono slice, returning a de-clicked buffer (atomic on error).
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
        if n < 5 {
            let mut staged = Vec::with_capacity(n);
            for &raw in samples.iter() {
                budget.charge(1)?;
                staged.push(flush_denormal_unchecked(raw));
            }
            samples.copy_from_slice(&staged);
            self.last_repaired_samples = 0;
            return Ok(());
        }

        let w = self.config.window_size;
        let half = w / 2;
        let eff_w = w.min(n);
        let mut win_d = SlidingMedianMad::new(eff_w);
        let diff_at = |idx: usize| -> f64 {
            if idx == 0 {
                flush_denormal_unchecked(samples[1]) - flush_denormal_unchecked(samples[0])
            } else {
                flush_denormal_unchecked(samples[idx]) - flush_denormal_unchecked(samples[idx - 1])
            }
        };

        for j in 0..eff_w {
            budget.charge(1)?;
            win_d.push(diff_at(j));
        }

        budget.charge(n as u64)?;
        let mut flagged = vec![false; n];
        let mut detrended = [0.0_f64; MAX_CLICK_WINDOW];
        let mut devs = [0.0_f64; MAX_CLICK_WINDOW];

        for i in 0..n {
            let (lo, hi) = if n <= w || i <= half {
                (0, eff_w - 1)
            } else if i + half < n {
                let hi = i + half;
                win_d.push(diff_at(hi));
                (i - half, hi)
            } else {
                (n - eff_w, n - 1)
            };

            let (slope, _) = win_d.median_and_mad();
            let m = hi - lo + 1;
            budget.charge(m as u64)?;

            for (slot, (j, &raw)) in detrended[..m]
                .iter_mut()
                .zip(samples[lo..=hi].iter().enumerate())
            {
                let global_j = lo + j;
                let offset = (global_j as f64) - (i as f64);
                *slot = flush_denormal_unchecked(raw) - slope * offset;
            }

            let mid = m / 2;
            let med = if m % 2 == 1 {
                *detrended[..m]
                    .select_nth_unstable_by(mid, |a, b| a.total_cmp(b))
                    .1
            } else {
                let hi_v = *detrended[..m]
                    .select_nth_unstable_by(mid, |a, b| a.total_cmp(b))
                    .1;
                let lo_v = *detrended[..mid]
                    .select_nth_unstable_by(mid - 1, |a, b| a.total_cmp(b))
                    .1;
                0.5 * (lo_v + hi_v)
            };

            for (d_slot, &v) in devs[..m].iter_mut().zip(detrended[..m].iter()) {
                *d_slot = (v - med).abs();
            }
            let mad = if m % 2 == 1 {
                *devs[..m]
                    .select_nth_unstable_by(mid, |a, b| a.total_cmp(b))
                    .1
            } else {
                let hi_v = *devs[..m]
                    .select_nth_unstable_by(mid, |a, b| a.total_cmp(b))
                    .1;
                let lo_v = *devs[..mid]
                    .select_nth_unstable_by(mid - 1, |a, b| a.total_cmp(b))
                    .1;
                0.5 * (lo_v + hi_v)
            };

            let scale = 1.4826 * mad + self.config.mad_floor;
            let x = flush_denormal_unchecked(samples[i]);
            if (x - med).abs() > self.config.threshold_sigma * scale {
                flagged[i] = true;
            }
        }

        // Copy and repair contiguous flagged runs of length <= max_click_len.
        budget.charge(n as u64)?;
        let mut staged: Vec<f64> = samples
            .iter()
            .map(|&s| flush_denormal_unchecked(s))
            .collect();
        let mut repaired_count = 0usize;
        let mut idx = 0usize;
        while idx < n {
            budget.charge(1)?;
            if !flagged[idx] {
                idx += 1;
                continue;
            }
            let start = idx;
            while idx < n && flagged[idx] {
                budget.charge(1)?;
                idx += 1;
            }
            let end = idx;
            let run_len = end - start;
            if run_len > self.config.max_click_len {
                continue;
            }

            if start > 0 && end < n {
                let y0 = flush_denormal_unchecked(samples[start - 1]);
                let y1 = flush_denormal_unchecked(samples[end]);
                let m0 = if start >= 2 && !flagged[start - 2] {
                    y0 - flush_denormal_unchecked(samples[start - 2])
                } else {
                    0.0
                };
                let m1 = if end + 1 < n && !flagged[end + 1] {
                    flush_denormal_unchecked(samples[end + 1]) - y1
                } else {
                    0.0
                };
                let l_span = (run_len + 1) as f64;
                let margin = 0.5 * (y1 - y0).abs() + m0.abs().max(m1.abs());
                let lo_clamp = y0.min(y1) - margin;
                let hi_clamp = y0.max(y1) + margin;

                for (k, slot) in staged[start..end].iter_mut().enumerate() {
                    budget.charge(1)?;
                    let t = ((k + 1) as f64) / l_span;
                    let t2 = t * t;
                    let t3 = t2 * t;
                    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                    let h10 = t3 - 2.0 * t2 + t;
                    let h01 = -2.0 * t3 + 3.0 * t2;
                    let h11 = t3 - t2;
                    let val = (h00 * y0 + h10 * (l_span * m0) + h01 * y1 + h11 * (l_span * m1))
                        .clamp(lo_clamp, hi_clamp);
                    *slot = finish_output_sample(val)?;
                    repaired_count += 1;
                }
            } else if end < n {
                let anchor = finish_output_sample(flush_denormal_unchecked(samples[end]))?;
                for slot in &mut staged[start..end] {
                    budget.charge(1)?;
                    *slot = anchor;
                    repaired_count += 1;
                }
            } else if start > 0 {
                let anchor = finish_output_sample(flush_denormal_unchecked(samples[start - 1]))?;
                for slot in &mut staged[start..end] {
                    budget.charge(1)?;
                    *slot = anchor;
                    repaired_count += 1;
                }
            }
        }

        self.last_repaired_samples = repaired_count;
        samples.copy_from_slice(&staged);
        Ok(())
    }
}
