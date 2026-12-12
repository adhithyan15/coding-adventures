"""Through-Zero Flanger (``ThroughZeroFlanger``, ``ThroughZeroFlangerConfig``).

Mirrors ``daw-time-fx/src/flanger.rs`` (DAW06): dual delay lines per channel
(fixed reference line ``D_ref`` + LFO-modulated line ``D_mod(t)``) whose
relative delay crosses smoothly through zero for true comb sweeps and deep
null cancellation.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from daw_time_fx.error import (
    MAX_FLANGER_DELAY_MS,
    MAX_LFO_RATE_HZ,
    RingDelayLine,
    TimeFxError,
    _to_exact_int,
    advance_phase,
    convex_mix,
    flush_denormal,
    seconds_to_samples_checked,
    validate_block_mutable,
    validate_channels,
    validate_feedback,
    validate_range,
    validate_sample_rate,
)


@dataclass(frozen=True)
class ThroughZeroFlangerConfig:
    """Configuration for ``ThroughZeroFlanger``."""

    center_delay_ms: float = 3.0
    depth_ms: float = 2.5
    rate_hz: float = 0.35
    feedback: float = 0.25
    phase_spread: float = 0.25
    invert: bool = True
    mix: float = 0.7


class ThroughZeroFlanger:
    """Dual-delay Through-Zero Flanger processor (DAW06)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_ref_lines",
        "_mod_lines",
        "_lfo_phase",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: ThroughZeroFlangerConfig | None = None,
    ) -> None:
        cfg = ThroughZeroFlangerConfig() if config is None else config
        if not isinstance(cfg, ThroughZeroFlangerConfig):
            raise TimeFxError.shape_mismatch(
                "config must be a ThroughZeroFlangerConfig"
            )
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        max_delay_samples, clean_cfg = _validate_flanger_config(sr, cfg)
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: ThroughZeroFlangerConfig = clean_cfg
        self._ref_lines: list[RingDelayLine] = [
            RingDelayLine(max_delay_samples) for _ in range(ch)
        ]
        self._mod_lines: list[RingDelayLine] = [
            RingDelayLine(max_delay_samples) for _ in range(ch)
        ]
        self._lfo_phase: float = 0.0

    def clone(self) -> ThroughZeroFlanger:
        """Return a deep independent copy of this processor."""
        copy_obj = ThroughZeroFlanger.__new__(ThroughZeroFlanger)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._channels = self._channels
        copy_obj._config = self._config
        copy_obj._ref_lines = [line.clone() for line in self._ref_lines]
        copy_obj._mod_lines = [line.clone() for line in self._mod_lines]
        copy_obj._lfo_phase = self._lfo_phase
        return copy_obj

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ThroughZeroFlanger):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._ref_lines == other._ref_lines
            and self._mod_lines == other._mod_lines
            and self._lfo_phase == other._lfo_phase
        )

    def reset(self) -> None:
        """Reset both reference and modulated delay lines and LFO phase to zero."""
        for line in self._ref_lines:
            line.reset()
        for line in self._mod_lines:
            line.reset()
        self._lfo_phase = 0.0

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def channels(self) -> int:
        return self._channels

    def config(self) -> ThroughZeroFlangerConfig:
        return self._config

    def current_relative_delay_samples(self, channel: int) -> float:
        """Return instantaneous relative delay ``D_mod - D_ref`` in samples."""
        ch = _to_exact_int("channel", channel)
        if ch < 0 or ch >= self._channels:
            raise TimeFxError.shape_mismatch(f"channel {ch} >= {self._channels}")
        ch_phase = self._channel_phase(self._lfo_phase, ch)
        depth_samples = self._config.depth_ms * 0.001 * self._sample_rate_hz
        return flush_denormal(depth_samples * math.sin(ch_phase))

    def process_block(self, channels: Sequence[list[float]]) -> None:
        """Process a multichannel block in-place transactionally."""
        frames, dry_channels = validate_block_mutable(channels, self._channels)
        if frames == 0:
            return

        ref_views = [line.staged_view() for line in self._ref_lines]
        mod_views = [line.staged_view() for line in self._mod_lines]
        phase = self._lfo_phase
        num_ch = self._channels
        staged_out = [[0.0] * frames for _ in range(num_ch)]

        sr = self._sample_rate_hz
        d_ref = self._config.center_delay_ms * 0.001 * sr
        depth_samples = self._config.depth_ms * 0.001 * sr
        max_d = float(self._mod_lines[0].max_delay_samples)
        fb = self._config.feedback
        mix = self._config.mix
        sign = -1.0 if self._config.invert else 1.0
        rate = self._config.rate_hz

        for f in range(frames):
            for c in range(num_ch):
                dry = dry_channels[c][f]
                ch_phase = self._channel_phase(phase, c)
                d_mod = max(0.0, min(d_ref + depth_samples * math.sin(ch_phase), max_d))

                ref_view = ref_views[c]
                mod_view = mod_views[c]
                ref_tap = ref_view.read_fractional(d_ref, dry)
                mod_tap = mod_view.read_fractional(d_mod, dry)
                mod_fb_tap = (
                    mod_view.read_fractional(1.0, None) if d_mod < 1.0 else mod_tap
                )

                ref_view.push(dry)
                mod_write = flush_denormal(dry + fb * mod_fb_tap)
                mod_view.push(mod_write)

                wet = convex_mix(ref_tap, sign * mod_tap, 0.5)
                staged_out[c][f] = convex_mix(dry, wet, mix)

            phase = advance_phase(phase, rate, sr)

        for c in range(num_ch):
            channels[c][:] = staged_out[c]
        for c in range(num_ch):
            self._ref_lines[c].commit_staged(ref_views[c].staged)
            self._mod_lines[c].commit_staged(mod_views[c].staged)
        self._lfo_phase = phase

    def _channel_phase(self, base_phase: float, channel: int) -> float:
        if self._channels > 1:
            return base_phase + (
                self._config.phase_spread
                * math.tau
                * float(channel)
                / float(self._channels)
            )
        return base_phase


def _validate_flanger_config(
    sample_rate_hz: float,
    config: ThroughZeroFlangerConfig,
) -> tuple[int, ThroughZeroFlangerConfig]:
    if not isinstance(config.invert, bool):
        raise TimeFxError.out_of_range("invert", "invert must be a bool")
    center_ms = validate_range(
        "center_delay_ms", config.center_delay_ms, 0.0, MAX_FLANGER_DELAY_MS
    )
    depth_ms = validate_range("depth_ms", config.depth_ms, 0.0, center_ms)
    rate_hz = validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)
    feedback = validate_feedback("feedback", config.feedback)
    phase_spread = validate_range("phase_spread", config.phase_spread, 0.0, 1.0)
    mix = validate_range("mix", config.mix, 0.0, 1.0)

    total_s = (center_ms + depth_ms) * 0.001
    max_samples = max(
        seconds_to_samples_checked("flanger_delay_seconds", total_s, sample_rate_hz), 2
    )
    clean_cfg = ThroughZeroFlangerConfig(
        center_delay_ms=center_ms,
        depth_ms=depth_ms,
        rate_hz=rate_hz,
        feedback=feedback,
        phase_spread=phase_spread,
        invert=config.invert,
        mix=mix,
    )
    return max_samples, clean_cfg
