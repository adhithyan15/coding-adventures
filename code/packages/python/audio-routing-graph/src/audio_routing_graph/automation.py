"""Sample-accurate parameter automation curves (``AUD08``).

Breakpoints are stored in monotonic non-decreasing integer sample order up to
``MAX_AUTOMATION_POINTS`` (``65_536``) per ``AutomationLane``. Supported
segment interpolation curves:

- ``Step``: sample-and-hold on ``[p0.sample_pos, p1.sample_pos)``.
- ``Linear``: exact normalized ramp between endpoints.
- ``Exponential(steepness)``: safe-clamped zero-crossing-safe normalized
  exponential curve ``(exp(k * u) - 1) / (exp(k) - 1)``.
- ``Logarithmic(steepness)``: safe-clamped zero-crossing-safe normalized
  logarithmic curve ``ln(1 + k * u) / ln(1 + k)``.
- ``CubicBezier(x1, y1, x2, y2)``: control points in ``[0.0, 1.0]^4``, solving
  ``x(t) = u`` iteratively via Newton-Raphson with bracketed bisection fallback
  capped at ``MAX_BEZIER_ITERATIONS`` (``64``, **CWE-835**).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from typing import ClassVar

from audio_routing_graph.budget import WorkBudget, resolve_work_budget
from audio_routing_graph.error import (
    MAX_AUTOMATION_POINTS,
    MAX_AUTOMATION_VALUE,
    MAX_BEZIER_ITERATIONS,
    MAX_RENDER_BLOCK_FRAMES,
    U64_MAX,
    AllocTracker,
    RoutingError,
    canonicalize_f64,
    checked_alloc_bytes,
    flush_ftz_f64,
    validate_float_no_bool,
    validate_mutable_sequence_bounds,
    validate_sequence_bounds,
    validate_u64,
)
from audio_routing_graph.warrant_ops import validate_automation_segment_u64

_EXP_CLAMP_MAX: float = 20.0
_LOG_CLAMP_MAX: float = 100.0
_CURVE_EPS: float = 1.0e-6
_BEZIER_TOLERANCE: float = 1.0e-12
_AUTOMATION_POINT_BYTES: int = 48
_VALID_CURVE_KINDS: frozenset[str] = frozenset(
    {"Step", "Linear", "Exponential", "Logarithmic", "CubicBezier"}
)


def _validate_unit_coord(field: str, v: object) -> float:
    raw = validate_float_no_bool(field, v)
    if raw < 0.0 or raw > 1.0:
        raise RoutingError.invalid_parameter(
            field, f"Bezier coordinate must lie in [0.0, 1.0], got {v}"
        )
    return flush_ftz_f64(raw, field=field)


@dataclass(frozen=True, slots=True)
class AutomationCurve:
    """Interpolation curve applied from an ``AutomationPoint`` to its successor."""

    kind: str = "Linear"
    steepness: float = 0.0
    x1: float = 0.0
    y1: float = 0.0
    x2: float = 0.0
    y2: float = 0.0

    Step: ClassVar[AutomationCurve]
    Linear: ClassVar[AutomationCurve]

    def __post_init__(self) -> None:
        if not isinstance(self.kind, str) or self.kind not in _VALID_CURVE_KINDS:
            raise RoutingError.invalid_parameter(
                "kind", f"unsupported curve kind {self.kind!r}"
            )
        st = flush_ftz_f64(self.steepness, field="steepness")
        cx1 = flush_ftz_f64(self.x1, field="x1")
        cy1 = flush_ftz_f64(self.y1, field="y1")
        cx2 = flush_ftz_f64(self.x2, field="x2")
        cy2 = flush_ftz_f64(self.y2, field="y2")

        if self.kind == "Exponential":
            st = flush_ftz_f64(
                max(-_EXP_CLAMP_MAX, min(_EXP_CLAMP_MAX, st)),
                field="steepness",
            )
        elif self.kind == "Logarithmic":
            raw_st = validate_float_no_bool("steepness", self.steepness)
            if raw_st < 0.0:
                raise RoutingError.invalid_parameter(
                    "steepness",
                    f"logarithmic steepness must be >= 0.0, got {self.steepness}",
                )
            st = flush_ftz_f64(min(raw_st, _LOG_CLAMP_MAX), field="steepness")
        elif self.kind == "CubicBezier":
            cx1 = _validate_unit_coord("x1", self.x1)
            cy1 = _validate_unit_coord("y1", self.y1)
            cx2 = _validate_unit_coord("x2", self.x2)
            cy2 = _validate_unit_coord("y2", self.y2)

        object.__setattr__(self, "steepness", st)
        object.__setattr__(self, "x1", cx1)
        object.__setattr__(self, "y1", cy1)
        object.__setattr__(self, "x2", cx2)
        object.__setattr__(self, "y2", cy2)

    @classmethod
    def step(cls) -> AutomationCurve:
        """Return a step (sample-and-hold) curve."""
        return cls(kind="Step")

    @classmethod
    def linear(cls) -> AutomationCurve:
        """Return a linear ramp curve."""
        return cls(kind="Linear")

    @classmethod
    def Exponential(cls, steepness: float) -> AutomationCurve:
        """Construct an exponential curve (``steepness`` clamped to ``[-20, 20]``)."""
        return cls(kind="Exponential", steepness=steepness)

    @classmethod
    def exponential(cls, steepness: float) -> AutomationCurve:
        """Construct an exponential curve (snake-case alias)."""
        return cls.Exponential(steepness)

    @classmethod
    def Logarithmic(cls, steepness: float) -> AutomationCurve:
        """Construct a logarithmic curve (``steepness`` in ``[0, 100]``)."""
        return cls(kind="Logarithmic", steepness=steepness)

    @classmethod
    def logarithmic(cls, steepness: float) -> AutomationCurve:
        """Construct a logarithmic curve (snake-case alias)."""
        return cls.Logarithmic(steepness)

    @classmethod
    def CubicBezier(
        cls, x1: float, y1: float, x2: float, y2: float
    ) -> AutomationCurve:
        """Construct a cubic Bezier easing curve with coords in ``[0.0, 1.0]``."""
        return cls(kind="CubicBezier", x1=x1, y1=y1, x2=x2, y2=y2)

    @classmethod
    def cubic_bezier(
        cls, x1: float, y1: float, x2: float, y2: float
    ) -> AutomationCurve:
        """Construct a cubic Bezier easing curve (snake-case alias)."""
        return cls.CubicBezier(x1, y1, x2, y2)

    def validated(self) -> AutomationCurve:
        """Validate and canonicalize curve parameters (**CWE-20**)."""
        return AutomationCurve(
            kind=self.kind,
            steepness=self.steepness,
            x1=self.x1,
            y1=self.y1,
            x2=self.x2,
            y2=self.y2,
        )


AutomationCurve.Step = AutomationCurve(kind="Step")
AutomationCurve.Linear = AutomationCurve(kind="Linear")


@dataclass(frozen=True, slots=True)
class AutomationPoint:
    """Single validated breakpoint inside an ``AutomationLane``."""

    sample_pos: int
    value: float
    curve: AutomationCurve = AutomationCurve.Linear

    def __post_init__(self) -> None:
        pos = validate_u64("sample_pos", self.sample_pos)
        val = canonicalize_f64("value", self.value, MAX_AUTOMATION_VALUE)
        if not isinstance(self.curve, AutomationCurve):
            raise RoutingError.invalid_parameter(
                "curve",
                f"expected AutomationCurve, got {type(self.curve).__name__}",
            )
        curve = self.curve.validated()
        object.__setattr__(self, "sample_pos", pos)
        object.__setattr__(self, "value", val)
        object.__setattr__(self, "curve", curve)

    @classmethod
    def new(
        cls,
        sample_pos: int,
        value: float,
        curve: AutomationCurve = AutomationCurve.Linear,
    ) -> AutomationPoint:
        """Construct and validate a new ``AutomationPoint``."""
        return cls(sample_pos=sample_pos, value=value, curve=curve)


def _solve_cubic_bezier_budgeted(
    x1: float,
    y1: float,
    x2: float,
    y2: float,
    u: float,
    budget: WorkBudget | None,
) -> float:
    lo = 0.0
    hi = 1.0
    t = max(0.0, min(1.0, u))

    for _ in range(MAX_BEZIER_ITERATIONS):
        if budget is not None:
            budget.charge(1)
        omt = 1.0 - t
        omt2 = omt * omt
        t2 = t * t
        x = 3.0 * omt2 * t * x1 + 3.0 * omt * t2 * x2 + t2 * t
        err = x - u
        if abs(err) <= _BEZIER_TOLERANCE:
            break
        if err < 0.0:
            lo = t
        else:
            hi = t
        dx = 3.0 * omt2 * x1 + 6.0 * omt * t * (x2 - x1) + 3.0 * t2 * (1.0 - x2)
        if abs(dx) > _BEZIER_TOLERANCE:
            newton = t - err / dx
            if math.isfinite(newton) and lo < newton < hi:
                t = newton
            else:
                t = 0.5 * (lo + hi)
        else:
            t = 0.5 * (lo + hi)

    omt = 1.0 - t
    y = 3.0 * omt * omt * t * y1 + 3.0 * omt * t * t * y2 + t * t * t
    return max(0.0, min(1.0, y))


def _interpolate_segment_budgeted(
    v0: float,
    v1: float,
    u: float,
    curve: AutomationCurve,
    budget: WorkBudget | None,
) -> float:
    if budget is not None:
        budget.charge(1)
    c_v0 = canonicalize_f64("v0", v0, MAX_AUTOMATION_VALUE)
    c_v1 = canonicalize_f64("v1", v1, MAX_AUTOMATION_VALUE)
    if not isinstance(curve, AutomationCurve):
        raise RoutingError.invalid_parameter(
            "curve", f"expected AutomationCurve, got {type(curve).__name__}"
        )
    c_curve = curve.validated()
    fu = validate_float_no_bool("u", u)
    u_clamped = max(0.0, min(1.0, fu))
    if u_clamped == 0.0:
        return c_v0
    if u_clamped == 1.0 and c_curve.kind != "Step":
        return c_v1

    if c_curve.kind == "Step":
        return c_v0
    if c_curve.kind == "Linear":
        w = u_clamped
    elif c_curve.kind == "Exponential":
        k = c_curve.steepness
        if abs(k) < _CURVE_EPS:
            w = u_clamped
        else:
            denom = math.expm1(k)
            if abs(denom) < 1.0e-15 or not math.isfinite(denom):
                w = u_clamped
            else:
                w = max(0.0, min(1.0, math.expm1(k * u_clamped) / denom))
    elif c_curve.kind == "Logarithmic":
        k = c_curve.steepness
        if k < _CURVE_EPS:
            w = u_clamped
        else:
            denom = math.log1p(k)
            if abs(denom) < 1.0e-15 or not math.isfinite(denom):
                w = u_clamped
            else:
                w = max(0.0, min(1.0, math.log1p(k * u_clamped) / denom))
    else:
        w = _solve_cubic_bezier_budgeted(
            c_curve.x1, c_curve.y1, c_curve.x2, c_curve.y2, u_clamped, budget
        )

    interpolated = c_v0 + (c_v1 - c_v0) * w
    lo = min(c_v0, c_v1)
    hi = max(c_v0, c_v1)
    return flush_ftz_f64(max(lo, min(hi, interpolated)))


def interpolate_segment(
    v0: float, v1: float, u: float, curve: AutomationCurve
) -> float:
    """Evaluate normalized ``[0.0, 1.0]`` curve weight & interpolate ``[v0, v1]``."""
    return _interpolate_segment_budgeted(v0, v1, u, curve, None)


def _partition_point_le(points: list[AutomationPoint], sample_pos: int) -> int:
    lo = 0
    hi = len(points)
    while lo < hi:
        mid = (lo + hi) // 2
        if points[mid].sample_pos <= sample_pos:
            lo = mid + 1
        else:
            hi = mid
    return lo


def _partition_point_lt(points: list[AutomationPoint], sample_pos: int) -> int:
    lo = 0
    hi = len(points)
    while lo < hi:
        mid = (lo + hi) // 2
        if points[mid].sample_pos < sample_pos:
            lo = mid + 1
        else:
            hi = mid
    return lo


class AutomationLane:
    """Sample-accurate parameter automation lane bounded by ``MAX_AUTOMATION_POINTS``
    and ``MAX_ALLOC_BYTES``.
    """

    def __init__(self, default_value: float = 0.0) -> None:
        dv = canonicalize_f64(
            "default_value", default_value, MAX_AUTOMATION_VALUE
        )
        self._default_value: float = dv
        self._points: list[AutomationPoint] = []
        self._bezier_count: int = 0
        self._allocated_bytes: int = 0

    @classmethod
    def new(cls, default_value: float = 0.0) -> AutomationLane:
        """Create an empty ``AutomationLane`` evaluating to ``default_value``."""
        return cls(default_value)

    @classmethod
    def from_points(
        cls,
        default_value: float,
        points: Sequence[AutomationPoint],
        budget: WorkBudget | None = None,
    ) -> AutomationLane:
        """Construct an ``AutomationLane`` from monotonic breakpoints."""
        return cls._build_from_points(default_value, points, budget, None)

    @classmethod
    def from_points_tracked(
        cls,
        default_value: float,
        points: Sequence[AutomationPoint],
        budget: WorkBudget | None,
        alloc: AllocTracker,
    ) -> AutomationLane:
        """Construct a tracked ``AutomationLane`` from monotonic breakpoints."""
        if not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc", f"expected AllocTracker, got {type(alloc).__name__}"
            )
        return cls._build_from_points(default_value, points, budget, alloc)

    @classmethod
    def _build_from_points(
        cls,
        default_value: float,
        points: Sequence[AutomationPoint],
        budget: WorkBudget | None,
        alloc: AllocTracker | None,
    ) -> AutomationLane:
        b = resolve_work_budget(budget)
        dv = canonicalize_f64(
            "default_value", default_value, MAX_AUTOMATION_VALUE
        )
        pts_seq = validate_sequence_bounds(
            points,
            "points",
            MAX_AUTOMATION_POINTS,
            "MAX_AUTOMATION_POINTS",
        )
        byte_count = checked_alloc_bytes(
            len(pts_seq), _AUTOMATION_POINT_BYTES, "automation points"
        )
        needed = max(len(pts_seq), 1)
        b.check_available(needed)
        if alloc is not None:
            alloc.check_reserve(byte_count)

        lane = cls(dv)
        if len(pts_seq) == 0:
            b.charge(1)
            return lane

        clean: list[AutomationPoint] = []
        prev_sample: int | None = None
        bezier_count = 0
        for idx, raw_p in enumerate(pts_seq):
            b.charge(1)
            if not isinstance(raw_p, AutomationPoint):
                raise RoutingError.invalid_parameter(
                    f"points[{idx}]",
                    f"expected AutomationPoint, got {type(raw_p).__name__}",
                )
            cp = AutomationPoint(raw_p.sample_pos, raw_p.value, raw_p.curve)
            if prev_sample is not None and cp.sample_pos < prev_sample:
                raise RoutingError.invalid_parameter(
                    "sample_pos",
                    f"non-monotonic sample position at index {idx}: "
                    f"{cp.sample_pos} < {prev_sample}",
                )
            if cp.curve.kind == "CubicBezier":
                bezier_count += 1
            prev_sample = cp.sample_pos
            clean.append(cp)

        if alloc is not None:
            alloc.reserve(byte_count)

        lane._points = clean
        lane._bezier_count = bezier_count
        lane._allocated_bytes = byte_count
        return lane

    def default_value(self) -> float:
        """Default value emitted when the lane contains zero breakpoints."""
        return self._default_value

    def points(self) -> tuple[AutomationPoint, ...]:
        """Validated breakpoints in monotonic non-decreasing sample order."""
        return tuple(self._points)

    def allocated_bytes(self) -> int:
        """Tracked bytes currently used by stored breakpoints."""
        return self._allocated_bytes

    def add_point(self, point: AutomationPoint) -> None:
        """Append one validated breakpoint atomically."""
        self._add_point_inner(point, None)

    def add_point_tracked(
        self, point: AutomationPoint, alloc: AllocTracker
    ) -> None:
        """Append one validated breakpoint atomically while updating ``alloc``."""
        if not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc", f"expected AllocTracker, got {type(alloc).__name__}"
            )
        self._add_point_inner(point, alloc)

    def _add_point_inner(
        self, point: AutomationPoint, alloc: AllocTracker | None
    ) -> None:
        if len(self._points) >= MAX_AUTOMATION_POINTS:
            raise RoutingError.limit_exceeded(
                "MAX_AUTOMATION_POINTS",
                len(self._points) + 1,
                MAX_AUTOMATION_POINTS,
            )
        if not isinstance(point, AutomationPoint):
            raise RoutingError.invalid_parameter(
                "point",
                f"expected AutomationPoint, got {type(point).__name__}",
            )
        cp = AutomationPoint(point.sample_pos, point.value, point.curve)
        if self._points and cp.sample_pos < self._points[-1].sample_pos:
            raise RoutingError.invalid_parameter(
                "sample_pos",
                f"non-monotonic sample position {cp.sample_pos} "
                f"< {self._points[-1].sample_pos}",
            )
        next_bytes = checked_alloc_bytes(
            len(self._points) + 1,
            _AUTOMATION_POINT_BYTES,
            "automation points",
        )
        delta = max(0, next_bytes - self._allocated_bytes)
        if alloc is not None:
            alloc.reserve(delta)
        if cp.curve.kind == "CubicBezier":
            self._bezier_count += 1
        self._points.append(cp)
        self._allocated_bytes = next_bytes

    def clear(self) -> None:
        """Clear all breakpoints without modifying external ``AllocTracker``."""
        self._points.clear()
        self._bezier_count = 0
        self._allocated_bytes = 0

    def release_tracked(self, alloc: AllocTracker) -> None:
        """Release tracked allocation bytes and clear breakpoints."""
        if not isinstance(alloc, AllocTracker):
            raise RoutingError.invalid_parameter(
                "alloc", f"expected AllocTracker, got {type(alloc).__name__}"
            )
        alloc.release(self._allocated_bytes)
        self.clear()

    @staticmethod
    def _bsearch_cost(points_len: int) -> int:
        return max(points_len.bit_length(), 1)

    def evaluate_at(
        self, sample_pos: int, budget: WorkBudget | None = None
    ) -> float:
        """Evaluate the lane at exact integer ``sample_pos``.

        Charges binary-search steps and actual ``CubicBezier`` solver
        iterations directly to ``budget``.
        """
        b = resolve_work_budget(budget)
        pos = validate_u64("sample_pos", sample_pos)
        if not self._points:
            b.check_available(1)
            b.charge(1)
            return self._default_value
        search_cost = self._bsearch_cost(len(self._points))
        b.check_available(search_cost)
        b.charge(search_cost)

        seg_idx = _partition_point_le(self._points, pos)
        return self._eval_with_seg_idx(pos, seg_idx, b)

    def evaluate_range(
        self,
        start_sample: int,
        out: MutableSequence[float],
        budget: WorkBudget | None = None,
    ) -> None:
        """Fill ``out`` over ``[start_sample, start_sample + len(out))``.

        Validates ``len(out) <= MAX_RENDER_BLOCK_FRAMES``, checked ``U64`` end
        sample, and upfront ``WorkBudget`` before mutating ``out``. Leaves
        ``out`` completely untouched on any error.
        """
        b = resolve_work_budget(budget)
        start = validate_u64("start_sample", start_sample)
        out_seq = validate_mutable_sequence_bounds(
            out,
            "out",
            MAX_RENDER_BLOCK_FRAMES,
            "MAX_RENDER_BLOCK_FRAMES",
        )
        n_frames = len(out_seq)
        end_sample = start + n_frames
        if end_sample > U64_MAX:
            raise RoutingError.arithmetic_overflow(
                "automation evaluate_range end sample"
            )

        if n_frames == 0:
            b.check_available(1)
            b.charge(1)
            return

        if not self._points:
            b.check_available(n_frames)
            b.charge(n_frames)
            dv = self._default_value
            for i in range(n_frames):
                out_seq[i] = dv
            return

        search_cost = self._bsearch_cost(len(self._points))
        min_needed = search_cost * 2 + n_frames
        if min_needed > U64_MAX:
            raise RoutingError.arithmetic_overflow(
                "automation range minimum work cost"
            )
        b.check_available(min_needed)

        b.charge(search_cost)
        seg_idx = _partition_point_le(self._points, start)
        b.charge(search_cost)
        end_seg_idx = _partition_point_lt(self._points, end_sample)
        seg_advances = max(0, end_seg_idx - seg_idx)

        per_sample_worst = (
            1 + MAX_BEZIER_ITERATIONS if self._bezier_count > 0 else 1
        )
        remaining_worst = n_frames * per_sample_worst + seg_advances
        if remaining_worst > U64_MAX:
            raise RoutingError.arithmetic_overflow(
                "automation range worst-case work cost"
            )
        b.check_available(remaining_worst)

        staged: list[float] = []
        pts = self._points
        num_pts = len(pts)
        for i in range(n_frames):
            sample = start + i
            while seg_idx < num_pts and pts[seg_idx].sample_pos <= sample:
                b.charge(1)
                seg_idx += 1
            staged.append(self._eval_with_seg_idx(sample, seg_idx, b))

        for i in range(n_frames):
            out_seq[i] = staged[i]

    def _eval_with_seg_idx(
        self,
        sample_pos: int,
        seg_idx: int,
        budget: WorkBudget | None,
    ) -> float:
        if not self._points:
            if budget is not None:
                budget.charge(1)
            return self._default_value
        if seg_idx == 0:
            if budget is not None:
                budget.charge(1)
            return self._points[0].value
        if seg_idx >= len(self._points):
            if budget is not None:
                budget.charge(1)
            return self._points[-1].value
        p0 = self._points[seg_idx - 1]
        p1 = self._points[seg_idx]
        span = validate_automation_segment_u64(
            p0.sample_pos,
            p1.sample_pos,
            sample_pos,
            len(self._points),
        )
        u = max(0.0, min(1.0, span.offset / span.segment_len))
        return _interpolate_segment_budgeted(
            p0.value, p1.value, u, p0.curve, budget
        )
