"""Modulated Stereo & Ping-Pong Tape Delay (``TapeDelay``, ``DelayMode``).

Mirrors ``daw-time-fx/src/delay.rs`` (DAW06): 4-point cubic Hermite fractional
delay interpolation up to ``MAX_DELAY_SECONDS`` (10.0 s), bounded feedback
(|g| <= 0.995) with proved passive energy decay, optional LFO wow/flutter delay
modulation, 1-pole tape damping lowpass, soft ``tanh`` tape saturation, and FTZ
denormal flushing.
"""

from __future__ import annotations

import enum
import math
from collections.abc import Sequence
from dataclasses import dataclass

from daw_time_fx.error import (
    MAX_DELAY_SECONDS,
    MAX_DRIVE,
    MAX_LFO_RATE_HZ,
    MAX_MOD_DEPTH_MS,
    RingDelayLine,
    TimeFxError,
    advance_phase,
    convex_mix,
    finalize_energy_sq,
    flush_denormal,
    lowpass_pole,
    seconds_to_samples_checked,
    validate_block_mutable,
    validate_channels,
    validate_feedback,
    validate_nyquist_freq,
    validate_range,
    validate_sample_rate,
)


class DelayMode(enum.Enum):
    """Stereo routing topology for ``TapeDelay``."""

    STEREO = "stereo"
    PING_PONG = "ping_pong"
    Stereo = "stereo"
    PingPong = "ping_pong"


@dataclass(frozen=True)
class TapeDelayConfig:
    """Configuration for ``TapeDelay``."""

    mode: DelayMode = DelayMode.STEREO
    delay_seconds: float = 0.25
    right_delay_seconds: float | None = None
    feedback: float = 0.4
    damping_hz: float | None = None
    wow_flutter_rate_hz: float = 0.5
    wow_flutter_depth_ms: float = 0.5
    saturation_drive: float = 1.0
    mix: float = 0.35


