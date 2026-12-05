"""Microtonal ornament curves: *Meend*, *Gamaka*, *Andolan*, *Kan-Swar* (`IND01`).

Generates continuous pitch-bend (cents relative to base pitch) and expression
curves (``CC74`` slide/timbre and channel pressure) with strict finite-float
(**CWE-20**), pre-FTZ bounds checking, and bounded-point (**CWE-400**) caps.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from indian_music_theory.error import (
    MusicTheoryError,
    flush_denormal,
    validate_finite_range,
)

MAX_CURVE_POINTS: int = 65_536
"""Maximum number of points generated in any ornament curve (**CWE-400**)."""

MAX_ORNAMENT_DURATION_SECONDS: float = 60.0
"""Maximum duration in seconds for a single ornament curve (**CWE-400**)."""

MAX_ORNAMENT_CENTS: float = 4800.0
"""Maximum allowed pitch excursion in cents (``+/-4800`` cents = ``+/-4`` octaves)."""

MAX_MODULATION_RATE_HZ: float = 50.0
"""Maximum modulation rate in Hertz for *Gamaka* and *Andolan*."""


@dataclass(frozen=True, slots=True)
class CurvePoint:
    """A single continuous sample on an ornament pitch/expression trajectory."""

    time_seconds: float
    pitch_cents: float
    timbre_cc74: int
    pressure: int


class MeendKind(Enum):
    """Interpolation shape for *Meend* glides."""

    LINEAR = "Linear"
    SMOOTH_COSINE = "SmoothCosine"
    EASED_QUADRATIC = "EasedQuadratic"


def _validate_curve_common(
    duration_seconds: float, sample_count: int
) -> tuple[float, int]:
    dur = validate_finite_range(
        "duration_seconds",
        duration_seconds,
        0.0,
        MAX_ORNAMENT_DURATION_SECONDS,
        inclusive_min=False,
        flush_ftz=False,
    )
    if isinstance(sample_count, bool) or not isinstance(sample_count, int):
        raise MusicTheoryError.invalid_input(
            "sample_count must be a positive integer"
        )
    if sample_count <= 0:
        raise MusicTheoryError.invalid_input("sample_count must be >= 1")
    if sample_count > MAX_CURVE_POINTS:
        raise MusicTheoryError.capacity_exceeded(
            f"sample_count {sample_count} exceeds "
            f"MAX_CURVE_POINTS ({MAX_CURVE_POINTS})"
        )
    return dur, sample_count


def _validate_cents(name: str, cents: float) -> float:
    return validate_finite_range(
        name, cents, -MAX_ORNAMENT_CENTS, MAX_ORNAMENT_CENTS
    )


def _normalized_phase(index: int, sample_count: int) -> float:
    if sample_count <= 1:
        return 0.0
    return index / (sample_count - 1)


def _clamp_cents(value: float) -> float:
    clamped = max(-MAX_ORNAMENT_CENTS, min(MAX_ORNAMENT_CENTS, value))
    return flush_denormal(clamped)


def _unit_to_midi7(v: float) -> int:
    clamped = max(0.0, min(1.0, v))
    return min(127, max(0, int(clamped * 127.0 + 0.5)))


def generate_meend_curve(
    start_cents: float,
    end_cents: float,
    duration_seconds: float,
    sample_count: int,
    kind: MeendKind,
) -> list[CurvePoint]:
    """Generate a continuous *Meend* portamento glide curve."""
    start = _validate_cents("start_cents", start_cents)
    end = _validate_cents("end_cents", end_cents)
    dur, count = _validate_curve_common(duration_seconds, sample_count)
    if not isinstance(kind, MeendKind):
        raise MusicTheoryError.invalid_input("kind must be a MeendKind enum")

    out: list[CurvePoint] = []
    for i in range(count):
        u = _normalized_phase(i, count)
        if kind is MeendKind.LINEAR:
            alpha = u
        elif kind is MeendKind.SMOOTH_COSINE:
            alpha = 0.5 * (1.0 - math.cos(math.pi * u))
        else:
            alpha = u * u
        pitch_cents = _clamp_cents(start + (end - start) * alpha)
        timbre_cc74 = _unit_to_midi7(0.25 + 0.5 * alpha)
        pressure = _unit_to_midi7(0.5 + 0.35 * math.sin(math.pi * u))
        out.append(
            CurvePoint(
                time_seconds=flush_denormal(u * dur),
                pitch_cents=pitch_cents,
                timbre_cc74=timbre_cc74,
                pressure=pressure,
            )
        )
    return out


def generate_gamaka_curve(
    center_cents: float,
    depth_cents: float,
    rate_hz: float,
    duration_seconds: float,
    sample_count: int,
) -> list[CurvePoint]:
    """Generate a *Gamaka* (*Kampita*) periodic pitch oscillation curve."""
    center = _validate_cents("center_cents", center_cents)
    depth = validate_finite_range("depth_cents", depth_cents, 0.0, 1200.0)
    rate = validate_finite_range(
        "rate_hz", rate_hz, 0.0, MAX_MODULATION_RATE_HZ
    )
    dur, count = _validate_curve_common(duration_seconds, sample_count)

    out: list[CurvePoint] = []
    for i in range(count):
        u = _normalized_phase(i, count)
        t = u * dur
        env = math.sin(math.pi * u)
        lfo = math.sin(2.0 * math.pi * rate * t)
        pitch_cents = _clamp_cents(center + depth * env * lfo)
        timbre_cc74 = _unit_to_midi7(0.5 + 0.35 * lfo)
        pressure = _unit_to_midi7(0.45 + 0.45 * env)
        out.append(
            CurvePoint(
                time_seconds=flush_denormal(t),
                pitch_cents=pitch_cents,
                timbre_cc74=timbre_cc74,
                pressure=pressure,
            )
        )
    return out


def generate_andolan_curve(
    center_cents: float,
    depth_cents: float,
    rate_hz: float,
    duration_seconds: float,
    sample_count: int,
) -> list[CurvePoint]:
    """Generate an *Andolan* (slow gentle microtonal vibrato) curve."""
    center = _validate_cents("center_cents", center_cents)
    depth = validate_finite_range("andolan depth_cents", depth_cents, 0.0, 200.0)
    rate = validate_finite_range("andolan rate_hz", rate_hz, 0.0, 10.0)
    dur, count = _validate_curve_common(duration_seconds, sample_count)

    out: list[CurvePoint] = []
    for i in range(count):
        u = _normalized_phase(i, count)
        t = u * dur
        wave = 0.5 * (1.0 - math.cos(2.0 * math.pi * rate * t))
        pitch_cents = _clamp_cents(center + depth * wave)
        timbre_cc74 = _unit_to_midi7(0.4 + 0.3 * wave)
        pressure = _unit_to_midi7(0.55 + 0.25 * wave)
        out.append(
            CurvePoint(
                time_seconds=flush_denormal(t),
                pitch_cents=pitch_cents,
                timbre_cc74=timbre_cc74,
                pressure=pressure,
            )
        )
    return out


def generate_kan_swar_curve(
    grace_cents: float,
    main_cents: float,
    grace_fraction: float,
    duration_seconds: float,
    sample_count: int,
) -> list[CurvePoint]:
    """Generate a *Kan-Swar* curve settling onto ``main_cents``."""
    grace = _validate_cents("grace_cents", grace_cents)
    main = _validate_cents("main_cents", main_cents)
    frac = validate_finite_range(
        "grace_fraction", grace_fraction, 0.01, 0.5, flush_ftz=False
    )
    dur, count = _validate_curve_common(duration_seconds, sample_count)

    out: list[CurvePoint] = []
    for i in range(count):
        u = _normalized_phase(i, count)
        if u < frac:
            local = u / frac
            blend = 0.5 * (1.0 - math.cos(math.pi * local))
            pitch_cents = _clamp_cents(grace + (main - grace) * blend)
            pressure = 96
            timbre_cc74 = 90
        else:
            pitch_cents = _clamp_cents(main)
            pressure = 72
            timbre_cc74 = 64
        out.append(
            CurvePoint(
                time_seconds=flush_denormal(u * dur),
                pitch_cents=pitch_cents,
                timbre_cc74=timbre_cc74,
                pressure=pressure,
            )
        )
    return out
