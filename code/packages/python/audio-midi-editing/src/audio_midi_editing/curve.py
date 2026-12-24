"""Strictly iterative MPE/CC curve thinning (Ramer-Douglas-Peucker) and
bounded interpolation (``AUD09``).

- **Zero Recursion (CWE-674)**: Uses an explicit list-backed segment stack.
- **Bounded Loops & Work (CWE-835 / CWE-400 / CWE-407)**: Enforces
  ``steps < 2 * N`` via ``rdp_step_budget_nat`` and charges every interior
  distance scan directly to ``WorkBudget``.
- **Zero Division Guard (CWE-369)**: Handles coincident or vertical endpoint
  ticks (``dx == 0``) safely without division by zero.
"""

from __future__ import annotations

import bisect
import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    ELEMENT_BYTES_BOOL,
    ELEMENT_BYTES_CURVE_POINT,
    ELEMENT_BYTES_INDEX_PAIR,
    ELEMENT_BYTES_U64,
    MAX_CURVE_POINTS,
    MAX_CURVE_VALUE,
    MAX_INTERP_POINTS,
    SUBNORMAL_THRESHOLD,
    MidiEditError,
    canonicalize_f64,
    validate_finite_range,
    validate_sequence_bounds,
    validate_tick,
)
from audio_midi_editing.warrant_ops import rdp_step_budget_nat


@dataclass(frozen=True, slots=True)
class CurvePoint:
    """A single tick-indexed control/MPE automation curve point."""

    tick: int
    value: float

    def __post_init__(self) -> None:
        t = validate_tick("tick", self.tick)
        v = validate_finite_range(
            "value", self.value, -MAX_CURVE_VALUE, MAX_CURVE_VALUE
        )
        object.__setattr__(self, "tick", t)
        object.__setattr__(self, "value", v)

    @classmethod
    def new(cls, tick: int, value: float) -> CurvePoint:
        """Construct and validate a ``CurvePoint``."""
        return cls(tick=tick, value=value)


class CurveInterpolation(Enum):
    """Interpolation kernel for resampling or evaluating MPE/CC curves."""

    LINEAR = "Linear"
    SMOOTHSTEP = "Smoothstep"
    CUBIC_CATMULL_ROM = "CubicCatmullRom"

    Linear = LINEAR
    Smoothstep = SMOOTHSTEP
    CubicCatmullRom = CUBIC_CATMULL_ROM


def _validate_curve_points(
    points: Sequence[CurvePoint],
    strictly_increasing: bool,
    budget: WorkBudget,
) -> list[CurvePoint]:
    seq = validate_sequence_bounds(
        points, "MAX_CURVE_POINTS", MAX_CURVE_POINTS
    )
    if len(seq) == 0:
        raise MidiEditError.invalid_parameter(
            "points", "curve must contain at least 1 point"
        )
    budget.reserve_output(len(seq), ELEMENT_BYTES_CURVE_POINT, len(seq))
    out: list[CurvePoint] = []
    for idx, p in enumerate(seq):
        if not isinstance(p, CurvePoint):
            raise MidiEditError.invalid_parameter(
                f"points[{idx}]",
                f"expected CurvePoint, got {type(p).__name__}",
            )
        valid = CurvePoint(p.tick, p.value)
        if idx > 0:
            prev = out[idx - 1].tick
            if strictly_increasing and valid.tick <= prev:
                raise MidiEditError.invalid_parameter(
                    "points",
                    (
                        f"curve ticks must be strictly increasing at index "
                        f"{idx}: {valid.tick} <= {prev}"
                    ),
                )
            if not strictly_increasing and valid.tick < prev:
                raise MidiEditError.invalid_parameter(
                    "points",
                    (
                        f"curve ticks must be monotonic non-decreasing at index "
                        f"{idx}: {valid.tick} < {prev}"
                    ),
                )
        out.append(valid)
    return out


def _perpendicular_distance(
    p: CurvePoint, a: CurvePoint, b: CurvePoint
) -> float:
    dx = float(b.tick - a.tick)
    dy = b.value - a.value
    len_sq = dx * dx + dy * dy
    if len_sq <= SUBNORMAL_THRESHOLD:
        px = float(abs(p.tick - a.tick))
        py = p.value - a.value
        return math.hypot(px, py)
    px = float(p.tick - a.tick)
    py = p.value - a.value
    cross = abs(dy * px - dx * py)
    return cross / math.sqrt(len_sq)


