"""Multi-Voice Stereo/Multichannel Chorus (``Chorus``, ``ChorusConfig``).

Mirrors ``daw-time-fx/src/chorus.rs`` (DAW06): up to ``MAX_VOICES`` (8)
LFO-modulated cubic-Hermite fractional delay taps per channel with configurable
phase spread across voices and channels, optional bounded feedback
(|g| <= 0.995), overflow-safe voice averaging, wet/dry mix, and FTZ flushing.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from daw_time_fx.error import (
    MAX_CHORUS_BASE_DELAY_MS,
    MAX_LFO_RATE_HZ,
    MAX_MOD_DEPTH_MS,
    MAX_VOICES,
    RingDelayLine,
    TimeFxError,
    _format_bounded_int,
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
class ChorusConfig:
    """Configuration for ``Chorus``."""

    voices: int = 4
    rate_hz: float = 0.8
    base_delay_ms: float = 7.0
    depth_ms: float = 3.5
    phase_spread: float = 1.0
    feedback: float = 0.0
    mix: float = 0.5


class Chorus:
    """Multi-Voice Chorus processor (DAW06)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_lines",
        "_lfo_phase",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: ChorusConfig | None = None,
    ) -> None:
        cfg = ChorusConfig() if config is None else config
        if not isinstance(cfg, ChorusConfig):
            raise TimeFxError.shape_mismatch("config must be a ChorusConfig")
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        max_delay_samples, clean_cfg = _validate_chorus_config(sr, cfg)
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: ChorusConfig = clean_cfg
        self._lines: list[RingDelayLine] = [
            RingDelayLine(max_delay_samples) for _ in range(ch)
        ]
        self._lfo_phase: float = 0.0

    def clone(self) -> Chorus:
        """Return a deep independent copy of this processor."""
        copy_obj = Chorus.__new__(Chorus)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._channels = self._channels
        copy_obj._config = self._config
        copy_obj._lines = [line.clone() for line in self._lines]
        copy_obj._lfo_phase = self._lfo_phase
        return copy_obj

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Chorus):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._lines == other._lines
            and self._lfo_phase == other._lfo_phase
        )

    def reset(self) -> None:
        """Reset all chorus delay lines and LFO phase to zero."""
        for line in self._lines:
            line.reset()
        self._lfo_phase = 0.0

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def channels(self) -> int:
        return self._channels

    def config(self) -> ChorusConfig:
        return self._config

    def process_block(self, channels: Sequence[list[float]]) -> None:
        """Process a multichannel audio block in-place transactionally."""
        frames, dry_channels = validate_block_mutable(channels, self._channels)
        if frames == 0:
            return

        views = [line.staged_view() for line in self._lines]
        phase = self._lfo_phase
        num_ch = self._channels
        staged_out = [[0.0] * frames for _ in range(num_ch)]

        voices = self._config.voices
        inv_voices = 1.0 / float(voices)
        sr = self._sample_rate_hz
        base_samples = self._config.base_delay_ms * 0.001 * sr
        depth_samples = self._config.depth_ms * 0.001 * sr
        max_d = float(self._lines[0].max_delay_samples)
        spread_rad = self._config.phase_spread * math.tau
        fb = self._config.feedback
        mix = self._config.mix
        rate = self._config.rate_hz

        for f in range(frames):
            for c in range(num_ch):
                dry = dry_channels[c][f]
                ch_offset = (float(c) * 0.5 / float(num_ch)) if num_ch > 1 else 0.0
                view = views[c]

                taps: list[float] = [0.0] * voices
                fb_taps: list[float] = [0.0] * voices
                max_abs = 0.0
                max_fb_abs = 0.0

                for v in range(voices):
                    voice_phase = phase + spread_rad * (
                        float(v) * inv_voices + ch_offset
                    )
                    lfo_u = 0.5 * (1.0 + math.sin(voice_phase))
                    d = max(0.0, min(base_samples + depth_samples * lfo_u, max_d))
                    tap = view.read_fractional(d, dry)
                    fb_tap = view.read_fractional(1.0, None) if d < 1.0 else tap
                    taps[v] = tap
                    fb_taps[v] = fb_tap
                    abs_tap = abs(tap)
                    if abs_tap > max_abs:
                        max_abs = abs_tap
                    abs_fb = abs(fb_tap)
                    if abs_fb > max_fb_abs:
                        max_fb_abs = abs_fb

                wet = _average_taps(taps, inv_voices, max_abs)
                fb_avg = _average_taps(fb_taps, inv_voices, max_fb_abs)
                write_sample = flush_denormal(dry + fb * fb_avg)
                view.push(write_sample)
                staged_out[c][f] = convex_mix(dry, wet, mix)

            phase = advance_phase(phase, rate, sr)

        for c in range(num_ch):
            channels[c][:] = staged_out[c]
        for c in range(num_ch):
            self._lines[c].commit_staged(views[c].staged)
        self._lfo_phase = phase


def _validate_chorus_config(
    sample_rate_hz: float,
    config: ChorusConfig,
) -> tuple[int, ChorusConfig]:
    voices = _to_exact_int("voices", config.voices)
    if voices < 0:
        raise TimeFxError.out_of_range(
            "voices", f"{_format_bounded_int(voices)} must be >= 1"
        )
    if voices == 0:
        raise TimeFxError.zero_dimension("voices")
    if voices > MAX_VOICES:
        raise TimeFxError.limit_exceeded("MAX_VOICES", voices, MAX_VOICES)

    rate_hz = validate_range("rate_hz", config.rate_hz, 0.0, MAX_LFO_RATE_HZ)
    base_delay_ms = validate_range(
        "base_delay_ms", config.base_delay_ms, 0.0, MAX_CHORUS_BASE_DELAY_MS
    )
    depth_ms = validate_range("depth_ms", config.depth_ms, 0.0, MAX_MOD_DEPTH_MS)
    phase_spread = validate_range("phase_spread", config.phase_spread, 0.0, 1.0)
    feedback = validate_feedback("feedback", config.feedback)
    mix = validate_range("mix", config.mix, 0.0, 1.0)

    total_s = (base_delay_ms + depth_ms) * 0.001
    max_samples = max(
        seconds_to_samples_checked("chorus_delay_seconds", total_s, sample_rate_hz), 2
    )
    clean_cfg = ChorusConfig(
        voices=voices,
        rate_hz=rate_hz,
        base_delay_ms=base_delay_ms,
        depth_ms=depth_ms,
        phase_spread=phase_spread,
        feedback=feedback,
        mix=mix,
    )
    return max_samples, clean_cfg


def _average_taps(taps: list[float], inv_count: float, max_abs: float) -> float:
    """Overflow-safe arithmetic mean across active voices (CWE-681)."""
    if max_abs > 1.0e290:
        acc = 0.0
        for t in taps:
            acc += t * inv_count
    else:
        acc = sum(taps) * inv_count
    return flush_denormal(acc)
