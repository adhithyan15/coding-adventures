"""Sample-accurate parameter automation lanes (`DAW02`)."""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from daw_mixer.error import (
    MAX_AUTOMATION_POINTS,
    MAX_AUTOMATION_SECONDS,
    MixerError,
    _to_finite_float_or_raise,
    flush_denormal_unchecked,
    validate_finite,
    validate_frames,
    validate_sample_rate,
)

_EXP_CURVE_K: float = 4.0


class AutomationCurve(Enum):
    """Interpolation law applied between an ``AutomationPoint`` and its successor."""

    STEP = "Step"
    LINEAR = "Linear"
    EXPONENTIAL = "Exponential"


@dataclass(frozen=True, slots=True)
class AutomationPoint:
    """Single breakpoint in an ``AutomationLane``."""

    time_seconds: float
    value: float
    curve: AutomationCurve = AutomationCurve.LINEAR


class AutomationLane:
    """Sample-accurate parameter automation lane bounded by ``MAX_AUTOMATION_POINTS``.
    """

    __slots__ = ("_default_value", "_points")

    def __init__(self, default_value: float = 0.0) -> None:
        """Create an empty ``AutomationLane`` that evaluates to ``default_value``."""
        self._default_value: float = validate_finite("default_value", default_value)
        self._points: list[AutomationPoint] = []

    @classmethod
    def new(cls, default_value: float = 0.0) -> AutomationLane:
        """Create an empty ``AutomationLane`` that evaluates to ``default_value``."""
        return cls(default_value)

    @classmethod
    def from_points(
        cls,
        default_value: float,
        points: Sequence[AutomationPoint],
    ) -> AutomationLane:
        """Construct an ``AutomationLane`` from validated monotonic breakpoints."""
        default_clean = validate_finite("default_value", default_value)
        if not isinstance(points, Sequence) or isinstance(
            points, str | bytes | bytearray
        ):
            raise MixerError.out_of_range(
                "points", "points must be a sequence of AutomationPoint"
            )
        if len(points) > MAX_AUTOMATION_POINTS:
            raise MixerError.limit_exceeded(
                "MAX_AUTOMATION_POINTS", len(points), MAX_AUTOMATION_POINTS
            )

        clean: list[AutomationPoint] = []
        prev_t: float | None = None
        for idx, pt in enumerate(points):
            cp = _validate_point(pt)
            if prev_t is not None and cp.time_seconds < prev_t:
                raise MixerError.non_monotonic_time(idx)
            prev_t = cp.time_seconds
            clean.append(cp)

        lane = cls.__new__(cls)
        lane._default_value = default_clean
        lane._points = clean
        return lane

    def default_value(self) -> float:
        """Default value emitted when the lane has no breakpoints."""
        return self._default_value

    def points(self) -> list[AutomationPoint]:
        """Return a copy of validated breakpoints in non-decreasing timestamp order."""
        return list(self._points)

    def add_point(self, point: AutomationPoint) -> None:
        """Append a breakpoint, enforcing capacity, finiteness, and monotonic time."""
        if len(self._points) >= MAX_AUTOMATION_POINTS:
            raise MixerError.limit_exceeded(
                "MAX_AUTOMATION_POINTS",
                len(self._points) + 1,
                MAX_AUTOMATION_POINTS,
            )
        cp = _validate_point(point)
        if self._points and cp.time_seconds < self._points[-1].time_seconds:
            raise MixerError.non_monotonic_time(len(self._points))
        self._points.append(cp)

    def value_at_time(self, time_seconds: float) -> float:
        """Evaluate the automation lane at ``time_seconds``."""
        t = _validate_timestamp("time_seconds", time_seconds)
        return self._evaluate_at(t)

    def render_block(
        self,
        start_time_seconds: float,
        sample_rate_hz: float,
        out: list[float],
    ) -> None:
        """Render a sample-accurate block of automation values atomically."""
        t0 = _validate_timestamp("start_time_seconds", start_time_seconds)
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(out, list):
            raise MixerError.out_of_range("out", "out must be a mutable list")
        frames = validate_frames(len(out))

        rendered: list[float] = []
        for i in range(frames):
            t = t0 + float(i) / sr
            if not math.isfinite(t) or t < 0.0:
                raise MixerError.non_finite_output()
            rendered.append(self._evaluate_at(t))
        out[:] = rendered

    def _evaluate_at(self, t: float) -> float:
        if not math.isfinite(t) or t < 0.0:
            raise MixerError.non_finite_output()
        if not self._points:
            return self._default_value
        if t < self._points[0].time_seconds:
            return self._points[0].value
        last_idx = len(self._points) - 1
        if t >= self._points[last_idx].time_seconds:
            return self._points[last_idx].value

        # Binary search for first point strictly after `t` (partition_point `<= t`).
        lo = 0
        hi = len(self._points)
        while lo < hi:
            mid = (lo + hi) // 2
            if self._points[mid].time_seconds <= t:
                lo = mid + 1
            else:
                hi = mid
        p0 = self._points[lo - 1]
        p1 = self._points[lo]
        dt = p1.time_seconds - p0.time_seconds
        if dt <= 0.0 or not math.isfinite(dt):
            return p0.value
        u = min(max((t - p0.time_seconds) / dt, 0.0), 1.0)
        return _interpolate_segment(p0.value, p1.value, u, p0.curve)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, AutomationLane):
            return NotImplemented
        return (
            self._default_value == other._default_value
            and self._points == other._points
        )


def _validate_timestamp(field: str, t: float) -> float:
    ft = _to_finite_float_or_raise(t, as_output=False, field=field)
    if not (0.0 <= ft <= MAX_AUTOMATION_SECONDS):
        raise MixerError.out_of_range(
            field, f"{ft} not in [0.0, {MAX_AUTOMATION_SECONDS}]"
        )
    return flush_denormal_unchecked(ft)


def _validate_point(point: AutomationPoint) -> AutomationPoint:
    if not isinstance(point, AutomationPoint):
        raise MixerError.out_of_range("point", "expected AutomationPoint")
    if not isinstance(point.curve, AutomationCurve):
        raise MixerError.out_of_range("curve", "invalid AutomationCurve")
    t = _validate_timestamp("time_seconds", point.time_seconds)
    v = validate_finite("value", point.value)
    return AutomationPoint(time_seconds=t, value=v, curve=point.curve)


def _interpolate_segment(
    v0: float, v1: float, u: float, curve: AutomationCurve
) -> float:
    """Overflow-free segment interpolation over ``u`` in ``[0.0, 1.0]``."""
    if v0 == v1:
        return flush_denormal_unchecked(v0)
    if curve == AutomationCurve.STEP:
        s = 1.0 if u >= 1.0 else 0.0
    elif curve == AutomationCurve.LINEAR:
        s = u
    else:
        denom = math.expm1(_EXP_CURVE_K)
        s = min(max(math.expm1(_EXP_CURVE_K * u) / denom, 0.0), 1.0)

    if s == 0.0:
        return flush_denormal_unchecked(v0)
    if s == 1.0:
        return flush_denormal_unchecked(v1)

    diff = v1 - v0
    # Convex combination avoids (v1 - v0) overflow for large opposite-sign values.
    raw = v0 + diff * s if math.isfinite(diff) else (1.0 - s) * v0 + s * v1
    if not math.isfinite(raw):
        raise MixerError.non_finite_output()
    return flush_denormal_unchecked(raw)
