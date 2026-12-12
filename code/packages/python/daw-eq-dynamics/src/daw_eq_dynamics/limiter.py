"""Brickwall Lookahead True-Peak Limiter (``DAW05``)."""

from __future__ import annotations

import math
from collections import deque
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from daw_eq_dynamics.error import (
    MAX_CEILING_DB,
    MAX_LOOKAHEAD_MS,
    MAX_RELEASE_MS,
    MIN_CEILING_DB,
    TRUE_PEAK_PHASES,
    EqDynamicsError,
    db_to_linear,
    eval_polyphase_window_saturating,
    flush_denormal_unchecked,
    ms_to_samples,
    time_constant_coeff,
    validate_channels,
    validate_mutable_audio_block,
    validate_range,
    validate_sample_rate,
)


@dataclass(frozen=True, slots=True)
class LookaheadLimiterConfig:
    """Configuration for ``LookaheadLimiter``."""

    ceiling_db: float = -1.0
    lookahead_ms: float = 5.0
    release_ms: float = 50.0
    link_channels: bool = True


@dataclass(frozen=True, slots=True)
class LimiterTelemetry:
    """Telemetry returned by ``LookaheadLimiter.process_block``."""

    input_true_peak: float
    output_peak: float
    min_gain_applied: float
    limited_samples: int


@dataclass(frozen=True, slots=True)
class _ValidatedLimiter:
    config: LookaheadLimiterConfig
    ceiling_linear: float
    lookahead_frames: int
    release_coeff: float


