//! Strictly iterative MPE/CC curve thinning (Ramer-Douglas-Peucker) and
//! bounded interpolation (`AUD09`).
//!
//! - **Zero Recursion (CWE-674)**: Uses an explicit heap-allocated segment stack.
//! - **Bounded Loops & Work (CWE-835 / CWE-400 / CWE-407)**: Enforces
//!   `steps < 2 * points.len()` via [`rdp_step_budget_nat`] and charges every
//!   perpendicular-distance scan to `&mut WorkBudget`, causing adversarial
//!   `O(N^2)` staircases to fail closed deterministically.
//! - **Zero Division Guard (CWE-369)**: Handles coincident or vertical endpoint
//!   ticks (`dx == 0`) cleanly without division by zero.

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_f64, validate_finite_range, validate_tick, MidiEditError, MAX_CURVE_POINTS,
    MAX_CURVE_VALUE, MAX_INTERP_POINTS, MAX_TICK, SUBNORMAL_THRESHOLD,
};
use crate::warrant_ops::rdp_step_budget_nat;

/// A single tick-indexed control/MPE automation curve point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    /// Absolute tick (`0..=MAX_TICK`).
    pub tick: u64,
    /// Control value (`[-MAX_CURVE_VALUE, MAX_CURVE_VALUE]`, finite, FTZ canonicalized).
    pub value: f64,
}

impl CurvePoint {
    /// Construct and validate a [`CurvePoint`].
    pub fn new(tick: u64, value: f64) -> Result<Self, MidiEditError> {
        let tick = validate_tick("tick", tick)?;
        let value = validate_finite_range("value", value, -MAX_CURVE_VALUE, MAX_CURVE_VALUE)?;
        Ok(Self { tick, value })
    }
}

/// Interpolation kernel for resampling or evaluating MPE/CC curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CurveInterpolation {
    /// Piecewise linear interpolation.
    Linear,
    /// Cubic Hermite smoothstep (`3t^2 - 2t^3`) easing between knots.
    Smoothstep,
    /// Clamped Catmull-Rom cubic spline across neighboring control knots.
    CubicCatmullRom,
}

fn validate_curve_points(
    points: &[CurvePoint],
    strictly_increasing: bool,
    budget: &mut WorkBudget,
) -> Result<Vec<CurvePoint>, MidiEditError> {
    if points.is_empty() {
        return Err(MidiEditError::InvalidParameter {
            field: "points",
            reason: "curve must contain at least 1 point".to_string(),
        });
    }
    if points.len() > MAX_CURVE_POINTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_CURVE_POINTS",
            actual: points.len() as u64,
            max: MAX_CURVE_POINTS as u64,
        });
    }
    let mut out = budget.alloc_vec::<CurvePoint>(points.len(), points.len() as u64)?;
    for (idx, p) in points.iter().enumerate() {
        let valid = CurvePoint::new(p.tick, p.value)?;
        if idx > 0 {
            let prev = out[idx - 1].tick;
            if strictly_increasing && valid.tick <= prev {
                return Err(MidiEditError::InvalidParameter {
                    field: "points",
                    reason: format!(
                        "curve ticks must be strictly increasing at index {idx}: {} <= {prev}",
                        valid.tick
                    ),
                });
            }
            if !strictly_increasing && valid.tick < prev {
                return Err(MidiEditError::InvalidParameter {
                    field: "points",
                    reason: format!(
                        "curve ticks must be monotonic non-decreasing at index {idx}: {} < {prev}",
                        valid.tick
                    ),
                });
            }
        }
        out.push(valid);
    }
    Ok(out)
}

