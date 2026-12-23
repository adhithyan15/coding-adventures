//! Sample-accurate parameter automation curves (`AUD08`).
//!
//! Breakpoints are stored in monotonic non-decreasing integer sample order up to
//! [`MAX_AUTOMATION_POINTS`] (`65_536`) per [`AutomationLane`]. Supported
//! segment interpolation curves:
//!
//! - [`AutomationCurve::Step`]: sample-and-hold on `[p0.sample_pos, p1.sample_pos)`.
//! - [`AutomationCurve::Linear`]: exact normalized ramp between endpoints.
//! - [`AutomationCurve::Exponential`]: safe-clamped zero-crossing-safe normalized
//!   exponential curve `(exp(k * u) - 1) / (exp(k) - 1)`.
//! - [`AutomationCurve::Logarithmic`]: safe-clamped zero-crossing-safe normalized
//!   logarithmic curve `ln(1 + k * u) / ln(1 + k)`.
//! - [`AutomationCurve::CubicBezier`]: `(x1, y1, x2, y2)` in `[0.0, 1.0]^4`,
//!   solving `x(t) = u` iteratively via Newton-Raphson with bracketed bisection
//!   fallback capped at [`MAX_BEZIER_ITERATIONS`] (`64`, **CWE-835**).

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_f64, checked_alloc_bytes, flush_ftz_f64, AllocTracker, RoutingError,
    MAX_AUTOMATION_POINTS, MAX_AUTOMATION_VALUE, MAX_BEZIER_ITERATIONS, MAX_RENDER_BLOCK_FRAMES,
};
use crate::warrant_ops::validate_automation_segment_u64;

const EXP_CLAMP_MAX: f64 = 20.0;
const LOG_CLAMP_MAX: f64 = 100.0;
const CURVE_EPS: f64 = 1.0e-6;
const BEZIER_TOLERANCE: f64 = 1.0e-12;

/// Interpolation curve applied from an [`AutomationPoint`] to its successor.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum AutomationCurve {
    /// Hold the starting breakpoint value until the next breakpoint sample.
    Step,
    /// Linear ramp between adjacent breakpoints.
    #[default]
    Linear,
    /// Normalized exponential curve (`steepness` finite, safe-clamped to `[-20.0, 20.0]`).
    Exponential {
        /// Curve steepness (`> 0` convex, `< 0` concave, `~0` linear).
        steepness: f64,
    },
    /// Normalized logarithmic curve (`steepness` finite `>= 0.0`, safe-clamped to `[0.0, 100.0]`).
    Logarithmic {
        /// Logarithmic steepness (`>= 0.0`).
        steepness: f64,
    },
    /// Normalized cubic Bezier easing curve with control points `(x1, y1)` and `(x2, y2)` in `[0.0, 1.0]`.
    CubicBezier {
        /// First control point X in `[0.0, 1.0]`.
        x1: f64,
        /// First control point Y in `[0.0, 1.0]`.
        y1: f64,
        /// Second control point X in `[0.0, 1.0]`.
        x2: f64,
        /// Second control point Y in `[0.0, 1.0]`.
        y2: f64,
    },
}

impl AutomationCurve {
    /// Validate and canonicalize curve parameters, rejecting non-finite `NaN` /
    /// `±Inf` and out-of-domain control points (**CWE-20**).
    pub fn validated(self) -> Result<Self, RoutingError> {
        match self {
            Self::Step => Ok(Self::Step),
            Self::Linear => Ok(Self::Linear),
            Self::Exponential { steepness } => {
                if !steepness.is_finite() {
                    return Err(RoutingError::InvalidParameter {
                        field: "steepness",
                        reason: format!("must be finite, got {steepness}"),
                    });
                }
                let clamped = flush_ftz_f64(steepness.clamp(-EXP_CLAMP_MAX, EXP_CLAMP_MAX))?;
                Ok(Self::Exponential { steepness: clamped })
            }
            Self::Logarithmic { steepness } => {
                if !steepness.is_finite() {
                    return Err(RoutingError::InvalidParameter {
                        field: "steepness",
                        reason: format!("must be finite, got {steepness}"),
                    });
                }
                if steepness < 0.0 {
                    return Err(RoutingError::InvalidParameter {
                        field: "steepness",
                        reason: format!("logarithmic steepness must be >= 0.0, got {steepness}"),
                    });
                }
                let clamped = flush_ftz_f64(steepness.min(LOG_CLAMP_MAX))?;
                Ok(Self::Logarithmic { steepness: clamped })
            }
            Self::CubicBezier { x1, y1, x2, y2 } => {
                let cx1 = validate_unit_coord("x1", x1)?;
                let cy1 = validate_unit_coord("y1", y1)?;
                let cx2 = validate_unit_coord("x2", x2)?;
                let cy2 = validate_unit_coord("y2", y2)?;
                Ok(Self::CubicBezier {
                    x1: cx1,
                    y1: cy1,
                    x2: cx2,
                    y2: cy2,
                })
            }
        }
    }
}

