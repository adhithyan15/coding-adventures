"""Curve shaping and deterministic SplitMix64 PRNG primitives (`DAW01`)."""

from __future__ import annotations

import math
from enum import Enum

from daw_envelope_lfo.error import (
    U64_MAX,
    _flush_denormal_unchecked,
    validate_int_range,
)

_CURVE_K: float = 4.0


class CurveShape(Enum):
    """Shaping curvature applied to normalized stage progress ``u in [0.0, 1.0]``."""

    LINEAR = "Linear"
    EXPONENTIAL = "Exponential"
    LOGARITHMIC = "Logarithmic"


def shape_unit(u: float, curve: CurveShape) -> float:
    """Evaluate a ``CurveShape`` over normalized progress ``u in [0.0, 1.0]``."""
    if not isinstance(curve, CurveShape):
        return 0.0
    if isinstance(u, bool) or not isinstance(u, int | float):
        return 0.0
    try:
        fu = float(u)
    except OverflowError:
        return 0.0
    if not math.isfinite(fu):
        return 0.0
    t = min(max(fu, 0.0), 1.0)
    if curve is CurveShape.LINEAR:
        raw = t
    elif curve is CurveShape.EXPONENTIAL:
        denom = math.expm1(_CURVE_K)
        raw = math.expm1(_CURVE_K * t) / denom
    else:
        denom = 1.0 - math.exp(-_CURVE_K)
        raw = (1.0 - math.exp(-_CURVE_K * t)) / denom
    return _flush_denormal_unchecked(min(max(raw, 0.0), 1.0))


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG used by Sample-and-Hold LFOs."""

    def __init__(self, seed: int) -> None:
        self.state: int = validate_int_range("seed", seed, 0, U64_MAX)

    def next_u64(self) -> int:
        """Advance state and return the next 64-bit unsigned integer."""
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return (z ^ (z >> 31)) & U64_MAX

    def next_bipolar_f64(self) -> float:
        """Return a uniform bipolar sample in ``[-1.0, 1.0)``."""
        bits = self.next_u64() >> 11
        unit = bits / float(1 << 53)
        return _flush_denormal_unchecked((unit * 2.0) - 1.0)
