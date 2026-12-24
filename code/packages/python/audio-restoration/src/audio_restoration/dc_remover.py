"""DC Offset Removal (``DcRemover``, ``remove_dc_mean``) and Stereo Phase Repair
(``PhaseRepair``, ``repair_stereo_phase``) (``AUD03``).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_restoration.error import (
    MAX_DC_POLE_R,
    MIN_DC_POLE_R,
    RestorationError,
    WorkBudget,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_channels,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_mutable_sequence_bounds,
    validate_sequence_bounds,
    write_back_inplace,
)

MAX_PHASE_LAG_FRAMES: int = 1_024


@dataclass(frozen=True, slots=True)
class DcRemoverConfig:
    """Configuration for ``DcRemover``."""

    pole_r: float = 0.995


class _DcChannelState:
    __slots__ = ("x_prev", "y_prev")

    def __init__(self) -> None:
        self.x_prev: float = 0.0
        self.y_prev: float = 0.0

    def clone(self) -> _DcChannelState:
        st = _DcChannelState()
        st.x_prev = self.x_prev
        st.y_prev = self.y_prev
        return st

    def reset(self) -> None:
        self.x_prev = 0.0
        self.y_prev = 0.0


class DcRemover:
    """Self-contained passive 1-pole DC-blocking high-pass filter (``AUD03``)."""

    __slots__ = ("_pole_r", "_gain", "_channels", "_states")

    def __init__(
        self, channels: int, config: DcRemoverConfig | None = None
    ) -> None:
        cfg = DcRemoverConfig() if config is None else config
        if not isinstance(cfg, DcRemoverConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a DcRemoverConfig"
            )
        ch = validate_channels(channels)
        r = validate_finite_range("pole_r", cfg.pole_r, MIN_DC_POLE_R, MAX_DC_POLE_R)
        one_minus_r = 1.0 - r
        if not math.isfinite(one_minus_r) or one_minus_r <= 0.0:
            raise RestorationError.unstable_filter(
                f"1 - R must be strictly positive, got {one_minus_r}"
            )
        self._pole_r = r
        self._gain = 0.5 * (1.0 + r)
        self._channels = ch
        self._states = [_DcChannelState() for _ in range(ch)]

    def pole_r(self) -> float:
        """Configured pole radius ``R`` (``|p| < 1.0``)."""
        return self._pole_r

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def reset(self) -> None:
        """Zero all filter delay memory."""
        for st in self._states:
            st.reset()

    def clone(self) -> DcRemover:
        """Return a deep copy for staged transactional execution."""
        copy = DcRemover(self._channels, DcRemoverConfig(self._pole_r))
        copy._states = [st.clone() for st in self._states]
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

        st = self._states[channel_idx].clone()
        staged: list[float] = []
        r = self._pole_r
        gain = self._gain
        for raw in buf:
            budget.charge(1)
            x = flush_denormal_unchecked(float(raw))
            y_raw = gain * (x - st.x_prev) + r * st.y_prev
            y = finish_output_sample(y_raw)
            st.x_prev = x
            st.y_prev = y
            staged.append(y)

        write_back_inplace(buf, staged)
        self._states[channel_idx] = st


def remove_dc_mean_inplace(samples: MutableSequence[float]) -> float:
    """Subtract exact Neumaier-compensated mean in-place, returning removed mean."""
    buf = validate_mutable_sequence_bounds(samples, "sample")
    budget = WorkBudget()
    validate_mono_samples_with_budget(buf, "sample", budget)
    n = len(buf)
    if n == 0:
        return 0.0

    s = 0.0
    c = 0.0
    budget.charge(n)
    for raw in buf:
        x = flush_denormal_unchecked(float(raw))
        t = s + x
        c += (s - t) + x if abs(s) >= abs(x) else (x - t) + s
        s = t
    mean = flush_denormal_unchecked((s + c) / float(n))
    if not math.isfinite(mean):
        raise RestorationError.non_finite_output()

    staged: list[float] = []
    budget.charge(n)
    for raw in buf:
        staged.append(finish_output_sample(float(raw) - mean))
    write_back_inplace(buf, staged)
    return mean


def remove_dc_mean(samples: Sequence[float]) -> tuple[list[float], float]:
    """Offline Neumaier-compensated mean subtraction returning ``(cleaned, mean)``."""
    seq = validate_sequence_bounds(samples, "sample")
    out = [
        float(x) if isinstance(x, int | float) and not isinstance(x, bool) else x
        for x in seq
    ]  # type: ignore[misc]
    mean = remove_dc_mean_inplace(out)  # type: ignore[arg-type]
    return out, mean


@dataclass(frozen=True, slots=True)
class PhaseRepairConfig:
    """Configuration for stereo polarity & inter-channel time/phase alignment."""

    max_delay_frames: int = 64
    auto_polarity: bool = True
    min_correlation: float = 0.1

    def validate(self) -> PhaseRepairConfig:
        """Validate configuration bounds."""
        lag = validate_int_no_bool("max_delay_frames", self.max_delay_frames)
        if lag < 0 or lag > MAX_PHASE_LAG_FRAMES:
            raise RestorationError.limit_exceeded(
                "MAX_PHASE_LAG_FRAMES", lag, MAX_PHASE_LAG_FRAMES
            )
        if not isinstance(self.auto_polarity, bool):
            raise RestorationError.invalid_parameter("auto_polarity", "must be a bool")
        mc = validate_finite_range("min_correlation", self.min_correlation, 0.0, 0.99)
        return PhaseRepairConfig(lag, self.auto_polarity, mc)


class PhaseRepair:
    """Stereo polarity & delay-skew phase repair processor."""

    __slots__ = ("_config", "_last_lag", "_last_inverted")

    def __init__(self, config: PhaseRepairConfig | None = None) -> None:
        cfg = PhaseRepairConfig() if config is None else config
        if not isinstance(cfg, PhaseRepairConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a PhaseRepairConfig"
            )
        self._config = cfg.validate()
        self._last_lag = 0
        self._last_inverted = False

    def last_detected_lag(self) -> int:
        """Return lag (in frames) detected during the last ``process`` call."""
        return self._last_lag

    def last_polarity_inverted(self) -> bool:
        """Return whether polarity inversion was applied on the right channel."""
        return self._last_inverted

    def process(
        self, left: Sequence[float], right: Sequence[float]
    ) -> tuple[list[float], list[float]]:
        """Align ``right`` to ``left`` (polarity + integer lag) atomically."""
        budget = WorkBudget()
        validate_mono_samples_with_budget(left, "left", budget)
        validate_mono_samples_with_budget(right, "right", budget)
        if len(left) != len(right):
            raise RestorationError.shape_mismatch(
                f"left length {len(left)} != right length {len(right)}"
            )
        n = len(left)
        if n == 0:
            self._last_lag = 0
            self._last_inverted = False
            return [], []

        l_clean = [flush_denormal_unchecked(float(x)) for x in left]
        r_clean = [flush_denormal_unchecked(float(x)) for x in right]

        scan_n = min(n, 8_192)
        max_lag = min(self._config.max_delay_frames, max(0, scan_n - 1))

        best_lag = 0
        best_corr = 0.0
        best_abs = -1.0
        for lag in range(-max_lag, max_lag + 1):
            start_l = max(0, lag)
            start_r = max(0, -lag)
            ov = scan_n - abs(lag)
            if ov <= 0:
                continue
            budget.charge(ov)
            num = 0.0
            el = 0.0
            er = 0.0
            for i in range(ov):
                lv = l_clean[start_l + i]
                rv = r_clean[start_r + i]
                num += lv * rv
                el += lv * lv
                er += rv * rv
            denom = math.sqrt(el * er)
            corr = (num / denom) if denom > 1.0e-24 else 0.0
            score = abs(corr)
            if score > best_abs + 1.0e-12 or (
                abs(score - best_abs) <= 1.0e-12 and abs(lag) < abs(best_lag)
            ):
                best_abs = score
                best_corr = corr
                best_lag = lag

        if best_abs < self._config.min_correlation:
            best_lag = 0
            invert = False
        else:
            invert = self._config.auto_polarity and best_corr < 0.0

        sign = -1.0 if invert else 1.0
        r_out = [0.0] * n
        budget.charge(n)
        for i in range(n):
            src_idx = i - best_lag
            if 0 <= src_idx < n:
                r_out[i] = finish_output_sample(r_clean[src_idx] * sign)

        l_out = [finish_output_sample(x) for x in l_clean]
        self._last_lag = best_lag
        self._last_inverted = invert
        return l_out, r_out


def repair_stereo_phase(
    left: Sequence[float],
    right: Sequence[float],
    *,
    max_delay_frames: int = 64,
    auto_polarity: bool = True,
) -> tuple[list[float], list[float]]:
    """Repair polarity inversion and inter-channel delay skew on stereo pairs."""
    proc = PhaseRepair(
        PhaseRepairConfig(
            max_delay_frames=max_delay_frames, auto_polarity=auto_polarity
        )
    )
    return proc.process(left, right)