class LookaheadLimiter:
    """Brickwall Lookahead True-Peak Limiter (``DAW05``)."""

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: LookaheadLimiterConfig | None = None,
    ) -> None:
        cfg = LookaheadLimiterConfig() if config is None else config
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        validated = _validate_limiter_config(sr, cfg)

        window_slots = 1 if validated.config.link_channels else ch
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: LookaheadLimiterConfig = validated.config
        self._ceiling_linear: float = validated.ceiling_linear
        self._lookahead_frames: int = validated.lookahead_frames
        self._release_coeff: float = validated.release_coeff
        self._delay_lines: list[list[float]] = (
            [[0.0] * validated.lookahead_frames for _ in range(ch)]
            if validated.lookahead_frames > 0
            else []
        )
        self._delay_pos: int = 0
        self._in_tp_hist: list[tuple[float, float, float]] = [
            (0.0, 0.0, 0.0) for _ in range(ch)
        ]
        self._out_tp_hist: list[tuple[float, float, float]] = [
            (0.0, 0.0, 0.0) for _ in range(ch)
        ]
        self._gain_windows: list[deque[tuple[int, float]]] = [
            deque() for _ in range(window_slots)
        ]
        self._gain_envelopes: list[float] = [1.0] * window_slots
        self._sample_counter: int = 0

    def clone(self) -> LookaheadLimiter:
        """Return an independent copy of this limiter."""
        copy_lim = LookaheadLimiter.__new__(LookaheadLimiter)
        copy_lim._sample_rate_hz = self._sample_rate_hz
        copy_lim._channels = self._channels
        copy_lim._config = self._config
        copy_lim._ceiling_linear = self._ceiling_linear
        copy_lim._lookahead_frames = self._lookahead_frames
        copy_lim._release_coeff = self._release_coeff
        copy_lim._delay_lines = [line.copy() for line in self._delay_lines]
        copy_lim._delay_pos = self._delay_pos
        copy_lim._in_tp_hist = self._in_tp_hist.copy()
        copy_lim._out_tp_hist = self._out_tp_hist.copy()
        copy_lim._gain_windows = [w.copy() for w in self._gain_windows]
        copy_lim._gain_envelopes = self._gain_envelopes.copy()
        copy_lim._sample_counter = self._sample_counter
        return copy_lim

    def _assign_from(self, other: LookaheadLimiter) -> None:
        self._delay_lines = other._delay_lines
        self._delay_pos = other._delay_pos
        self._in_tp_hist = other._in_tp_hist
        self._out_tp_hist = other._out_tp_hist
        self._gain_windows = other._gain_windows
        self._gain_envelopes = other._gain_envelopes
        self._sample_counter = other._sample_counter

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, LookaheadLimiter):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._ceiling_linear == other._ceiling_linear
            and self._lookahead_frames == other._lookahead_frames
            and self._release_coeff == other._release_coeff
            and self._delay_lines == other._delay_lines
            and self._delay_pos == other._delay_pos
            and self._in_tp_hist == other._in_tp_hist
            and self._out_tp_hist == other._out_tp_hist
            and self._gain_windows == other._gain_windows
            and self._gain_envelopes == other._gain_envelopes
            and self._sample_counter == other._sample_counter
        )

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def ceiling_linear(self) -> float:
        """Linear ceiling amplitude (``10^(ceiling_db / 20)`` in ``(0.0, 1.0]``)."""
        return self._ceiling_linear

    def lookahead_frames(self) -> int:
        """Lookahead delay in sample frames."""
        return self._lookahead_frames

    def config(self) -> LookaheadLimiterConfig:
        """Current validated configuration."""
        return self._config

    def reset(self) -> None:
        """Reset delay lines, history taps, and gain envelopes."""
        for line in self._delay_lines:
            line[:] = [0.0] * len(line)
        self._delay_pos = 0
        self._in_tp_hist = [(0.0, 0.0, 0.0) for _ in range(self._channels)]
        self._out_tp_hist = [(0.0, 0.0, 0.0) for _ in range(self._channels)]
        for w in self._gain_windows:
            w.clear()
        self._gain_envelopes = [1.0] * len(self._gain_envelopes)
        self._sample_counter = 0

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> LimiterTelemetry:
        """Process ``channels`` in-place through the brickwall true-peak limiter."""
        frames, staged_out = validate_mutable_audio_block(self._channels, channels)
        trial = self.clone()
        tel = trial._process_block_staged(staged_out, frames)
        for dst, src in zip(channels, staged_out, strict=True):
            dst[:] = src
        self._assign_from(trial)
        return tel

    def _process_block_staged(
        self, channels: list[list[float]], frames: int
    ) -> LimiterTelemetry:
        input_true_peak = 0.0
        output_peak = 0.0
        min_gain_applied = 1.0
        limited_samples = 0
        ceiling = self._ceiling_linear
        num_ch = self._channels

        for f in range(frames):
            ch_tp = [0.0] * num_ch
            frame_tp = 0.0

            for ch in range(num_ch):
                s = flush_denormal_unchecked(channels[ch][f])
                h0, h1, h2 = self._in_tp_hist[ch]
                tp = abs(s)
                tp = max(tp, eval_polyphase_window_saturating(h0, h1, h2, s))
                tp = max(tp, eval_polyphase_window_saturating(h1, h2, s, 0.0))
                if f == 1:
                    tp = max(tp, eval_polyphase_window_saturating(0.0, h2, s, 0.0))
                elif f == 2:
                    tp = max(tp, eval_polyphase_window_saturating(0.0, h1, h2, s))
                self._in_tp_hist[ch] = (h1, h2, s)
                ch_tp[ch] = tp
                if tp > frame_tp:
                    frame_tp = tp

            if frame_tp > input_true_peak:
                input_true_peak = frame_tp

            out_samples = [0.0] * num_ch
            for ch in range(num_ch):
                in_s = flush_denormal_unchecked(channels[ch][f])
                if self._lookahead_frames > 0:
                    line = self._delay_lines[ch]
                    delayed = line[self._delay_pos]
                    line[self._delay_pos] = in_s
                    out_samples[ch] = delayed
                else:
                    out_samples[ch] = in_s

            if self._config.link_channels:
                req_gain = (
                    min(max(ceiling / frame_tp, 0.0), 1.0)
                    if frame_tp > ceiling
                    else 1.0
                )
                target_gain = _push_sliding_min(
                    self._gain_windows[0],
                    self._sample_counter,
                    self._lookahead_frames,
                    req_gain,
                )
                env = _update_limiter_envelope(
                    self._gain_envelopes, 0, target_gain, self._release_coeff
                )
                g_frame = env
                for ch in range(num_ch):
                    g_frame = min(
                        g_frame,
                        _closed_form_channel_gain(
                            out_samples[ch],
                            self._out_tp_hist[ch],
                            ceiling,
                            f,
                            g_frame,
                        ),
                    )
                g_frame = min(max(g_frame, 0.0), 1.0)
                if g_frame < min_gain_applied:
                    min_gain_applied = g_frame

                for ch in range(num_ch):
                    u = out_samples[ch]
                    if g_frame < 1.0 and abs(u) > 0.0:
                        limited_samples += 1
                    scaled = min(max(u * g_frame, -ceiling), ceiling)
                    clean = flush_denormal_unchecked(scaled)
                    channels[ch][f] = clean
                    _, h1, h2 = self._out_tp_hist[ch]
                    self._out_tp_hist[ch] = (h1, h2, clean)
                    a = abs(clean)
                    if a > output_peak:
                        output_peak = a
            else:
                for ch in range(num_ch):
                    u = out_samples[ch]
                    req_gain = (
                        min(max(ceiling / ch_tp[ch], 0.0), 1.0)
                        if ch_tp[ch] > ceiling
                        else 1.0
                    )
                    target_gain = _push_sliding_min(
                        self._gain_windows[ch],
                        self._sample_counter,
                        self._lookahead_frames,
                        req_gain,
                    )
                    env = _update_limiter_envelope(
                        self._gain_envelopes, ch, target_gain, self._release_coeff
                    )
                    g_ch = _closed_form_channel_gain(
                        u, self._out_tp_hist[ch], ceiling, f, env
                    )
                    g_ch = min(max(g_ch, 0.0), 1.0)
                    if g_ch < min_gain_applied:
                        min_gain_applied = g_ch
                    if g_ch < 1.0 and abs(u) > 0.0:
                        limited_samples += 1
                    scaled = min(max(u * g_ch, -ceiling), ceiling)
                    clean = flush_denormal_unchecked(scaled)
                    channels[ch][f] = clean
                    _, h1, h2 = self._out_tp_hist[ch]
                    self._out_tp_hist[ch] = (h1, h2, clean)
                    a = abs(clean)
                    if a > output_peak:
                        output_peak = a

            if self._lookahead_frames > 0:
                self._delay_pos = (self._delay_pos + 1) % self._lookahead_frames
            self._sample_counter += 1

        return LimiterTelemetry(
            input_true_peak=flush_denormal_unchecked(input_true_peak),
            output_peak=flush_denormal_unchecked(output_peak),
            min_gain_applied=flush_denormal_unchecked(min_gain_applied),
            limited_samples=limited_samples,
        )


