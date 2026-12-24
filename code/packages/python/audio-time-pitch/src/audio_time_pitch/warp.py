"""Varispeed resampling, tempo-ramp warping, and beat-sync anchor warping (``AUD02``).

Provides:
- ``VarispeedResampler`` / ``varispeed_resample`` / ``varispeed_ramp``: linked
  time-and-pitch resampling via 16-tap Hann-windowed anti-aliased sinc
  interpolation.
- ``tempo_ramp_warp``: smooth frame-progressive time-stretching from
  ``start_ratio`` to ``end_ratio`` without changing pitch.
- ``BeatAnchor`` / ``beat_sync_warp``: piecewise-warped timeline alignment to
  strictly monotonic beat/frame anchors without changing pitch.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from audio_time_pitch.error import (
    MAX_BEAT_ANCHORS,
    MAX_OUTPUT_FRAMES,
    MAX_TIME_RATIO,
    MIN_TIME_RATIO,
    TimePitchError,
    WorkBudget,
    canonicalize_output_sample,
    checked_output_frames,
    deinterleave_and_validate,
    interleave_canonical_output,
    validate_channels,
    validate_frame_size,
    validate_int_no_bool,
    validate_sample_rate,
    validate_search_window,
    validate_time_ratio,
)
from audio_time_pitch.vocoder import SINC_HALF_TAPS
from audio_time_pitch.wsola import WsolaConfig, WsolaTimeStretcher


@dataclass(frozen=True, slots=True)
class BeatAnchor:
    """Beat-sync warp anchor mapping ``input_frame`` to ``target_frame``."""

    input_frame: int
    target_frame: int

    def __post_init__(self) -> None:
        inf = validate_int_no_bool("input_frame", self.input_frame)
        tgf = validate_int_no_bool("target_frame", self.target_frame)
        if inf < 0:
            raise TimePitchError.out_of_range(
                "anchors", f"input_frame ({inf}) must be >= 0"
            )
        if tgf < 0 or tgf > MAX_OUTPUT_FRAMES:
            raise TimePitchError.out_of_range(
                "anchors", f"target_frame ({tgf}) out of [0, {MAX_OUTPUT_FRAMES}]"
            )


def _sinc_sample_at(
    channel: Sequence[float],
    pos: float,
    speed: float,
    budget: WorkBudget,
) -> float:
    """Evaluate 16-tap Hann-windowed anti-aliased sinc sample at fractional ``pos``."""
    n = len(channel)
    center = math.floor(pos)
    frac = pos - float(center)
    fc = min(1.0, 1.0 / speed) if speed > 1.0 else 1.0

    acc = 0.0
    w_sum = 0.0
    budget.charge(SINC_HALF_TAPS * 2)
    for k in range(-SINC_HALF_TAPS + 1, SINC_HALF_TAPS + 1):
        idx = center + k
        s = channel[idx] if 0 <= idx < n else 0.0
        x = float(k) - frac
        if abs(x) >= float(SINC_HALF_TAPS):
            win = 0.0
        else:
            win = 0.5 * (1.0 + math.cos(math.pi * x / float(SINC_HALF_TAPS)))
        sinc = fc if abs(x) < 1.0e-12 else math.sin(math.pi * fc * x) / (math.pi * x)
        w = sinc * win
        acc += s * w
        w_sum += w

    val = acc / w_sum if abs(w_sum) > 1.0e-12 else 0.0
    return canonicalize_output_sample(val)


def varispeed_resample(
    input_samples: Sequence[float],
    channels: int,
    speed_ratio: float,
    *,
    sample_rate_hz: float = 48_000.0,
) -> list[float]:
    """Resample audio at ``speed_ratio`` (``> 1.0`` plays faster & higher pitch).

    ``speed_ratio`` in ``[0.25, 4.0]`` maps ``N`` input frames to
    ``round(N / speed_ratio)`` output frames.
    """
    validate_sample_rate(sample_rate_hz)
    ch_count = validate_channels(channels)
    speed = validate_time_ratio(speed_ratio)
    budget = WorkBudget()
    planar = deinterleave_and_validate(input_samples, ch_count, budget)
    in_frames = len(planar[0]) if planar else 0
    if in_frames == 0:
        return []
    out_ratio = 1.0 / speed
    checked_output_frames(in_frames, out_ratio)
    out_frames = max(1, round(float(in_frames) * out_ratio))
    if out_frames > MAX_OUTPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", out_frames, MAX_OUTPUT_FRAMES
        )

    ch_out: list[list[float]] = []
    for c in range(ch_count):
        src = planar[c]
        dst = [0.0] * out_frames
        for i in range(out_frames):
            budget.charge(1)
            pos = float(i) * speed
            dst[i] = _sinc_sample_at(src, pos, speed, budget)
        ch_out.append(dst)
    return interleave_canonical_output(ch_out, out_frames, ch_count, budget)


def varispeed_ramp(
    input_samples: Sequence[float],
    channels: int,
    start_speed: float,
    end_speed: float,
    *,
    sample_rate_hz: float = 48_000.0,
) -> list[float]:
    """Resample with a linear varispeed ramp from ``start_speed`` to ``end_speed``."""
    validate_sample_rate(sample_rate_hz)
    ch_count = validate_channels(channels)
    s0 = validate_time_ratio(start_speed)
    s1 = validate_time_ratio(end_speed)
    budget = WorkBudget()
    planar = deinterleave_and_validate(input_samples, ch_count, budget)
    in_frames = len(planar[0]) if planar else 0
    if in_frames == 0:
        return []
    avg_speed = 0.5 * (s0 + s1)
    est_frames = max(1, round(float(in_frames) / avg_speed))
    if est_frames > MAX_OUTPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", est_frames, MAX_OUTPUT_FRAMES
        )

    positions: list[float] = []
    speeds: list[float] = []
    pos = 0.0
    in_f = float(in_frames)
    while pos < in_f and len(positions) < MAX_OUTPUT_FRAMES:
        budget.charge(1)
        u = min(1.0, pos / in_f)
        spd = s0 + (s1 - s0) * u
        positions.append(pos)
        speeds.append(spd)
        pos += spd
    if pos < in_f:
        raise TimePitchError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", MAX_OUTPUT_FRAMES + 1, MAX_OUTPUT_FRAMES
        )

    out_frames = len(positions)
    ch_out: list[list[float]] = []
    for c in range(ch_count):
        src = planar[c]
        dst = [0.0] * out_frames
        for i in range(out_frames):
            budget.charge(1)
            dst[i] = _sinc_sample_at(src, positions[i], speeds[i], budget)
        ch_out.append(dst)
    return interleave_canonical_output(ch_out, out_frames, ch_count, budget)


class VarispeedResampler:
    """Configurable varispeed resampler helper."""

    __slots__ = ("_sample_rate_hz", "_channels", "_speed_ratio")

    def __init__(
        self,
        sample_rate_hz: float = 48_000.0,
        channels: int = 1,
        speed_ratio: float = 1.0,
    ) -> None:
        self._sample_rate_hz = validate_sample_rate(sample_rate_hz)
        self._channels = validate_channels(channels)
        self._speed_ratio = validate_time_ratio(speed_ratio)

    def speed_ratio(self) -> float:
        """Configured speed multiplier."""
        return self._speed_ratio

    def set_speed_ratio(self, speed_ratio: float) -> None:
        """Atomically update speed ratio."""
        self._speed_ratio = validate_time_ratio(speed_ratio)

    def process(self, input_samples: Sequence[float]) -> list[float]:
        """Resample ``input_samples`` at ``self._speed_ratio``."""
        return varispeed_resample(
            input_samples,
            self._channels,
            self._speed_ratio,
            sample_rate_hz=self._sample_rate_hz,
        )


def tempo_ramp_warp(
    input_samples: Sequence[float],
    channels: int,
    start_ratio: float,
    end_ratio: float,
    *,
    sample_rate_hz: float = 48_000.0,
    frame_size: int = 512,
    search_window: int = 128,
) -> list[float]:
    """Pitch-preserving time-stretch ramp from ``start_ratio`` to ``end_ratio``."""
    sr = validate_sample_rate(sample_rate_hz)
    ch_count = validate_channels(channels)
    r0 = validate_time_ratio(start_ratio)
    r1 = validate_time_ratio(end_ratio)
    fs = validate_frame_size(frame_size)
    sw = validate_search_window(search_window)

    budget = WorkBudget()
    planar = deinterleave_and_validate(input_samples, ch_count, budget)
    in_frames = len(planar[0]) if planar else 0
    if in_frames == 0:
        return []
    checked_output_frames(in_frames, max(r0, r1))

    proc = WsolaTimeStretcher(
        WsolaConfig(
            sample_rate_hz=sr,
            channels=ch_count,
            time_ratio=r0,
            frame_size=fs,
            search_window=sw,
        )
    )
    block_frames = max(fs // 2, 128)
    num_blocks = (in_frames + block_frames - 1) // block_frames
    out: list[float] = []
    for b in range(num_blocks):
        budget.charge(1)
        u = float(b) / float(max(1, num_blocks - 1)) if num_blocks > 1 else 0.0
        proc.set_time_ratio(r0 + (r1 - r0) * u)
        start_idx = b * block_frames * ch_count
        end_idx = min(len(input_samples), (b + 1) * block_frames * ch_count)
        out.extend(proc._process_with_budget(input_samples[start_idx:end_idx], budget))
    out.extend(proc._flush_with_budget(budget))
    return out


def beat_sync_warp(
    input_samples: Sequence[float],
    channels: int,
    anchors: Sequence[BeatAnchor],
    *,
    sample_rate_hz: float = 48_000.0,
    frame_size: int = 512,
    search_window: int = 128,
) -> list[float]:
    """Warp segments between monotonic ``BeatAnchor`` markers without altering pitch."""
    sr = validate_sample_rate(sample_rate_hz)
    ch_count = validate_channels(channels)
    fs = validate_frame_size(frame_size)
    sw = validate_search_window(search_window)

    if isinstance(anchors, (str, bytes, bytearray)) or not isinstance(
        anchors, Sequence
    ):
        raise TimePitchError.invalid_parameter(
            "anchors", "anchors must be a sequence of BeatAnchor"
        )
    if len(anchors) < 2:
        raise TimePitchError.invalid_parameter(
            "anchors", "beat_sync_warp requires at least 2 BeatAnchor points"
        )
    if len(anchors) > MAX_BEAT_ANCHORS:
        raise TimePitchError.limit_exceeded(
            "MAX_BEAT_ANCHORS", len(anchors), MAX_BEAT_ANCHORS
        )

    budget = WorkBudget()
    planar = deinterleave_and_validate(input_samples, ch_count, budget)
    in_frames = len(planar[0]) if planar else 0
    if in_frames == 0:
        return []

    budget.charge(len(anchors))
    validated: list[BeatAnchor] = []
    for idx, a in enumerate(anchors):
        if not isinstance(a, BeatAnchor):
            raise TimePitchError.invalid_parameter("anchors", "must be BeatAnchor")
        inf = validate_int_no_bool(f"anchors[{idx}].input_frame", a.input_frame)
        tgf = validate_int_no_bool(f"anchors[{idx}].target_frame", a.target_frame)
        if inf < 0 or inf > in_frames:
            raise TimePitchError.out_of_range(
                "anchors",
                f"anchors[{idx}].input_frame ({inf}) out of [0, {in_frames}]",
            )
        if tgf < 0 or tgf > MAX_OUTPUT_FRAMES:
            raise TimePitchError.out_of_range(
                "anchors",
                f"anchors[{idx}].target_frame ({tgf}) out of [0, {MAX_OUTPUT_FRAMES}]",
            )
        if idx > 0:
            prev = validated[-1]
            if inf <= prev.input_frame or tgf <= prev.target_frame:
                raise TimePitchError.invalid_parameter(
                    "anchors", "anchors must be strictly monotonic"
                )
            seg_in = inf - prev.input_frame
            seg_out = tgf - prev.target_frame
            seg_ratio = float(seg_out) / float(seg_in)
            if seg_ratio < MIN_TIME_RATIO or seg_ratio > MAX_TIME_RATIO:
                raise TimePitchError.out_of_range(
                    "time_ratio",
                    f"segment ratio {seg_ratio} out of "
                    f"[{MIN_TIME_RATIO}, {MAX_TIME_RATIO}]",
                )
        validated.append(BeatAnchor(inf, tgf))

    if validated[0].input_frame != 0 or validated[0].target_frame != 0:
        raise TimePitchError.invalid_parameter(
            "anchors", "first anchor must start at BeatAnchor(0, 0)"
        )
    if validated[-1].input_frame != in_frames:
        raise TimePitchError.invalid_parameter(
            "anchors", f"last anchor input_frame must equal {in_frames}"
        )

    proc = WsolaTimeStretcher(
        WsolaConfig(
            sample_rate_hz=sr,
            channels=ch_count,
            time_ratio=1.0,
            frame_size=fs,
            search_window=sw,
        )
    )
    out: list[float] = []
    for idx in range(len(validated) - 1):
        budget.charge(1)
        a0 = validated[idx]
        a1 = validated[idx + 1]
        ratio = float(a1.target_frame - a0.target_frame) / float(
            a1.input_frame - a0.input_frame
        )
        proc.set_time_ratio(ratio)
        chunk = input_samples[a0.input_frame * ch_count : a1.input_frame * ch_count]
        out.extend(proc._process_with_budget(chunk, budget))
    out.extend(proc._flush_with_budget(budget))

    expected_len = validated[-1].target_frame * ch_count
    if len(out) > expected_len:
        del out[expected_len:]
    elif len(out) < expected_len:
        out.extend([0.0] * (expected_len - len(out)))
    return out