/// Compute perpendicular distance from point `p` to segment `(a, b)`.
///
/// Guards against zero-length / vertical segments (`dx == 0`, **CWE-369**).
#[inline]
fn perpendicular_distance(p: CurvePoint, a: CurvePoint, b: CurvePoint) -> f64 {
    let dx = (b.tick - a.tick) as f64;
    let dy = b.value - a.value;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= SUBNORMAL_THRESHOLD {
        let px = (p.tick.abs_diff(a.tick)) as f64;
        let py = p.value - a.value;
        return (px * px + py * py).sqrt();
    }
    let px = (p.tick - a.tick) as f64;
    let py = p.value - a.value;
    let cross = (dy * px - dx * py).abs();
    cross / len_sq.sqrt()
}

/// Thin an MPE/CC curve using strictly **iterative** stack-based Ramer-Douglas-Peucker
/// (**CWE-674 / CWE-835**).
///
/// Guarantees:
/// - Preserves endpoints `points[0]` and `points[len - 1]`.
/// - Every dropped interior point lies within perpendicular distance `<= epsilon`
///   of the line segment connecting its enclosing kept points.
/// - Inner distance loop charges `&mut WorkBudget` so pathological `O(N^2)`
///   inputs fail closed deterministically with `WorkBudgetExhausted`.
pub fn thin_curve_rdp(
    points: &[CurvePoint],
    epsilon: f64,
    budget: &mut WorkBudget,
) -> Result<Vec<CurvePoint>, MidiEditError> {
    let eps = validate_finite_range("epsilon", epsilon, 0.0, MAX_CURVE_VALUE)?;
    let valid = validate_curve_points(points, false, budget)?;
    let n = valid.len();
    if n <= 2 {
        return Ok(valid);
    }

    let mut keep = budget.alloc_vec::<bool>(n, n as u64)?;
    keep.resize(n, false);
    keep[0] = true;
    keep[n - 1] = true;

    let mut stack = budget.alloc_vec::<(usize, usize)>(n, 0)?;
    stack.push((0, n - 1));

    let mut steps = 0usize;
    while let Some((lo, hi)) = stack.pop() {
        let next_steps = rdp_step_budget_nat(n as u128, steps as u128, stack.len() as u128)?;
        steps = next_steps as usize;

        if hi <= lo + 1 {
            continue;
        }
        let interior = (hi - lo - 1) as u64;
        budget.charge(interior)?;

        let a = valid[lo];
        let b = valid[hi];
        let mut best_idx = lo + 1;
        let mut max_dist = -1.0f64;

        for (idx, &pt) in valid.iter().enumerate().take(hi).skip(lo + 1) {
            let d = perpendicular_distance(pt, a, b);
            if d > max_dist {
                max_dist = d;
                best_idx = idx;
            }
        }

        if max_dist > eps {
            keep[best_idx] = true;
            if stack.len() + 2 > n {
                return Err(MidiEditError::OutOfBounds {
                    context: "RDP stack capacity exceeded",
                });
            }
            stack.push((lo, best_idx));
            stack.push((best_idx, hi));
        }
    }

    let kept_count = keep.iter().filter(|&&k| k).count();
    let mut out = budget.alloc_vec::<CurvePoint>(kept_count, kept_count as u64)?;
    for (idx, &flag) in keep.iter().enumerate() {
        if flag {
            out.push(valid[idx]);
        }
    }
    Ok(out)
}

/// Evaluate a curve at explicit `sample_ticks` using `Linear`, `Smoothstep`, or
/// `CubicCatmullRom` interpolation.
pub fn interpolate_curve(
    points: &[CurvePoint],
    sample_ticks: &[u64],
    kind: CurveInterpolation,
    budget: &mut WorkBudget,
) -> Result<Vec<CurvePoint>, MidiEditError> {
    let valid = validate_curve_points(points, true, budget)?;
    interpolate_validated_curve(&valid, sample_ticks, kind, budget)
}