#[inline]
fn validate_unit_coord(field: &'static str, v: f64) -> Result<f64, RoutingError> {
    if !v.is_finite() {
        return Err(RoutingError::InvalidParameter {
            field,
            reason: format!("must be finite, got {v}"),
        });
    }
    if !(0.0..=1.0).contains(&v) {
        return Err(RoutingError::InvalidParameter {
            field,
            reason: format!("Bezier coordinate must lie in [0.0, 1.0], got {v}"),
        });
    }
    flush_ftz_f64(v)
}

/// Single breakpoint inside an [`AutomationLane`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutomationPoint {
    /// Sample position (`>= 0`, monotonic non-decreasing across a lane).
    pub sample_pos: u64,
    /// Finite FTZ-canonicalized target value (`|value| <= MAX_AUTOMATION_VALUE`).
    pub value: f64,
    /// Curve law governing the segment starting at this breakpoint.
    pub curve: AutomationCurve,
}

impl AutomationPoint {
    /// Construct and validate a new [`AutomationPoint`].
    pub fn new(sample_pos: u64, value: f64, curve: AutomationCurve) -> Result<Self, RoutingError> {
        let value = canonicalize_f64("value", value, MAX_AUTOMATION_VALUE)?;
        let curve = curve.validated()?;
        Ok(Self {
            sample_pos,
            value,
            curve,
        })
    }
}

/// Sample-accurate parameter automation lane bounded by [`MAX_AUTOMATION_POINTS`]
/// and [`MAX_ALLOC_BYTES`](crate::error::MAX_ALLOC_BYTES).
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationLane {
    default_value: f64,
    points: Vec<AutomationPoint>,
    bezier_count: usize,
    allocated_bytes: usize,
}

impl AutomationLane {
    /// Create an empty [`AutomationLane`] evaluating to `default_value`.
    pub fn new(default_value: f64) -> Result<Self, RoutingError> {
        let default_value = canonicalize_f64("default_value", default_value, MAX_AUTOMATION_VALUE)?;
        Ok(Self {
            default_value,
            points: Vec::new(),
            bezier_count: 0,
            allocated_bytes: 0,
        })
    }

    /// Construct an [`AutomationLane`] from monotonic breakpoints while charging `budget`.
    pub fn from_points(
        default_value: f64,
        points: &[AutomationPoint],
        budget: &mut WorkBudget,
    ) -> Result<Self, RoutingError> {
        Self::build_from_points(default_value, points, budget, None)
    }

    /// Construct a tracked [`AutomationLane`] from monotonic breakpoints.
    pub fn from_points_tracked(
        default_value: f64,
        points: &[AutomationPoint],
        budget: &mut WorkBudget,
        alloc: &mut AllocTracker,
    ) -> Result<Self, RoutingError> {
        Self::build_from_points(default_value, points, budget, Some(alloc))
    }