class TapeDelay:
    """Modulated Stereo & Ping-Pong Tape Delay processor (DAW06)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_damping_alpha",
        "_lines",
        "_lp_state",
        "_lfo_phase",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: TapeDelayConfig | None = None,
    ) -> None:
        cfg = TapeDelayConfig() if config is None else config
        if not isinstance(cfg, TapeDelayConfig):
            raise TimeFxError.shape_mismatch("config must be a TapeDelayConfig")
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        damping_alpha, max_delay_samples, clean_cfg = _validate_tape_config(
            sr, ch, cfg
        )
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: TapeDelayConfig = clean_cfg
        self._damping_alpha: float = damping_alpha
        self._lines: list[RingDelayLine] = [
            RingDelayLine(max_delay_samples) for _ in range(ch)
        ]
        self._lp_state: list[float] = [0.0] * ch
        self._lfo_phase: float = 0.0

    @classmethod
    def with_max_delay(
        cls,
        sample_rate_hz: float,
        channels: int,
        max_delay_seconds: float,
        config: TapeDelayConfig | None = None,
    ) -> TapeDelay:
        """Create a ``TapeDelay`` pre-allocated up to ``max_delay_seconds``."""
        cfg = TapeDelayConfig() if config is None else config
        if not isinstance(cfg, TapeDelayConfig):
            raise TimeFxError.shape_mismatch("config must be a TapeDelayConfig")
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        max_s = validate_range(
            "max_delay_seconds", max_delay_seconds, 0.0, MAX_DELAY_SECONDS
        )
        damping_alpha, needed_samples, clean_cfg = _validate_tape_config(sr, ch, cfg)
        cap_samples = max(
            seconds_to_samples_checked("max_delay_seconds", max_s, sr),
            needed_samples,
        )
        obj = cls.__new__(cls)
        obj._sample_rate_hz = sr
        obj._channels = ch
        obj._config = clean_cfg
        obj._damping_alpha = damping_alpha
        obj._lines = [RingDelayLine(cap_samples) for _ in range(ch)]
        obj._lp_state = [0.0] * ch
        obj._lfo_phase = 0.0
        return obj

    def clone(self) -> TapeDelay:
        """Return a deep independent copy of this processor."""
        copy_obj = TapeDelay.__new__(TapeDelay)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._channels = self._channels
        copy_obj._config = self._config
        copy_obj._damping_alpha = self._damping_alpha
        copy_obj._lines = [line.clone() for line in self._lines]
        copy_obj._lp_state = self._lp_state.copy()
        copy_obj._lfo_phase = self._lfo_phase
        return copy_obj

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TapeDelay):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._damping_alpha == other._damping_alpha
            and self._lines == other._lines
            and self._lp_state == other._lp_state
            and self._lfo_phase == other._lfo_phase
        )

    def set_config(self, config: TapeDelayConfig) -> None:
        """Update delay configuration transactionally; grows buffers if needed."""
        if not isinstance(config, TapeDelayConfig):
            raise TimeFxError.shape_mismatch("config must be a TapeDelayConfig")
        damping_alpha, needed_samples, clean_cfg = _validate_tape_config(
            self._sample_rate_hz, self._channels, config
        )
        if needed_samples > self._lines[0].max_delay_samples:
            new_lines: list[RingDelayLine] = []
            for line in self._lines:
                grown = RingDelayLine(needed_samples)
                src_cap = len(line.buf)
                dst_cap = len(grown.buf)
                keep = min(src_cap, dst_cap)
                for back in range(1, keep + 1):
                    src_idx = (line.write_idx + src_cap - back) % src_cap
                    dst_idx = (dst_cap - back) % dst_cap
                    grown.buf[dst_idx] = line.buf[src_idx]
                new_lines.append(grown)
            self._lines = new_lines
        self._config = clean_cfg
        self._damping_alpha = damping_alpha

    def reset(self) -> None:
        """Reset all delay lines, damping filters, and LFO phase to zero."""
        for line in self._lines:
            line.reset()
        self._lp_state = [0.0] * self._channels
        self._lfo_phase = 0.0

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def channels(self) -> int:
        return self._channels

    def config(self) -> TapeDelayConfig:
        return self._config

    def total_energy_sq(self) -> float:
        """Return Lyapunov delay-line + damping-filter energy ``V[n]``."""
        max_d = float(self._lines[0].max_delay_samples)
        base_left_s = self._config.delay_seconds
        base_right_s = (
            base_left_s
            if self._config.right_delay_seconds is None
            else self._config.right_delay_seconds
        )
        mod_samples = self._config.wow_flutter_depth_ms * 0.001 * self._sample_rate_hz
        a = self._damping_alpha
        lp_weight = a / (1.0 - a) if a < 1.0 else 0.0

        total = 0.0
        for c, line in enumerate(self._lines):
            base_s = base_left_s if c % 2 == 0 else base_right_s
            d_c = max(1.0, min(base_s * self._sample_rate_hz + mod_samples, max_d))
            if self._config.wow_flutter_depth_ms == 0.0 and d_c % 1.0 == 0.0:
                active_window_c = int(d_c)
            elif d_c < 2.0:
                active_window_c = 2
            else:
                active_window_c = math.floor(d_c) + 2
            active_window_c = min(active_window_c, len(line.buf))
            total += line.active_energy_sq(active_window_c)
            lp = self._lp_state[c]
            if lp_weight > 0.0 and lp != 0.0:
                total += lp_weight * (lp * lp)
        return finalize_energy_sq(total)

    def process_block(self, channels: Sequence[list[float]]) -> None:
        """Process a multichannel block in-place with strict transactional atomicity."""
        frames, dry_channels = validate_block_mutable(channels, self._channels)
        if frames == 0:
            return

        views = [line.staged_view() for line in self._lines]
        next_lp = self._lp_state.copy()
        phase = self._lfo_phase
        staged_out = [[0.0] * frames for _ in range(self._channels)]

        max_d = float(self._lines[0].max_delay_samples)
        base_left_s = self._config.delay_seconds
        base_right_s = (
            base_left_s
            if self._config.right_delay_seconds is None
            else self._config.right_delay_seconds
        )
        depth_samples = self._config.wow_flutter_depth_ms * 0.001 * self._sample_rate_hz
        a = self._damping_alpha
        one_minus_a = 1.0 - a
        drive = self._config.saturation_drive
        fb = self._config.feedback
        mix = self._config.mix
        is_ping_pong = self._config.mode == DelayMode.PING_PONG
        sr = self._sample_rate_hz
        rate = self._config.wow_flutter_rate_hz
        num_ch = self._channels

        for f in range(frames):
            lfo_u = 0.5 * (1.0 + math.sin(phase))
            mod_samples = depth_samples * lfo_u

            wet_taps = [0.0] * num_ch
            fb_taps = [0.0] * num_ch

            for c in range(num_ch):
                dry = dry_channels[c][f]
                base_s = base_left_s if c % 2 == 0 else base_right_s
                d = max(0.0, min(base_s * sr + mod_samples, max_d))
                view = views[c]
                wet = view.read_fractional(d, dry)
                fb_tap = view.read_fractional(1.0, None) if d < 1.0 else wet
                wet_taps[c] = wet
                fb_taps[c] = fb_tap

            for c in range(num_ch):
                dry = dry_channels[c][f]
                src_c = (c + 1) % num_ch if is_ping_pong else c
                raw_fb = fb_taps[src_c]
                lp = flush_denormal(one_minus_a * raw_fb + a * next_lp[c])
                next_lp[c] = lp

                shaped = _tape_saturate(lp, drive)
                write_sample = flush_denormal(dry + fb * shaped)
                views[c].push(write_sample)
                staged_out[c][f] = convex_mix(dry, wet_taps[c], mix)

            phase = advance_phase(phase, rate, sr)

        for c in range(num_ch):
            channels[c][:] = staged_out[c]
        for c in range(num_ch):
            self._lines[c].commit_staged(views[c].staged)
        self._lp_state = next_lp
        self._lfo_phase = phase


def _validate_tape_config(
    sample_rate_hz: float,
    channels: int,
    config: TapeDelayConfig,
) -> tuple[float, int, TapeDelayConfig]:
    if not isinstance(config.mode, DelayMode):
        raise TimeFxError.shape_mismatch("mode must be a DelayMode")
    if config.mode == DelayMode.PING_PONG and channels < 2:
        raise TimeFxError.shape_mismatch(
            "DelayMode::PingPong requires at least 2 channels"
        )
    delay_s = validate_range(
        "delay_seconds", config.delay_seconds, 0.0, MAX_DELAY_SECONDS
    )
    right_s = (
        delay_s
        if config.right_delay_seconds is None
        else validate_range(
            "right_delay_seconds",
            config.right_delay_seconds,
            0.0,
            MAX_DELAY_SECONDS,
        )
    )
    fb = validate_feedback("feedback", config.feedback)
    damping_hz = (
        min(0.35 * sample_rate_hz, 6_000.0)
        if config.damping_hz is None
        else validate_nyquist_freq("damping_hz", config.damping_hz, sample_rate_hz)
    )
    rate_hz = validate_range(
        "wow_flutter_rate_hz", config.wow_flutter_rate_hz, 0.0, MAX_LFO_RATE_HZ
    )
    depth_ms = validate_range(
        "wow_flutter_depth_ms", config.wow_flutter_depth_ms, 0.0, MAX_MOD_DEPTH_MS
    )
    drive = validate_range("saturation_drive", config.saturation_drive, 0.0, MAX_DRIVE)
    mix = validate_range("mix", config.mix, 0.0, 1.0)

    max_base_s = max(delay_s, right_s)
    total_s = min(max_base_s + depth_ms * 0.001, MAX_DELAY_SECONDS)
    needed_samples = max(
        seconds_to_samples_checked("delay_seconds", total_s, sample_rate_hz), 2
    )
    alpha = lowpass_pole(damping_hz, sample_rate_hz)
    clean_cfg = TapeDelayConfig(
        mode=config.mode,
        delay_seconds=delay_s,
        right_delay_seconds=None if config.right_delay_seconds is None else right_s,
        feedback=fb,
        damping_hz=None if config.damping_hz is None else damping_hz,
        wow_flutter_rate_hz=rate_hz,
        wow_flutter_depth_ms=depth_ms,
        saturation_drive=drive,
        mix=mix,
    )
    return alpha, needed_samples, clean_cfg


def _tape_saturate(x: float, drive: float) -> float:
    """Odd passive soft saturation ``tanh(drive * x) / drive``."""
    if drive < 1.0e-6:
        return flush_denormal(x)
    arg = drive * x
    if math.isfinite(arg):
        out = math.tanh(arg) / drive
    else:
        out = math.copysign(1.0, x) / drive
    return flush_denormal(out)