def thin_curve_rdp(
    points: Sequence[CurvePoint],
    epsilon: float,
    budget: WorkBudget | None = None,
) -> list[CurvePoint]:
    """Thin an MPE/CC curve using strictly iterative stack-based RDP."""
    eps = validate_finite_range("epsilon", epsilon, 0.0, MAX_CURVE_VALUE)
    b = resolve_work_budget(budget)
    valid = _validate_curve_points(points, False, b)
    n = len(valid)
    if n <= 2:
        return valid

    b.reserve_output(n, ELEMENT_BYTES_BOOL, n)
    keep = [False] * n
    keep[0] = True
    keep[n - 1] = True

    b.reserve_output(n, ELEMENT_BYTES_INDEX_PAIR, 0)
    stack: list[tuple[int, int]] = [(0, n - 1)]

    steps = 0
    while stack:
        lo, hi = stack.pop()
        steps = rdp_step_budget_nat(n, steps, len(stack))

        if hi <= lo + 1:
            continue
        interior = hi - lo - 1
        b.charge(interior)

        pt_a = valid[lo]
        pt_b = valid[hi]
        best_idx = lo + 1
        max_dist = -1.0

        for idx in range(lo + 1, hi):
            d = _perpendicular_distance(valid[idx], pt_a, pt_b)
            if d > max_dist:
                max_dist = d
                best_idx = idx

        if max_dist > eps:
            keep[best_idx] = True
            if len(stack) + 2 > n:
                raise MidiEditError.out_of_bounds("RDP stack capacity exceeded")
            stack.append((lo, best_idx))
            stack.append((best_idx, hi))

    kept_count = sum(1 for flag in keep if flag)
    b.reserve_output(kept_count, ELEMENT_BYTES_CURVE_POINT, kept_count)
    return [valid[idx] for idx, flag in enumerate(keep) if flag]


def _interpolate_validated_curve(
    valid: list[CurvePoint],
    sample_ticks: Sequence[int],
    kind: CurveInterpolation,
    budget: WorkBudget,
) -> list[CurvePoint]:
    if not isinstance(kind, CurveInterpolation):
        raise MidiEditError.invalid_parameter(
            "kind", f"expected CurveInterpolation, got {type(kind).__name__}"
        )
    ticks_seq = validate_sequence_bounds(
        sample_ticks, "MAX_INTERP_POINTS", MAX_INTERP_POINTS
    )
    n = len(valid)
    log_cost = n.bit_length() + 1
    work_cost = len(ticks_seq) * log_cost
    budget.reserve_output(
        len(ticks_seq), ELEMENT_BYTES_CURVE_POINT, work_cost
    )

    valid_ticks = [p.tick for p in valid]
    out: list[CurvePoint] = []

    for raw_tick in ticks_seq:
        tick = validate_tick("sample_tick", raw_tick)
        if n == 1 or tick <= valid_ticks[0]:
            val = valid[0].value
        elif tick >= valid_ticks[n - 1]:
            val = valid[n - 1].value
        else:
            right_idx = bisect.bisect_right(valid_ticks, tick)
            i0 = max(0, right_idx - 1)
            i1 = min(right_idx, n - 1)
            if i0 == i1 or valid[i1].tick == valid[i0].tick:
                val = valid[i0].value
            else:
                span = float(valid[i1].tick - valid[i0].tick)
                t = max(0.0, min(1.0, float(tick - valid[i0].tick) / span))
                y0 = valid[i0].value
                y1 = valid[i1].value
                if kind == CurveInterpolation.LINEAR:
                    val = y0 + (y1 - y0) * t
                elif kind == CurveInterpolation.SMOOTHSTEP:
                    s = t * t * (3.0 - 2.0 * t)
                    val = y0 + (y1 - y0) * s
                else:
                    ym1 = valid[max(0, i0 - 1)].value
                    y2 = valid[min(i1 + 1, n - 1)].value
                    t2 = t * t
                    t3 = t2 * t
                    val = 0.5 * (
                        (2.0 * y0)
                        + (-ym1 + y1) * t
                        + (2.0 * ym1 - 5.0 * y0 + 4.0 * y1 - y2) * t2
                        + (-ym1 + 3.0 * y0 - 3.0 * y1 + y2) * t3
                    )
        canon = canonicalize_f64("interpolated_value", val)
        clamped = max(-MAX_CURVE_VALUE, min(MAX_CURVE_VALUE, canon))
        out.append(CurvePoint(tick, clamped))

    return out


def interpolate_curve(
    points: Sequence[CurvePoint],
    sample_ticks: Sequence[int],
    kind: CurveInterpolation,
    budget: WorkBudget | None = None,
) -> list[CurvePoint]:
    """Evaluate a curve at explicit ``sample_ticks``."""
    b = resolve_work_budget(budget)
    valid = _validate_curve_points(points, True, b)
    return _interpolate_validated_curve(valid, sample_ticks, kind, b)


def resample_curve_uniform(
    points: Sequence[CurvePoint],
    step_ticks: int,
    kind: CurveInterpolation,
    budget: WorkBudget | None = None,
) -> list[CurvePoint]:
    """Uniformly resample a curve every ``step_ticks`` (``>= 1``)."""
    st = validate_tick("step_ticks", step_ticks)
    if st == 0:
        raise MidiEditError.zero_division("step_ticks")
    b = resolve_work_budget(budget)
    valid = _validate_curve_points(points, True, b)
    first = valid[0].tick
    last = valid[-1].tick
    span = last - first
    count = (span // st) + 1
    if count > MAX_INTERP_POINTS:
        raise MidiEditError.limit_exceeded(
            "MAX_INTERP_POINTS", count, MAX_INTERP_POINTS
        )
    b.reserve_output(count, ELEMENT_BYTES_U64, count)
    ticks: list[int] = []
    for i in range(count):
        t = validate_tick("resample_tick", first + i * st)
        ticks.append(t)
    return _interpolate_validated_curve(valid, ticks, kind, b)