    fn build_from_points(
        default_value: f64,
        points: &[AutomationPoint],
        budget: &mut WorkBudget,
        alloc: Option<&mut AllocTracker>,
    ) -> Result<Self, RoutingError> {
        let default_value = canonicalize_f64("default_value", default_value, MAX_AUTOMATION_VALUE)?;
        if points.len() > MAX_AUTOMATION_POINTS {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_AUTOMATION_POINTS",
                actual: points.len() as u64,
                max: MAX_AUTOMATION_POINTS as u64,
            });
        }
        let bytes = checked_alloc_bytes(
            points.len(),
            std::mem::size_of::<AutomationPoint>(),
            "automation points",
        )?;
        let needed = (points.len() as u64).max(1);
        budget.check_available(needed)?;
        if let Some(ref tracker) = alloc {
            tracker.check_reserve(bytes)?;
        }

        if points.is_empty() {
            budget.charge(1)?;
            return Ok(Self {
                default_value,
                points: Vec::new(),
                bezier_count: 0,
                allocated_bytes: 0,
            });
        }

        let mut clean = Vec::with_capacity(points.len());
        let mut prev_sample: Option<u64> = None;
        let mut bezier_count = 0usize;
        for (idx, p) in points.iter().enumerate() {
            budget.charge(1)?;
            let cp = AutomationPoint::new(p.sample_pos, p.value, p.curve)?;
            if let Some(prev) = prev_sample {
                if cp.sample_pos < prev {
                    return Err(RoutingError::InvalidParameter {
                        field: "sample_pos",
                        reason: format!(
                            "non-monotonic sample position at index {idx}: {} < {prev}",
                            cp.sample_pos
                        ),
                    });
                }
            }
            if matches!(cp.curve, AutomationCurve::CubicBezier { .. }) {
                bezier_count += 1;
            }
            prev_sample = Some(cp.sample_pos);
            clean.push(cp);
        }

        if let Some(tracker) = alloc {
            tracker.reserve(bytes)?;
        }

        Ok(Self {
            default_value,
            points: clean,
            bezier_count,
            allocated_bytes: bytes,
        })
    }

    /// Default value emitted when the lane contains zero breakpoints.
    #[inline]
    pub const fn default_value(&self) -> f64 {
        self.default_value
    }

    /// Validated breakpoints in monotonic non-decreasing sample order.
    #[inline]
    pub fn points(&self) -> &[AutomationPoint] {
        &self.points
    }

    /// Tracked heap bytes currently used by stored breakpoints.
    #[inline]
    pub const fn allocated_bytes(&self) -> usize {
        self.allocated_bytes
    }

    /// Append one validated breakpoint atomically.
    pub fn add_point(&mut self, point: AutomationPoint) -> Result<(), RoutingError> {
        self.add_point_inner(point, None)
    }

    /// Append one validated breakpoint atomically while updating `alloc`.
    pub fn add_point_tracked(
        &mut self,
        point: AutomationPoint,
        alloc: &mut AllocTracker,
    ) -> Result<(), RoutingError> {
        self.add_point_inner(point, Some(alloc))
    }

    fn add_point_inner(
        &mut self,
        point: AutomationPoint,
        alloc: Option<&mut AllocTracker>,
    ) -> Result<(), RoutingError> {
        if self.points.len() >= MAX_AUTOMATION_POINTS {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_AUTOMATION_POINTS",
                actual: self.points.len() as u64 + 1,
                max: MAX_AUTOMATION_POINTS as u64,
            });
        }
        let cp = AutomationPoint::new(point.sample_pos, point.value, point.curve)?;
        if let Some(last) = self.points.last() {
            if cp.sample_pos < last.sample_pos {
                return Err(RoutingError::InvalidParameter {
                    field: "sample_pos",
                    reason: format!(
                        "non-monotonic sample position {} < {}",
                        cp.sample_pos, last.sample_pos
                    ),
                });
            }
        }
        let next_bytes = checked_alloc_bytes(
            self.points.len() + 1,
            std::mem::size_of::<AutomationPoint>(),
            "automation points",
        )?;
        let delta = next_bytes.saturating_sub(self.allocated_bytes);
        if let Some(tracker) = alloc {
            tracker.reserve(delta)?;
        }
        if matches!(cp.curve, AutomationCurve::CubicBezier { .. }) {
            self.bezier_count += 1;
        }
        self.points.push(cp);
        self.allocated_bytes = next_bytes;
        Ok(())
    }

    /// Clear all breakpoints without releasing external tracking unless requested.
    pub fn clear(&mut self) {
        self.points.clear();
        self.bezier_count = 0;
        self.allocated_bytes = 0;
    }

    /// Release tracked allocation bytes and clear breakpoints.
    pub fn release_tracked(&mut self, alloc: &mut AllocTracker) {
        alloc.release(self.allocated_bytes);
        self.clear();
    }

    /// Evaluate the lane at exact integer `sample_pos`, charging binary-search
    /// steps and actual `CubicBezier` solver iterations to `budget`.
    pub fn evaluate_at(
        &self,
        sample_pos: u64,
        budget: &mut WorkBudget,
    ) -> Result<f64, RoutingError> {
        if self.points.is_empty() {
            budget.check_available(1)?;
            budget.charge(1)?;
            return Ok(self.default_value);
        }
        let search_cost = Self::bsearch_cost(self.points.len());
        budget.check_available(search_cost)?;
        budget.charge(search_cost)?;

        let seg_idx = self.points.partition_point(|p| p.sample_pos <= sample_pos);
        self.eval_with_seg_idx(sample_pos, seg_idx, Some(budget))
    }

    /// Fill `out` with sample-accurate values over `[start_sample, start_sample + out.len())`.
    ///
    /// - Validates `out.len() <= MAX_RENDER_BLOCK_FRAMES` and checked `u64` end sample.
    /// - Checks upfront `WorkBudget` (binary-search steps, segment advances, and
    ///   worst-case `CubicBezier` cost) before mutating `out`, while charging
    ///   actual binary-search steps, segment advances, and Newton/bisection iterations.
    /// - Leaves `out` completely untouched on any `Err`.
    pub fn evaluate_range(
        &self,
        start_sample: u64,
        out: &mut [f64],
        budget: &mut WorkBudget,
    ) -> Result<(), RoutingError> {
        if out.len() > MAX_RENDER_BLOCK_FRAMES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_RENDER_BLOCK_FRAMES",
                actual: out.len() as u64,
                max: MAX_RENDER_BLOCK_FRAMES as u64,
            });
        }
        let end_sample = start_sample
            .checked_add(out.len() as u64)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "automation evaluate_range end sample",
            })?;

        if out.is_empty() {
            budget.check_available(1)?;
            budget.charge(1)?;
            return Ok(());
        }
        if self.points.is_empty() {
            let total = out.len() as u64;
            budget.check_available(total)?;
            budget.charge(total)?;
            out.fill(self.default_value);
            return Ok(());
        }

        let search_cost = Self::bsearch_cost(self.points.len());
        let min_needed = (search_cost * 2)
            .checked_add(out.len() as u64)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "automation range minimum work cost",
            })?;
        budget.check_available(min_needed)?;

        // Charge two binary searches to bound exact segment advances in [start_sample, end_sample).
        budget.charge(search_cost)?;
        let mut seg_idx = self.points.partition_point(|p| p.sample_pos <= start_sample);
        budget.charge(search_cost)?;
        let end_seg_idx = self.points.partition_point(|p| p.sample_pos < end_sample);
        let seg_advances = end_seg_idx.saturating_sub(seg_idx) as u64;

        let per_sample_worst = if self.bezier_count > 0 {
            1 + (MAX_BEZIER_ITERATIONS as u64)
        } else {
            1
        };
        let remaining_worst = (out.len() as u64)
            .checked_mul(per_sample_worst)
            .and_then(|v| v.checked_add(seg_advances))
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "automation range worst-case work cost",
            })?;
        budget.check_available(remaining_worst)?;

        for (i, slot) in out.iter_mut().enumerate() {
            let sample = start_sample + (i as u64);
            while seg_idx < self.points.len() && self.points[seg_idx].sample_pos <= sample {
                budget.charge(1)?;
                seg_idx += 1;
            }
            *slot = self.eval_with_seg_idx(sample, seg_idx, Some(budget))?;
        }
        Ok(())
    }

    #[inline]
    fn bsearch_cost(points_len: usize) -> u64 {
        ((usize::BITS - points_len.leading_zeros()) as u64).max(1)
    }

    fn eval_with_seg_idx(
        &self,
        sample_pos: u64,
        seg_idx: usize,
        mut budget: Option<&mut WorkBudget>,
    ) -> Result<f64, RoutingError> {
        if self.points.is_empty() {
            if let Some(ref mut b) = budget {
                b.charge(1)?;
            }
            return Ok(self.default_value);
        }
        if seg_idx == 0 {
            if let Some(ref mut b) = budget {
                b.charge(1)?;
            }
            return Ok(self.points[0].value);
        }
        if seg_idx >= self.points.len() {
            if let Some(ref mut b) = budget {
                b.charge(1)?;
            }
            return Ok(self.points[self.points.len() - 1].value);
        }
        let p0 = self.points[seg_idx - 1];
        let p1 = self.points[seg_idx];
        // Because `seg_idx = partition_point(|p| p.sample_pos <= sample_pos)`,
        // we always have `p0.sample_pos <= sample_pos < p1.sample_pos`, so
        // `p1.sample_pos > p0.sample_pos`. Validate via Warrant helper as well.
        let span = validate_automation_segment_u64(
            p0.sample_pos,
            p1.sample_pos,
            sample_pos,
            self.points.len() as u64,
        )?;
        let u = ((span.offset as f64) / (span.segment_len as f64)).clamp(0.0, 1.0);
        interpolate_segment_budgeted(p0.value, p1.value, u, p0.curve, budget)
    }
}

