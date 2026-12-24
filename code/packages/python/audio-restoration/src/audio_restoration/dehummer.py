"""50/60 Hz Harmonic & Adaptive De-Hummer (``DeHummer``, ``AUD03``)."""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import Enum

from audio_restoration.error import (
    MAX_HUM_HARMONICS,
    NYQUIST_GUARD_RATIO,
    BiquadCoeffs,
    BiquadState,
    RestorationError,
    WorkBudget,
    finalize_biquad,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_channels,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_mutable_sequence_bounds,
    validate_positive_nonzero,
    validate_sample_rate,
    validate_sequence_bounds,
    write_back_inplace,
)


class HumFrequency(Enum):
    """Mains hum fundamental frequency (``50.0 Hz`` or ``60.0 Hz``)."""

    HZ_50 = 50.0
    HZ_60 = 60.0

    def hz(self) -> float:
        """Fundamental frequency in Hertz."""
        return float(self.value)


@dataclass(frozen=True, slots=True)
class DeHummerConfig:
    """Configuration for ``DeHummer``."""

    fundamental: HumFrequency = HumFrequency.HZ_60
    harmonics: int = 5
    q: float = 30.0
    adaptive_tracking: bool = False
    track_window_hz: float = 2.0


class _NotchStage:
    __slots__ = ("freq_hz", "coeffs", "states")

    def __init__(self, freq_hz: float, coeffs: BiquadCoeffs, channels: int) -> None:
        self.freq_hz = freq_hz
        self.coeffs = coeffs
        self.states = [BiquadState() for _ in range(channels)]

    def clone(self) -> _NotchStage:
        st = _NotchStage(self.freq_hz, self.coeffs, len(self.states))
        st.states = [s.clone() for s in self.states]
        return st


def _design_notch_stages(
    sr: float,
    ch: int,
    f0: float,
    harmonics: int,
    q: float,
) -> list[_NotchStage]:
    nyquist_limit = NYQUIST_GUARD_RATIO * sr
    stages: list[_NotchStage] = []
    for h in range(1, harmonics + 1):
        freq_hz = f0 * float(h)
        if freq_hz >= nyquist_limit:
            break
        w0 = (2.0 * math.pi * freq_hz) / sr
        cos_w0 = math.cos(w0)
        sin_w0 = math.sin(w0)
        alpha = sin_w0 / (2.0 * q)
        if not math.isfinite(alpha) or alpha <= 0.0:
            raise RestorationError.unstable_filter(
                f"invalid notch alpha for harmonic {h} ({freq_hz} Hz)"
            )
        coeffs = finalize_biquad(
            1.0,
            -2.0 * cos_w0,
            1.0,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        )
        stages.append(_NotchStage(freq_hz, coeffs, ch))
    return stages


def _goertzel_power(
    samples: Sequence[float], freq_hz: float, sr: float, budget: WorkBudget
) -> float:
    """Bounded Goertzel tone power probe at ``freq_hz``."""
    n = min(len(samples), 8_192)
    if n <= 0:
        return 0.0
    w = (2.0 * math.pi * freq_hz) / sr
    coeff = 2.0 * math.cos(w)
    s0 = 0.0
    s1 = 0.0
    s2 = 0.0
    budget.charge(n)
    for i in range(n):
        s0 = float(samples[i]) + coeff * s1 - s2
        s2 = s1
        s1 = s0
    return max(0.0, s1 * s1 + s2 * s2 - coeff * s1 * s2)