def _validate_limiter_config(
    sample_rate_hz: float, config: LookaheadLimiterConfig
) -> _ValidatedLimiter:
    if not isinstance(config, LookaheadLimiterConfig):
        raise EqDynamicsError.out_of_range("config", "expected LookaheadLimiterConfig")
    if not isinstance(config.link_channels, bool):
        raise EqDynamicsError.out_of_range("link_channels", "must be a bool")

    ceiling_db = validate_range(
        "ceiling_db", config.ceiling_db, MIN_CEILING_DB, MAX_CEILING_DB
    )
    lookahead_ms = validate_range(
        "lookahead_ms", config.lookahead_ms, 0.0, MAX_LOOKAHEAD_MS
    )
    release_ms = validate_range(
        "release_ms", config.release_ms, 0.0, MAX_RELEASE_MS
    )

    ceiling_linear = db_to_linear(ceiling_db)
    if not (0.0 < ceiling_linear <= 1.0):
        raise EqDynamicsError.out_of_range(
            "ceiling_db", f"linear ceiling {ceiling_linear} out of (0.0, 1.0]"
        )
    lookahead_frames = ms_to_samples(
        "lookahead_ms", lookahead_ms, MAX_LOOKAHEAD_MS, sample_rate_hz
    )
    release_coeff = time_constant_coeff(release_ms, sample_rate_hz)

    clean = LookaheadLimiterConfig(
        ceiling_db=ceiling_db,
        lookahead_ms=lookahead_ms,
        release_ms=release_ms,
        link_channels=config.link_channels,
    )
    return _ValidatedLimiter(
        config=clean,
        ceiling_linear=ceiling_linear,
        lookahead_frames=lookahead_frames,
        release_coeff=release_coeff,
    )


def _push_sliding_min(
    window: deque[tuple[int, float]],
    sample_idx: int,
    lookahead_frames: int,
    req_gain: float,
) -> float:
    if lookahead_frames == 0:
        return req_gain
    while window and window[-1][1] >= req_gain:
        window.pop()
    window.append((sample_idx, req_gain))
    start = max(0, sample_idx - lookahead_frames)
    while window and window[0][0] < start:
        window.popleft()
    return window[0][1] if window else 1.0


def _update_limiter_envelope(
    envelopes: list[float], slot: int, target_gain: float, release_coeff: float
) -> float:
    env = envelopes[slot]
    if target_gain <= env:
        env = target_gain
    else:
        env = min(target_gain + release_coeff * (env - target_gain), 1.0)
    env = min(max(env, 0.0), 1.0)
    envelopes[slot] = env
    return env


def _closed_form_channel_gain(
    u: float,
    out_hist: tuple[float, float, float],
    ceiling: float,
    frame_idx: int,
    initial_gain: float,
) -> float:
    abs_u = abs(u)
    if abs_u == 0.0:
        return initial_gain
    g = min(initial_gain, min(max(ceiling / abs_u, 0.0), 1.0))
    h0, h1, h2 = out_hist
    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
        g = min(
            g,
            _constrain_true_peak_gain(
                c0 * h0 + c1 * h1 + c2 * h2, c3 * u, ceiling
            ),
        )
        g = min(
            g,
            _constrain_true_peak_gain(c0 * h1 + c1 * h2, c2 * u, ceiling),
        )
        g = min(g, _constrain_true_peak_gain(c0 * h2, c1 * u, ceiling))
        if frame_idx == 1:
            g = min(g, _constrain_true_peak_gain(c1 * h2, c2 * u, ceiling))
        elif frame_idx == 2:
            g = min(
                g,
                _constrain_true_peak_gain(c1 * h1 + c2 * h2, c3 * u, ceiling),
            )
    return min(max(g, 0.0), 1.0)


def _constrain_true_peak_gain(a: float, b: float, ceiling: float) -> float:
    if b == 0.0:
        return 1.0
    if abs(a) > ceiling:
        return 0.0
    raw = (ceiling - a) / b if b > 0.0 else (-ceiling - a) / b
    if math.isfinite(raw):
        return min(max(raw, 0.0), 1.0)
    return 1.0