/// Evaluate a normalized `[0.0, 1.0]` curve weight and interpolate `[v0, v1]`,
/// flushing subnormals/`-0.0` to `+0.0`.
pub fn interpolate_segment(
    v0: f64,
    v1: f64,
    u: f64,
    curve: AutomationCurve,
) -> Result<f64, RoutingError> {
    interpolate_segment_budgeted(v0, v1, u, curve, None)
}

fn interpolate_segment_budgeted(
    v0: f64,
    v1: f64,
    u: f64,
    curve: AutomationCurve,
    mut budget: Option<&mut WorkBudget>,
) -> Result<f64, RoutingError> {
    if let Some(ref mut b) = budget {
        b.charge(1)?;
    }
    let v0 = canonicalize_f64("v0", v0, MAX_AUTOMATION_VALUE)?;
    let v1 = canonicalize_f64("v1", v1, MAX_AUTOMATION_VALUE)?;
    let curve = curve.validated()?;
    if !u.is_finite() {
        return Err(RoutingError::InvalidParameter {
            field: "u",
            reason: format!("interpolation parameter must be finite, got {u}"),
        });
    }
    let u = u.clamp(0.0, 1.0);
    if u == 0.0 {
        return Ok(v0);
    }
    if u == 1.0 && !matches!(curve, AutomationCurve::Step) {
        return Ok(v1);
    }

    let w = match curve {
        AutomationCurve::Step => return Ok(v0),
        AutomationCurve::Linear => u,
        AutomationCurve::Exponential { steepness } => {
            if steepness.abs() < CURVE_EPS {
                u
            } else {
                let denom = steepness.exp_m1();
                if denom.abs() < 1.0e-15 || !denom.is_finite() {
                    u
                } else {
                    ((steepness * u).exp_m1() / denom).clamp(0.0, 1.0)
                }
            }
        }
        AutomationCurve::Logarithmic { steepness } => {
            if steepness < CURVE_EPS {
                u
            } else {
                let denom = steepness.ln_1p();
                if denom.abs() < 1.0e-15 || !denom.is_finite() {
                    u
                } else {
                    ((steepness * u).ln_1p() / denom).clamp(0.0, 1.0)
                }
            }
        }
        AutomationCurve::CubicBezier { x1, y1, x2, y2 } => {
            solve_cubic_bezier_budgeted(x1, y1, x2, y2, u, budget)?
        }
    };

    let interpolated = v0 + (v1 - v0) * w;
    let lo = v0.min(v1);
    let hi = v0.max(v1);
    flush_ftz_f64(interpolated.clamp(lo, hi))
}