class DeHummer:
    """Self-contained pole-checked harmonic notch cascade (``AUD03``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_tracked_fundamental_hz",
        "_stages",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: DeHummerConfig | None = None,
    ) -> None:
        cfg = DeHummerConfig() if config is None else config
        if not isinstance(cfg, DeHummerConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a DeHummerConfig"
            )
        if not isinstance(cfg.fundamental, HumFrequency):
            raise RestorationError.invalid_parameter(
                "fundamental", "must be a HumFrequency"
            )
        if not isinstance(cfg.adaptive_tracking, bool):
            raise RestorationError.invalid_parameter(
                "adaptive_tracking", "must be a bool"
            )
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        harmonics = validate_int_no_bool("harmonics", cfg.harmonics)
        if harmonics < 0:
            raise RestorationError.invalid_parameter("harmonics", "must be >= 1")
        if harmonics == 0:
            raise RestorationError.zero_dimension("harmonics")
        if harmonics > MAX_HUM_HARMONICS:
            raise RestorationError.limit_exceeded(
                "MAX_HUM_HARMONICS", harmonics, MAX_HUM_HARMONICS
            )
        q = validate_positive_nonzero("q", cfg.q, 1.0, 100.0)
        tw = validate_finite_range("track_window_hz", cfg.track_window_hz, 0.1, 5.0)

        f0 = cfg.fundamental.hz()
        self._sample_rate_hz = sr
        self._channels = ch
        self._config = DeHummerConfig(
            cfg.fundamental, harmonics, q, cfg.adaptive_tracking, tw
        )
        self._tracked_fundamental_hz = f0
        self._stages = _design_notch_stages(sr, ch, f0, harmonics, q)

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def stage_count(self) -> int:
        """Number of active notch filter stages."""
        return len(self._stages)

    def tracked_fundamental_hz(self) -> float:
        """Currently active fundamental frequency in Hertz."""
        return self._tracked_fundamental_hz

    def stage_max_pole_radius(self, stage_idx: int) -> float | None:
        """Return exact discrete pole radius ``< 1.0`` for ``stage_idx``."""
        if 0 <= stage_idx < len(self._stages):
            return self._stages[stage_idx].coeffs.max_pole_radius
        return None

    def reset(self) -> None:
        """Zero all biquad delay memory across every stage."""
        for st in self._stages:
            for bs in st.states:
                bs.reset()

    def clone(self) -> DeHummer:
        """Return a deep copy for staged transactional execution."""
        copy = DeHummer(self._sample_rate_hz, self._channels, self._config)
        copy._tracked_fundamental_hz = self._tracked_fundamental_hz
        copy._stages = [s.clone() for s in self._stages]
        return copy

    def process(self, channel_idx: int, samples: Sequence[float]) -> list[float]:
        """Process a single channel slice, returning a new buffer (atomic on error)."""
        seq = validate_sequence_bounds(samples, "sample")
        out = list(seq)
        budget = WorkBudget()
        self.process_channel_with_budget(channel_idx, out, budget)
        return out

    def process_inplace(
        self, channel_idx: int, samples: MutableSequence[float]
    ) -> None:
        """Process a single channel slice in-place atomically."""
        buf = validate_mutable_sequence_bounds(samples, "sample")
        budget = WorkBudget()
        self.process_channel_with_budget(channel_idx, buf, budget)

    def process_channel_with_budget(
        self,
        channel_idx: int,
        samples: MutableSequence[float],
        budget: WorkBudget,
    ) -> None:
        """Process a channel slice in-place charging ``budget``."""
        if (
            isinstance(channel_idx, bool)
            or not isinstance(channel_idx, int)
            or channel_idx < 0
            or channel_idx >= self._channels
        ):
            raise RestorationError.shape_mismatch(
                f"channel index {channel_idx} out of range ({self._channels} channels)"
            )
        buf = validate_mutable_sequence_bounds(samples, "sample")
        validate_mono_samples_with_budget(buf, "sample", budget)
        if not buf:
            return

        stages = [st.clone() for st in self._stages]
        tracked_f0 = self._tracked_fundamental_hz
        if self._config.adaptive_tracking and len(samples) >= 256:
            nom = self._config.fundamental.hz()
            win = self._config.track_window_hz
            best_f = nom
            best_pow = -1.0
            for step in range(-10, 11):
                cand_f = nom + (win * float(step) / 10.0)
                if cand_f <= 1.0 or cand_f >= (
                    NYQUIST_GUARD_RATIO * self._sample_rate_hz
                ):
                    continue
                p = _goertzel_power(samples, cand_f, self._sample_rate_hz, budget)
                if p > best_pow:
                    best_pow = p
                    best_f = cand_f
            if abs(best_f - tracked_f0) > 1.0e-3:
                new_stages = _design_notch_stages(
                    self._sample_rate_hz,
                    self._channels,
                    best_f,
                    self._config.harmonics,
                    self._config.q,
                )
                for idx in range(min(len(stages), len(new_stages))):
                    new_stages[idx].states = stages[idx].states
                stages = new_stages
                tracked_f0 = best_f

        staged_out: list[float] = []
        for raw in samples:
            budget.charge(1)
            y = flush_denormal_unchecked(float(raw))
            for st in stages:
                budget.charge(1)
                y = st.states[channel_idx].process_sample(st.coeffs, y)
            staged_out.append(finish_output_sample(y))

        write_back_inplace(buf, staged_out)
        self._stages = stages
        self._tracked_fundamental_hz = tracked_f0
