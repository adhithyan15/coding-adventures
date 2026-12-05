"""Metering (Sample Peak, RMS, 4x True-Peak) and ``SafetyLimiter`` (`DAW02`)."""

from __future__ import annotations

import math
from collections import deque
from dataclasses import dataclass

from daw_mixer.block import AudioBlock
from daw_mixer.error import (
    MAX_LOOKAHEAD_SECONDS,
    MAX_RELEASE_SECONDS,
    MIN_GAIN_DB,
    MIN_RELEASE_SECONDS,
    MixerError,
    _to_finite_float_or_raise,
    flush_denormal_unchecked,
    validate_channels,
    validate_finite,
    validate_sample_rate,
)

_F64_EPSILON: float = 2.220446049250313e-16

TRUE_PEAK_PHASES: tuple[tuple[float, float, float, float], ...] = (
    (-0.0703125, 0.8671875, 0.2265625, -0.0234375),
    (-0.0625, 0.5625, 0.5625, -0.0625),
    (-0.0234375, 0.2265625, 0.8671875, -0.0703125),
)


@dataclass(frozen=True, slots=True)
class MeterSnapshot:
    """Aggregate level measurements for an ``AudioBlock`` or channel slice."""

    sample_peak: float
    rms: float
    true_peak: float
    sample_peak_dbfs: float
    true_peak_dbfs: float


@dataclass(frozen=True, slots=True)
class LimiterTelemetry:
    """Telemetry returned by ``SafetyLimiter.process_block``."""

    input_true_peak: float
    output_peak: float
    min_gain_applied: float
    clamped_samples: int


class MeterDetector:
    """Stateless/per-block Peak, RMS, and 4x True-Peak meter (`DAW02`)."""

    @staticmethod
    def measure_block(block: AudioBlock) -> MeterSnapshot:
        """Measure sample peak, overflow-safe RMS, and 4x polyphase true-peak."""
        if not isinstance(block, AudioBlock):
            raise MixerError.out_of_range("block", "expected AudioBlock")
        samples = block._samples
        for s in samples:
            validate_finite("sample", s)

        sample_peak = 0.0
        for s in samples:
            a = abs(s)
            if a > sample_peak:
                sample_peak = a
        sample_peak = flush_denormal_unchecked(sample_peak)

        if sample_peak == 0.0:
            rms = 0.0
        else:
            sum_sq = 0.0
            for s in samples:
                norm = s / sample_peak
                sum_sq += norm * norm
            mean_sq = sum_sq / float(len(samples))
            val = sample_peak * math.sqrt(mean_sq)
            if not math.isfinite(val):
                raise MixerError.non_finite_output()
            rms = flush_denormal_unchecked(val)

        true_peak = sample_peak
        frames = block.frames()
        for ch in range(block.channels()):
            start = ch * frames
            ch_tp = _measure_channel_true_peak(
                samples[start : start + frames], sample_peak
            )
            if ch_tp > true_peak:
                true_peak = ch_tp
        true_peak = flush_denormal_unchecked(true_peak)

        return MeterSnapshot(
            sample_peak=sample_peak,
            rms=rms,
            true_peak=true_peak,
            sample_peak_dbfs=_amplitude_to_dbfs_floored(sample_peak),
            true_peak_dbfs=_amplitude_to_dbfs_floored(true_peak),
        )


def _amplitude_to_dbfs_floored(amp: float) -> float:
    if not math.isfinite(amp):
        raise MixerError.non_finite_output()
    if amp <= 0.0:
        return MIN_GAIN_DB
    db = 20.0 * math.log10(amp)
    if not math.isfinite(db):
        raise MixerError.non_finite_output()
    return flush_denormal_unchecked(max(db, MIN_GAIN_DB))


def _measure_channel_true_peak(ch_slice: list[float], scale_hint: float) -> float:
    peak = 0.0
    n = len(ch_slice)
    for s in ch_slice:
        a = abs(s)
        if a > peak:
            peak = a
    if n < 2 or peak == 0.0:
        return peak

    scale = scale_hint if scale_hint > 1.0e150 else 1.0
    for i in range(n):
        s0 = 0.0 if i == 0 else ch_slice[i - 1] / scale
        s1 = ch_slice[i] / scale
        s2 = ch_slice[i + 1] / scale if i + 1 < n else 0.0
        s3 = ch_slice[i + 2] / scale if i + 2 < n else 0.0
        for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
            interp = (c0 * s0 + c1 * s1 + c2 * s2 + c3 * s3) * scale
            if not math.isfinite(interp):
                raise MixerError.non_finite_output()
            a = abs(interp)
            if a > peak:
                peak = a
    return peak