fn interpolate_validated_curve(
    valid: &[CurvePoint],
    sample_ticks: &[u64],
    kind: CurveInterpolation,
    budget: &mut WorkBudget,
) -> Result<Vec<CurvePoint>, MidiEditError> {
    if sample_ticks.len() > MAX_INTERP_POINTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_INTERP_POINTS",
            actual: sample_ticks.len() as u64,
            max: MAX_INTERP_POINTS as u64,
        });
    }

    let log_cost = (usize::BITS - valid.len().leading_zeros()) as u64 + 1;
    let work_cost = (sample_ticks.len() as u64)
        .checked_mul(log_cost)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "interpolate_curve work_cost",
        })?;
    let mut out = budget.alloc_vec::<CurvePoint>(sample_ticks.len(), work_cost)?;

    let n = valid.len();
    for &tick in sample_ticks {
        let tick = validate_tick("sample_tick", tick)?;
        let val = if n == 1 || tick <= valid[0].tick {
            valid[0].value
        } else if tick >= valid[n - 1].tick {
            valid[n - 1].value
        } else {
            let right_idx = valid.partition_point(|p| p.tick <= tick);
            let i0 = right_idx.saturating_sub(1);
            let i1 = right_idx.min(n - 1);
            if i0 == i1 || valid[i1].tick == valid[i0].tick {
                valid[i0].value
            } else {
                let span = (valid[i1].tick - valid[i0].tick) as f64;
                let t = ((tick - valid[i0].tick) as f64 / span).clamp(0.0, 1.0);
                let y0 = valid[i0].value;
                let y1 = valid[i1].value;
                match kind {
                    CurveInterpolation::Linear => y0 + (y1 - y0) * t,
                    CurveInterpolation::Smoothstep => {
                        let s = t * t * (3.0 - 2.0 * t);
                        y0 + (y1 - y0) * s
                    }
                    CurveInterpolation::CubicCatmullRom => {
                        let ym1 = valid[i0.saturating_sub(1)].value;
                        let y2 = valid[(i1 + 1).min(n - 1)].value;
                        let t2 = t * t;
                        let t3 = t2 * t;
                        0.5 * ((2.0 * y0)
                            + (-ym1 + y1) * t
                            + (2.0 * ym1 - 5.0 * y0 + 4.0 * y1 - y2) * t2
                            + (-ym1 + 3.0 * y0 - 3.0 * y1 + y2) * t3)
                    }
                }
            }
        };
        let canon = canonicalize_f64("interpolated_value", val)?;
        let clamped = canon.clamp(-MAX_CURVE_VALUE, MAX_CURVE_VALUE);
        out.push(CurvePoint::new(tick, clamped)?);
    }

    Ok(out)
}

/// Uniformly resample a curve between `points[0].tick` and `points.last().tick`
/// every `step_ticks` (`>= 1`), capped at `MAX_INTERP_POINTS`.
pub fn resample_curve_uniform(
    points: &[CurvePoint],
    step_ticks: u64,
    kind: CurveInterpolation,
    budget: &mut WorkBudget,
) -> Result<Vec<CurvePoint>, MidiEditError> {
    if step_ticks == 0 {
        return Err(MidiEditError::ZeroDivision {
            field: "step_ticks",
        });
    }
    let step_ticks = validate_tick("step_ticks", step_ticks)?;
    let valid = validate_curve_points(points, true, budget)?;
    let first = valid[0].tick;
    let last = valid[valid.len() - 1].tick;
    let span = last - first;
    let count = (span / step_ticks)
        .checked_add(1)
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "resample_curve_uniform count",
        })?;
    if count > MAX_INTERP_POINTS as u64 {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_INTERP_POINTS",
            actual: count,
            max: MAX_INTERP_POINTS as u64,
        });
    }
    let count_usize = count as usize;
    let mut ticks = budget.alloc_vec::<u64>(count_usize, count)?;
    for i in 0..count_usize {
        let t = first
            .checked_add((i as u64) * step_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "resample_curve_uniform tick",
            })?;
        if t > MAX_TICK {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_TICK",
                actual: t,
                max: MAX_TICK,
            });
        }
        ticks.push(t);
    }
    interpolate_validated_curve(&valid, &ticks, kind, budget)
}
