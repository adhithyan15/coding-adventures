"""All-Pass Phaser (``Phaser``, ``PhaserConfig``).

Mirrors ``daw-time-fx/src/phaser.rs`` (DAW06): cascades ``1..=MAX_STAGES`` (16)
bilinear 1st-order all-pass stages per channel swept exponentially by an LFO
strictly below Nyquist (``0 < min_freq_hz <= max_freq_hz < 0.495 * sr``), with
bounded feedback (|g| <= 0.995) and FTZ denormal flushing.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from daw_time_fx.error import (
    MAX_LFO_RATE_HZ,
    MAX_STAGES,
    TimeFxError,
    _format_bounded_int,
    _to_exact_int,
    advance_phase,
    convex_mix,
    flush_denormal,
    validate_block_mutable,
    validate_channels,
    validate_feedback,
    validate_nyquist_freq,
    validate_range,
    validate_sample_rate,
)


@dataclass(frozen=True)
class PhaserConfig:
    """Configuration for ``Phaser``."""

    stages: int = 6
    min_freq_hz: float = 250.0
    max_freq_hz: float = 2_400.0
    rate_hz: float = 0.5
    feedback: float = 0.5
    phase_spread: float = 0.25
    mix: float = 0.5


class _PhaserChannelState:
    __slots__ = ("stages", "prev_out")

    def __init__(self, num_stages: int) -> None:
        self.stages: list[float] = [0.0] * num_stages
        self.prev_out: float = 0.0

    def clone(self) -> _PhaserChannelState:
        copy_st = _PhaserChannelState.__new__(_PhaserChannelState)
        copy_st.stages = self.stages.copy()
        copy_st.prev_out = self.prev_out
        return copy_st

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _PhaserChannelState):
            return NotImplemented
        return self.prev_out == other.prev_out and self.stages == other.stages


class Phaser:
    """Cascaded 1st-order All-Pass Phaser processor (DAW06)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_state",
        "_lfo_phase",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: PhaserConfig | None = None,
    ) -> None:
        cfg = PhaserConfig() if config is None else config
        if not isinstance(cfg, PhaserConfig):
            raise TimeFxError.shape_mismatch("config must be a PhaserConfig")
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        clean_cfg = _validate_phaser_config(sr, cfg)
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: PhaserConfig = clean_cfg
        self._state: list[_PhaserChannelState] = [
            _PhaserChannelState(clean_cfg.stages) for _ in range(ch)
        ]
        self._lfo_phase: float = 0.0

    def clone(self) -> Phaser:
        """Return a deep independent copy of this processor."""
        copy_obj = Phaser.__new__(Phaser)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._channels = self._channels
        copy_obj._config = self._config
        copy_obj._state = [st.clone() for st in self._state]
        copy_obj._lfo_phase = self._lfo_phase
        return copy_obj

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Phaser):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._state == other._state
            and self._lfo_phase == other._lfo_phase
        )

    def reset(self) -> None:
        """Reset all all-pass filter states and LFO phase to zero."""
        num_stages = self._config.stages
        for ch_st in self._state:
            ch_st.stages = [0.0] * num_stages
            ch_st.prev_out = 0.0
        self._lfo_phase = 0.0

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def channels(self) -> int:
        return self._channels

    def config(self) -> PhaserConfig:
        return self._config

    def process_block(self, channels: Sequence[list[float]]) -> None:
        """Process a multichannel block in-place transactionally."""
        frames, dry_channels = validate_block_mutable(channels, self._channels)
        if frames == 0:
            return

        next_state = [st.clone() for st in self._state]
        phase = self._lfo_phase
        num_ch = self._channels
        staged_out = [[0.0] * frames for _ in range(num_ch)]

        min_hz = self._config.min_freq_hz
        ratio = self._config.max_freq_hz / min_hz
        fb = self._config.feedback
        mix = self._config.mix
        spread = self._config.phase_spread
        rate = self._config.rate_hz
        sr = self._sample_rate_hz
        num_stages = self._config.stages

        for f in range(frames):
            for c in range(num_ch):
                ch_state = next_state[c]
                dry = dry_channels[c][f]
                if num_ch > 1:
                    ch_phase = phase + spread * math.tau * float(c) / float(num_ch)
                else:
                    ch_phase = phase
                lfo_u = 0.5 * (1.0 + math.sin(ch_phase))
                fc = min_hz * (ratio ** lfo_u)
                t = math.tan(math.pi * fc / sr)
                a = (t - 1.0) / (t + 1.0)

                sig = flush_denormal(dry + fb * ch_state.prev_out)
                stages = ch_state.stages
                for k in range(num_stages):
                    y = flush_denormal(a * sig + stages[k])
                    stages[k] = flush_denormal(sig - a * y)
                    sig = y
                ch_state.prev_out = sig
                staged_out[c][f] = convex_mix(dry, sig, mix)

            phase = advance_phase(phase, rate, sr)

        for c in range(num_ch):
            channels[c][:] = staged_out[c]
        self._state = next_state
        self._lfo_phase = phase


def _validate_phaser_config(
    sample_rate_hz: float,
    config: PhaserConfig,
) -> PhaserConfig:
    stages = _to_exact_int("stages", config.stages)
    if stages < 0:
        raise TimeFxError.out_of_range(
            "stages", f"{_format_bounded_int(stages)} must be >= 1"
        )
    if stages == 0:
        raise TimeFxError.zero_dimension("stages")
    if stages > MAX_STAGES:
        raise TimeFxError.limit_exceeded("MAX_STAGES", stages, MAX_STAGES)

    min_hz = validate_nyquist_freq("min_freq_hz", config.min_freq_hz, sample_rate_hz)
    max_hz = validate_nyquist_freq("max_freq_hz", config.max_freq_hz, sample_rate_hz)
    if min_hz > max_hz:
        raise TimeFxError.out_of_range(
            "min_freq_hz", f"min_freq_hz ({min_hz}) > max_freq_hz ({max_hz})"
        )
    rate_hz = validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)
    feedback = validate_feedback("feedback", config.feedback)
    phase_spread = validate_range("phase_spread", config.phase_spread, 0.0, 1.0)
    mix = validate_range("mix", config.mix, 0.0, 1.0)
    return PhaserConfig(
        stages=stages,
        min_freq_hz=min_hz,
        max_freq_hz=max_hz,
        rate_hz=rate_hz,
        feedback=feedback,
        phase_spread=phase_spread,
        mix=mix,
    )
