"""Zipper-free parameter smoothers with FTZ denormal flushing (`DAW01`)."""

from __future__ import annotations

import math

from daw_envelope_lfo.error import (
    EnvelopeLfoError,
    _flush_denormal_unchecked,
    duration_to_samples,
    validate_block_len,
    validate_finite,
    validate_sample_rate,
    validate_stage_duration,
)

_SETTLE_EPSILON: float = 1.0e-12


class OnePoleSmoother:
    """Exponential one-pole parameter smoother."""

    def __init__(
        self, sample_rate_hz: float, time_seconds: float, initial_value: float
    ) -> None:
        rate = validate_sample_rate(sample_rate_hz)
        time = validate_stage_duration("time_seconds", time_seconds)
        init = _flush_denormal_unchecked(
            validate_finite("initial_value", initial_value)
        )
        self._sample_rate_hz: float = rate
        self._time_seconds: float = time
        self._coeff: float = self._compute_coeff(rate, time)
        self._current: float = init
        self._target: float = init

    @staticmethod
    def _compute_coeff(sample_rate_hz: float, time_seconds: float) -> float:
        if time_seconds == 0.0:
            return 0.0
        samples = time_seconds * sample_rate_hz
        if samples <= 0.0 or not math.isfinite(samples):
            return 0.0
        return _flush_denormal_unchecked(math.exp(-1.0 / samples))

    def set_target(self, target: float) -> None:
        """Set a new target value without snapping ``current``."""
        t = _flush_denormal_unchecked(validate_finite("target", target))
        self._target = t
        if self._coeff == 0.0:
            self._current = t

    def set_time(self, time_seconds: float) -> None:
        """Update the smoothing time constant in seconds."""
        time = validate_stage_duration("time_seconds", time_seconds)
        self._time_seconds = time
        self._coeff = self._compute_coeff(self._sample_rate_hz, time)
        if self._coeff == 0.0:
            self._current = self._target

    def reset(self, value: float) -> None:
        """Immediately snap both ``current`` and ``target`` to ``value``."""
        v = _flush_denormal_unchecked(validate_finite("value", value))
        self._current = v
        self._target = v

    def current(self) -> float:
        """Return current smoothed value."""
        return self._current

    def target(self) -> float:
        """Return target value."""
        return self._target

    def is_settled(self) -> bool:
        """Return whether ``current`` has settled within ``1e-12`` of ``target``."""
        return abs(self._current - self._target) <= _SETTLE_EPSILON

    def next_sample(self) -> float:
        """Advance by one sample and return the smoothed value."""
        if self._coeff == 0.0 or abs(self._current - self._target) <= _SETTLE_EPSILON:
            self._current = self._target
            return self._current
        raw_diff = self._current - self._target
        if math.isfinite(raw_diff):
            diff = _flush_denormal_unchecked(raw_diff)
            nxt = _flush_denormal_unchecked(self._target + self._coeff * diff)
        else:
            nxt = _flush_denormal_unchecked(
                (1.0 - self._coeff) * self._target + self._coeff * self._current
            )
        self._current = nxt
        return self._current

    def process_block(self, output: list[float]) -> None:
        """Fill ``output`` with smoothed samples, bounded by ``MAX_BLOCK_FRAMES``."""
        if not isinstance(output, list):
            raise EnvelopeLfoError.out_of_range(
                "output", "output must be a mutable list"
            )
        validate_block_len(len(output))
        for i in range(len(output)):
            output[i] = self.next_sample()


class LinearRampSmoother:
    """Sample-accurate linear ramp parameter smoother."""

    def __init__(
        self, sample_rate_hz: float, time_seconds: float, initial_value: float
    ) -> None:
        rate = validate_sample_rate(sample_rate_hz)
        time = validate_stage_duration("time_seconds", time_seconds)
        ramp_samples = duration_to_samples("time_seconds", time, rate)
        init = _flush_denormal_unchecked(
            validate_finite("initial_value", initial_value)
        )
        self._sample_rate_hz: float = rate
        self._time_seconds: float = time
        self._ramp_samples: int = ramp_samples
        self._remaining: int = 0
        self._current: float = init
        self._target: float = init
        self._step: float = 0.0

    @staticmethod
    def _compute_step(current: float, target: float, ramp_samples: int) -> float:
        n = float(ramp_samples)
        diff = target - current
        if math.isfinite(diff):
            step = diff / n
        elif ramp_samples >= 2:
            step = (target / n) - (current / n)
        else:
            step = 0.0
        if not math.isfinite(step):
            raise EnvelopeLfoError.non_finite_output()
        return step

    def set_target(self, target: float) -> None:
        """Set a new target value, ramping linearly over ``ramp_samples``."""
        t = _flush_denormal_unchecked(validate_finite("target", target))
        if self._ramp_samples == 0:
            self._target = t
            self._current = t
            self._remaining = 0
            self._step = 0.0
            return
        step = self._compute_step(self._current, t, self._ramp_samples)
        self._target = t
        self._remaining = self._ramp_samples
        self._step = step

    def set_time(self, time_seconds: float) -> None:
        """Update the ramp duration in seconds."""
        time = validate_stage_duration("time_seconds", time_seconds)
        ramp_samples = duration_to_samples("time_seconds", time, self._sample_rate_hz)
        if ramp_samples == 0:
            self._time_seconds = time
            self._ramp_samples = 0
            self._current = self._target
            self._remaining = 0
            self._step = 0.0
            return
        if self._remaining > 0:
            step = self._compute_step(self._current, self._target, ramp_samples)
            self._remaining = ramp_samples
            self._step = step
        self._time_seconds = time
        self._ramp_samples = ramp_samples

    def reset(self, value: float) -> None:
        """Immediately snap both ``current`` and ``target`` to ``value``."""
        v = _flush_denormal_unchecked(validate_finite("value", value))
        self._current = v
        self._target = v
        self._remaining = 0
        self._step = 0.0

    def current(self) -> float:
        """Return current ramp value."""
        return self._current

    def target(self) -> float:
        """Return target ramp value."""
        return self._target

    def is_settled(self) -> bool:
        """Return whether the linear ramp has completed."""
        return self._remaining == 0

    def next_sample(self) -> float:
        """Advance by one sample and return the linearly interpolated value."""
        if self._remaining == 0:
            return self._current
        if self._remaining == 1:
            self._remaining = 0
            self._step = 0.0
            self._current = self._target
            return self._current
        self._remaining -= 1
        self._current = _flush_denormal_unchecked(self._current + self._step)
        return self._current

    def process_block(self, output: list[float]) -> None:
        """Fill ``output`` with linearly ramped samples."""
        if not isinstance(output, list):
            raise EnvelopeLfoError.out_of_range(
                "output", "output must be a mutable list"
            )
        validate_block_len(len(output))
        for i in range(len(output)):
            output[i] = self.next_sample()
