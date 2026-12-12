//! Curve shaping and deterministic SplitMix64 PRNG primitives (`DAW01`).

use crate::error::flush_denormal_unchecked;

/// Shaping curvature applied to normalized stage progress `u ∈ [0.0, 1.0]`.
///
/// Every curve is strictly increasing on `[0.0, 1.0]` with exact endpoints
/// `shape(0.0) == 0.0` and `shape(1.0) == 1.0`:
///
/// | Curve         | Formula ($k = 4.0$)                                  | Character                         |
/// |---------------|------------------------------------------------------|-----------------------------------|
/// | `Linear`      | $u$                                                  | Constant slope                    |
/// | `Exponential` | $(\exp(k u) - 1) / (\exp(k) - 1)$                    | Slow start, steep late transition |
/// | `Logarithmic` | $(1 - \exp(-k u)) / (1 - \exp(-k))$                  | Fast initial move, gentle tail    |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CurveShape {
    /// Constant-rate linear interpolation.
    #[default]
    Linear,
    /// Convex exponential progression.
    Exponential,
    /// Concave logarithmic progression.
    Logarithmic,
}

const CURVE_K: f64 = 4.0;

/// Evaluate a [`CurveShape`] over normalized progress `u ∈ [0.0, 1.0]`.
#[inline]
pub fn shape_unit(u: f64, curve: CurveShape) -> f64 {
    if !u.is_finite() {
        return 0.0;
    }
    let t = u.clamp(0.0, 1.0);
    let raw = match curve {
        CurveShape::Linear => t,
        CurveShape::Exponential => {
            let denom = CURVE_K.exp_m1();
            (CURVE_K * t).exp_m1() / denom
        }
        CurveShape::Logarithmic => {
            let denom = 1.0 - (-CURVE_K).exp();
            (1.0 - (-CURVE_K * t).exp()) / denom
        }
    };
    flush_denormal_unchecked(raw.clamp(0.0, 1.0))
}

/// Deterministic 64-bit SplitMix64 PRNG used by Sample-and-Hold LFOs.
///
/// Matches the canonical TF01 / `test-bootstrap` SplitMix64 constants:
/// - Gamma: `0x9e37_79b9_7f4a_7c15`
/// - Multipliers: `0xbf58_476d_1ce4_e5b9`, `0x94d0_49bb_1331_11eb`
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[inline]
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform bipolar sample in `[-1.0, 1.0)`.
    #[inline]
    pub(crate) fn next_bipolar_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        let unit = (bits as f64) / ((1u64 << 53) as f64);
        flush_denormal_unchecked((unit * 2.0) - 1.0)
    }
}