@dataclass(frozen=True, slots=True)
class SafetyLimiterConfig:
    """Configuration for ``SafetyLimiter``."""

    ceiling_linear: float = 1.0
    lookahead_seconds: float = 0.002
    release_seconds: float = 0.05


class SafetyLimiter:
    """Brickwall True-Peak safety limiter with optional lookahead and FTZ hygiene."""

    __slots__ = (
        "_channels",
        "_sample_rate_hz",
        "_ceiling_linear",
        "_lookahead_frames",
        "_release_coeff",
        "_attack_coeff",
        "_delay_lines",
        "_delay_pos",
        "_tp_hist",
        "_out_tp_hist",
        "_gain_window",
        "_sample_counter",
        "_gain_envelope",
    )

    def __init__(
        self,
        channels: int,
        sample_rate_hz: float,
        config: SafetyLimiterConfig | None = None,
    ) -> None:
        """Construct a validated ``SafetyLimiter``."""
        cfg = SafetyLimiterConfig() if config is None else config
        if not isinstance(cfg, SafetyLimiterConfig):
            raise MixerError.out_of_range("config", "expected SafetyLimiterConfig")

        ch = validate_channels(channels)
        sr = validate_sample_rate(sample_rate_hz)

        ceiling = _to_finite_float_or_raise(
            cfg.ceiling_linear, as_output=False, field="ceiling_linear"
        )
        if not (0.0 < ceiling <= 1.0):
            raise MixerError.out_of_range(
                "ceiling_linear", f"{ceiling} not in (0.0, 1.0]"
            )
        ceiling = flush_denormal_unchecked(ceiling)

        lookahead = _to_finite_float_or_raise(
            cfg.lookahead_seconds, as_output=False, field="lookahead_seconds"
        )
        if not (0.0 <= lookahead <= MAX_LOOKAHEAD_SECONDS):
            raise MixerError.out_of_range(
                "lookahead_seconds",
                f"{lookahead} not in [0.0, {MAX_LOOKAHEAD_SECONDS}]",
            )
        lookahead = flush_denormal_unchecked(lookahead)

        release = _to_finite_float_or_raise(
            cfg.release_seconds, as_output=False, field="release_seconds"
        )
        if not (MIN_RELEASE_SECONDS <= release <= MAX_RELEASE_SECONDS):
            raise MixerError.out_of_range(
                "release_seconds",
                f"{release} not in [{MIN_RELEASE_SECONDS}, {MAX_RELEASE_SECONDS}]",
            )
        release = flush_denormal_unchecked(release)

        lookahead_frames = int(math.floor(lookahead * sr + 0.5))
        delay_lines = (
            [[0.0] * lookahead_frames for _ in range(ch)]
            if lookahead_frames > 0
            else []
        )
        release_coeff = math.exp(-1.0 / (release * sr))
        attack_coeff = (
            math.exp(-3.0 / float(lookahead_frames)) if lookahead_frames > 0 else 0.0
        )

        self._channels: int = ch
        self._sample_rate_hz: float = sr
        self._ceiling_linear: float = ceiling
        self._lookahead_frames: int = lookahead_frames
        self._release_coeff: float = release_coeff
        self._attack_coeff: float = attack_coeff
        self._delay_lines: list[list[float]] = delay_lines
        self._delay_pos: int = 0
        self._tp_hist: list[list[float]] = [[0.0, 0.0, 0.0] for _ in range(ch)]
        self._out_tp_hist: list[list[float]] = [[0.0, 0.0, 0.0] for _ in range(ch)]
        self._gain_window: deque[tuple[int, float]] = deque()
        self._sample_counter: int = 0
        self._gain_envelope: float = 1.0

    @classmethod
    def new(
        cls,
        channels: int,
        sample_rate_hz: float,
        config: SafetyLimiterConfig | None = None,
    ) -> SafetyLimiter:
        """Construct a validated ``SafetyLimiter``."""
        return cls(channels, sample_rate_hz, config)

    def clone(self) -> SafetyLimiter:
        """Return a deep copy of this ``SafetyLimiter`` and its internal state."""
        dup = SafetyLimiter.__new__(SafetyLimiter)
        dup._channels = self._channels
        dup._sample_rate_hz = self._sample_rate_hz
        dup._ceiling_linear = self._ceiling_linear
        dup._lookahead_frames = self._lookahead_frames
        dup._release_coeff = self._release_coeff
        dup._attack_coeff = self._attack_coeff
        dup._delay_lines = [list(line) for line in self._delay_lines]
        dup._delay_pos = self._delay_pos
        dup._tp_hist = [list(h) for h in self._tp_hist]
        dup._out_tp_hist = [list(h) for h in self._out_tp_hist]
        dup._gain_window = deque(self._gain_window)
        dup._sample_counter = self._sample_counter
        dup._gain_envelope = self._gain_envelope
        return dup

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def ceiling_linear(self) -> float:
        """Linear brickwall ceiling in ``(0.0, 1.0]``."""
        return self._ceiling_linear

    def lookahead_frames(self) -> int:
        """Lookahead delay in frames (``0`` for instantaneous limiting)."""
        return self._lookahead_frames

    def reset(self) -> None:
        """Reset lookahead delay lines and gain envelope without reallocating."""
        for line in self._delay_lines:
            for i in range(len(line)):
                line[i] = 0.0
        self._delay_pos = 0
        for h in self._tp_hist:
            h[0] = 0.0
            h[1] = 0.0
            h[2] = 0.0
        for h in self._out_tp_hist:
            h[0] = 0.0
            h[1] = 0.0
            h[2] = 0.0
        self._gain_window.clear()
        self._sample_counter = 0
        self._gain_envelope = 1.0

    def process_block(self, block: AudioBlock) -> LimiterTelemetry:
        """Process ``block`` in-place through the brickwall limiter atomically."""
        if not isinstance(block, AudioBlock):
            raise MixerError.out_of_range("block", "expected AudioBlock")
        if block.channels() != self._channels:
            raise MixerError.dimension_mismatch(
                f"{self._channels} channels", f"{block.channels()} channels"
            )
        if abs(block.sample_rate_hz() - self._sample_rate_hz) > _F64_EPSILON:
            raise MixerError.dimension_mismatch(
                f"{self._sample_rate_hz} Hz", f"{block.sample_rate_hz()} Hz"
            )
        for s in block._samples:
            validate_finite("sample", s)

        frames = block.frames()
        channels = self._channels
        samples = block._samples
        ceiling = self._ceiling_linear

        input_true_peak = 0.0
        output_peak = 0.0
        min_gain_applied = 1.0
        clamped_samples = 0

        for f in range(frames):
            frame_tp = 0.0
            for ch in range(channels):
                hist = self._tp_hist[ch]
                s = flush_denormal_unchecked(samples[ch * frames + f])
                abs_s = abs(s)
                if abs_s > frame_tp:
                    frame_tp = abs_s
                h0, h1, h2 = hist[0], hist[1], hist[2]
                frame_tp = max(frame_tp, _eval_polyphase_window(h0, h1, h2, s))
                frame_tp = max(frame_tp, _eval_polyphase_window(h1, h2, s, 0.0))
                if f == 1:
                    frame_tp = max(frame_tp, _eval_polyphase_window(0.0, h2, s, 0.0))
                elif f == 2:
                    frame_tp = max(frame_tp, _eval_polyphase_window(0.0, h1, h2, s))
                hist[0], hist[1], hist[2] = h1, h2, s

            if frame_tp > input_true_peak:
                input_true_peak = frame_tp

            req_gain = (
                min(max(ceiling / frame_tp, 0.0), 1.0)
                if frame_tp > ceiling
                else 1.0
            )

            if self._lookahead_frames > 0:
                idx = self._sample_counter
                while self._gain_window and self._gain_window[-1][1] >= req_gain:
                    self._gain_window.pop()
                self._gain_window.append((idx, req_gain))
                window_start = max(0, idx - self._lookahead_frames)
                while self._gain_window and self._gain_window[0][0] < window_start:
                    self._gain_window.popleft()
                target_gain = self._gain_window[0][1] if self._gain_window else 1.0
            else:
                target_gain = req_gain

            if target_gain < self._gain_envelope:
                if self._lookahead_frames == 0:
                    self._gain_envelope = target_gain
                else:
                    self._gain_envelope = target_gain + self._attack_coeff * (
                        self._gain_envelope - target_gain
                    )
            else:
                self._gain_envelope = 1.0 - self._release_coeff * (
                    1.0 - self._gain_envelope
                )
            self._gain_envelope = min(max(self._gain_envelope, 0.0), 1.0)

            out_samples = [0.0] * channels
            for ch in range(channels):
                in_s = flush_denormal_unchecked(samples[ch * frames + f])
                if self._lookahead_frames > 0:
                    line = self._delay_lines[ch]
                    delayed = line[self._delay_pos]
                    line[self._delay_pos] = in_s
                    out_samples[ch] = delayed
                else:
                    out_samples[ch] = in_s

            g_frame = self._gain_envelope
            for ch in range(channels):
                u = out_samples[ch]
                abs_u = abs(u)
                if abs_u > 0.0:
                    g_frame = min(g_frame, min(max(ceiling / abs_u, 0.0), 1.0))
                    h0, h1, h2 = self._out_tp_hist[ch]
                    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
                        g_frame = min(
                            g_frame,
                            _constrain_true_peak_gain(
                                c0 * h0 + c1 * h1 + c2 * h2, c3 * u, ceiling
                            ),
                        )
                        g_frame = min(
                            g_frame,
                            _constrain_true_peak_gain(
                                c0 * h1 + c1 * h2, c2 * u, ceiling
                            ),
                        )
                        g_frame = min(
                            g_frame,
                            _constrain_true_peak_gain(c0 * h2, c1 * u, ceiling),
                        )
                        if f == 1:
                            g_frame = min(
                                g_frame,
                                _constrain_true_peak_gain(c1 * h2, c2 * u, ceiling),
                            )
                        elif f == 2:
                            g_frame = min(
                                g_frame,
                                _constrain_true_peak_gain(
                                    c1 * h1 + c2 * h2, c3 * u, ceiling
                                ),
                            )

            g_frame = min(max(g_frame, 0.0), 1.0)
            if g_frame < min_gain_applied:
                min_gain_applied = g_frame
            was_clamped = g_frame < self._gain_envelope

            for ch in range(channels):
                if was_clamped:
                    clamped_samples += 1
                scaled = min(max(out_samples[ch] * g_frame, -ceiling), ceiling)
                clean = flush_denormal_unchecked(scaled)
                samples[ch * frames + f] = clean
                ohist = self._out_tp_hist[ch]
                ohist[0], ohist[1], ohist[2] = ohist[1], ohist[2], clean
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
            clamped_samples=clamped_samples,
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, SafetyLimiter):
            return NotImplemented
        return (
            self._channels == other._channels
            and self._sample_rate_hz == other._sample_rate_hz
            and self._ceiling_linear == other._ceiling_linear
            and self._lookahead_frames == other._lookahead_frames
            and self._release_coeff == other._release_coeff
            and self._attack_coeff == other._attack_coeff
            and self._delay_lines == other._delay_lines
            and self._delay_pos == other._delay_pos
            and self._tp_hist == other._tp_hist
            and self._out_tp_hist == other._out_tp_hist
            and self._gain_window == other._gain_window
            and self._sample_counter == other._sample_counter
            and self._gain_envelope == other._gain_envelope
        )


def _eval_polyphase_window(w0: float, w1: float, w2: float, w3: float) -> float:
    scale = max(abs(w0), abs(w1), abs(w2), abs(w3))
    if scale == 0.0:
        return 0.0
    denom = scale if scale > 1.0e150 else 1.0
    x0 = w0 / denom
    x1 = w1 / denom
    x2 = w2 / denom
    x3 = w3 / denom
    peak = 0.0
    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
        interp = (c0 * x0 + c1 * x1 + c2 * x2 + c3 * x3) * denom
        if math.isfinite(interp):
            ia = abs(interp)
            if ia > peak:
                peak = ia
    return peak


def _constrain_true_peak_gain(a: float, b: float, ceiling: float) -> float:
    """Return max gain ``g`` in ``[0.0, 1.0]`` with ``|a + b * g| <= ceiling``."""
    if b == 0.0:
        return 1.0
    if abs(a) > ceiling:
        return 0.0
    raw = (ceiling - a) / b if b > 0.0 else (-ceiling - a) / b
    if math.isfinite(raw):
        return min(max(raw, 0.0), 1.0)
    return 1.0
