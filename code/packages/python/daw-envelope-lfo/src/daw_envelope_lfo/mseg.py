"""Multi-Stage Breakpoint Envelope (MSEG) with sustain & loop segments (`DAW01`)."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass

from daw_envelope_lfo.curve import CurveShape, shape_unit
from daw_envelope_lfo.error import (
    MAX_STAGES,
    EnvelopeLfoError,
    _flush_denormal_unchecked,
    _validate_finite_raw,
    checked_sum_samples,
    duration_to_samples,
    validate_block_len,
    validate_int_range,
    validate_sample_rate,
    validate_unit_interval,
)


@dataclass(frozen=True, slots=True)
class MsegPoint:
    """A single breakpoint in an ``MsegEnvelope``."""

    time_seconds: float
    level: float
    curve: CurveShape = CurveShape.LINEAR


@dataclass(frozen=True, slots=True)
class MsegConfig:
    """Configuration for an ``MsegEnvelope``."""

    points: Sequence[MsegPoint]
    sustain_index: int | None = None
    loop_range: tuple[int, int] | None = None


class MsegEnvelope:
    """Sample-accurate multi-stage breakpoint envelope generator."""

    def __init__(self, sample_rate_hz: float, config: MsegConfig) -> None:
        rate = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, MsegConfig):
            raise EnvelopeLfoError.out_of_range("config", "expected MsegConfig")
        if isinstance(config.points, str | bytes | bytearray) or not isinstance(
            config.points, Sequence
        ):
            raise EnvelopeLfoError.out_of_range(
                "points", "points must be a sequence of MsegPoint"
            )
        n = len(config.points)
        if n > MAX_STAGES:
            raise EnvelopeLfoError.limit_exceeded("MAX_STAGES", n, MAX_STAGES)
        if n < 2:
            raise EnvelopeLfoError.out_of_range(
                "points", f"MSEG requires at least 2 breakpoints, got {n}"
            )

        clean_points: list[MsegPoint] = []
        prev_t = 0.0
        for i, pt in enumerate(config.points):
            if not isinstance(pt, MsegPoint):
                raise EnvelopeLfoError.out_of_range("points", "expected MsegPoint")
            if not isinstance(pt.curve, CurveShape):
                raise EnvelopeLfoError.out_of_range("curve", "invalid CurveShape")
            t = _validate_finite_raw("time_seconds", pt.time_seconds)
            if t < 0.0:
                raise EnvelopeLfoError.out_of_range(
                    "time_seconds", f"breakpoint {i} has negative time {t}"
                )
            if i == 0 and t != 0.0:
                raise EnvelopeLfoError.out_of_range(
                    "time_seconds",
                    f"first breakpoint must have time 0.0, got {t}",
                )
            if i > 0 and t < prev_t:
                raise EnvelopeLfoError.non_monotonic_time(i)
            lvl = validate_unit_interval("level", pt.level)
            clean_points.append(
                MsegPoint(
                    time_seconds=_flush_denormal_unchecked(t),
                    level=lvl,
                    curve=pt.curve,
                )
            )
            prev_t = t

        segment_samples: list[int] = []
        for i in range(n - 1):
            dt = clean_points[i + 1].time_seconds - clean_points[i].time_seconds
            samples = duration_to_samples("segment_duration", dt, rate)
            segment_samples.append(samples)
        checked_sum_samples(segment_samples)

        sustain_idx: int | None = None
        if config.sustain_index is not None:
            sustain_idx = validate_int_range(
                "sustain_index", config.sustain_index, 0, n - 1
            )

        loop_range: tuple[int, int] | None = None
        if config.loop_range is not None:
            if not isinstance(config.loop_range, tuple | list) or len(
                config.loop_range
            ) != 2:
                raise EnvelopeLfoError.invalid_loop_or_sustain(
                    "loop_range must be a (start, end) pair"
                )
            start_raw, end_raw = config.loop_range
            if (
                isinstance(start_raw, bool)
                or isinstance(end_raw, bool)
                or not isinstance(start_raw, int)
                or not isinstance(end_raw, int)
            ):
                raise EnvelopeLfoError.invalid_loop_or_sustain(
                    "loop_range indices must be integers"
                )
            if start_raw < 0 or start_raw >= end_raw or end_raw >= n:
                raise EnvelopeLfoError.invalid_loop_or_sustain(
                    f"loop_range ({start_raw}, {end_raw}) must satisfy "
                    f"0 <= start < end < {n}"
                )
            if sustain_idx is not None and end_raw > sustain_idx:
                raise EnvelopeLfoError.invalid_loop_or_sustain(
                    f"loop_range end {end_raw} exceeds sustain_index {sustain_idx}"
                )
            loop_len = checked_sum_samples(segment_samples[start_raw:end_raw])
            if loop_len == 0:
                raise EnvelopeLfoError.invalid_loop_or_sustain(
                    "loop_range must span at least one sample"
                )
            loop_range = (start_raw, end_raw)

        self._sample_rate_hz: float = rate
        self._points: list[MsegPoint] = clean_points
        self._segment_samples: list[int] = segment_samples
        self._sustain_index: int | None = sustain_idx
        self._loop_range: tuple[int, int] | None = loop_range
        self._segment_index: int = 0
        self._sample_in_segment: int = 0
        self._gate_on: bool = False
        self._holding_sustain: bool = False
        self._active: bool = False
        self._level: float = 0.0

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hertz."""
        return self._sample_rate_hz

    def level(self) -> float:
        """Return current envelope level in ``[0.0, 1.0]``."""
        return self._level

    def is_active(self) -> bool:
        """Return whether the MSEG is currently playing or holding sustain."""
        return self._active

    def reset(self) -> None:
        """Reset playback to idle at ``0.0``."""
        self._segment_index = 0
        self._sample_in_segment = 0
        self._gate_on = False
        self._holding_sustain = False
        self._active = False
        self._level = 0.0

    def note_on(self) -> None:
        """Trigger note-on starting from breakpoint ``0``."""
        self._segment_index = 0
        self._sample_in_segment = 0
        self._gate_on = True
        self._holding_sustain = False
        self._active = True
        self._level = self._points[0].level
        self._advance_zero_segments()

    def note_off(self) -> None:
        """Release the gate, allowing playback past sustain/loop into release tail."""
        if not self._active or not self._gate_on:
            return
        self._gate_on = False
        if self._holding_sustain:
            self._holding_sustain = False
            s = self._sustain_index
            if s is not None:
                if s >= len(self._points) - 1:
                    self._level = self._points[-1].level
                    self._active = False
                    return
                self._segment_index = s
                self._sample_in_segment = 0
                self._advance_zero_segments()

    def _advance_zero_segments(self) -> None:
        """Skip zero-sample segments iteratively without loops (**CWE-835**)."""
        max_iters = len(self._points) + 2
        for _ in range(max_iters):
            if not self._active or self._holding_sustain:
                return
            if self._gate_on:
                if self._loop_range is not None:
                    start, end = self._loop_range
                    if self._segment_index >= end:
                        self._segment_index = start
                        self._sample_in_segment = 0
                        if self._segment_samples[start] == 0:
                            self._level = self._points[start].level
                if self._sustain_index == self._segment_index:
                    self._holding_sustain = True
                    self._level = self._points[self._segment_index].level
                    return
            if self._segment_index >= len(self._segment_samples):
                self._level = self._points[-1].level
                self._active = False
                return
            if self._segment_samples[self._segment_index] > 0:
                return
            next_pt = self._segment_index + 1
            self._level = self._points[next_pt].level
            self._segment_index = next_pt
            self._sample_in_segment = 0

    def next_sample(self) -> float:
        """Advance one sample and return the level in ``[0.0, 1.0]``."""
        if not self._active or self._holding_sustain:
            return self._level
        if self._segment_index >= len(self._segment_samples):
            self._level = self._points[-1].level
            self._active = False
            return self._level

        seg_len = max(self._segment_samples[self._segment_index], 1)
        next_idx = self._sample_in_segment + 1
        u = next_idx / float(seg_len)
        p0 = self._points[self._segment_index]
        p1 = self._points[self._segment_index + 1]
        shaped = shape_unit(u, p0.curve)
        val = p0.level + (p1.level - p0.level) * shaped
        out = _flush_denormal_unchecked(min(max(val, 0.0), 1.0))
        self._level = out
        self._sample_in_segment = next_idx

        if self._sample_in_segment >= seg_len:
            self._level = p1.level
            self._segment_index += 1
            self._sample_in_segment = 0
            self._advance_zero_segments()
        return out

    def process_block(self, output: list[float]) -> None:
        """Fill ``output`` with sample-accurate MSEG values."""
        if not isinstance(output, list):
            raise EnvelopeLfoError.out_of_range(
                "output", "output must be a mutable list"
            )
        validate_block_len(len(output))
        for i in range(len(output)):
            output[i] = self.next_sample()