/// Bounded iterative Newton-Raphson + bracketed bisection solver for cubic Bezier
/// `x(t) = u` over `t in [0.0, 1.0]`, capped at [`MAX_BEZIER_ITERATIONS`] (`64`, **CWE-835**).
fn solve_cubic_bezier_budgeted(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    u: f64,
    mut budget: Option<&mut WorkBudget>,
) -> Result<f64, RoutingError> {
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut t = u.clamp(0.0, 1.0);

    for _ in 0..MAX_BEZIER_ITERATIONS {
        if let Some(ref mut b) = budget {
            b.charge(1)?;
        }
        let omt = 1.0 - t;
        let omt2 = omt * omt;
        let t2 = t * t;
        let x = 3.0 * omt2 * t * x1 + 3.0 * omt * t2 * x2 + t2 * t;
        let err = x - u;
        if err.abs() <= BEZIER_TOLERANCE {
            break;
        }
        if err < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let dx = 3.0 * omt2 * x1 + 6.0 * omt * t * (x2 - x1) + 3.0 * t2 * (1.0 - x2);
        let newton = if dx.abs() > BEZIER_TOLERANCE {
            t - err / dx
        } else {
            f64::NAN
        };
        if newton.is_finite() && newton > lo && newton < hi {
            t = newton;
        } else {
            t = 0.5 * (lo + hi);
        }
    }

    let omt = 1.0 - t;
    let y = 3.0 * omt * omt * t * y1 + 3.0 * omt * t * t * y2 + t * t * t;
    Ok(y.clamp(0.0, 1.0))
}
