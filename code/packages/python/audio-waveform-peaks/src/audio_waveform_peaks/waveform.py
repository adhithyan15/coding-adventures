"""Multi-resolution waveform mipmap peak pyramid (``AUD07``).

``WaveformPyramid`` maintains up to ``MAX_LEVELS`` (``20``) mipmap levels with
strides ``2^k`` (``k in 0..20``) for up to ``MAX_CHANNELS`` (``16``) audio
channels and ``MAX_SOURCE_FRAMES`` (``2^28``) frames per channel:

- **Incremental construction (``push_chunk``)**: appends new chunks and stages
  only the newly appended slices plus at most one overwritten tail block per
  level across ``1..MAX_LEVELS`` (``O(chunk_frames)``, zero full-pyramid clone).
- **Incremental dirty-range recompute (``update_dirty_range``)**: overwrites
  ``[start_frame, end_frame)`` and propagates only the dirty ancestor blocks
  upward (``O(dirty_len + MAX_LEVELS)``).
- **``O(log N)`` zoom/pan queries (``query_peaks``)**: picks the coarsest mip
  level whose ``stride <= max(1, bucket_frames)`` and performs a bounded
  iterative segment-tree walk over ``[b_start, b_end)``, guaranteeing exact
  sample ``min``/``max`` extrema and non-negative FTZ-canonicalized ``rms``.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from audio_waveform_peaks.budget import WorkBudget, resolve_work_budget
from audio_waveform_peaks.error import (
    MAX_CHANNELS,
    MAX_CHUNK_FRAMES,
    MAX_LEVELS,
    MAX_QUERY_BINS,
    MAX_SOURCE_FRAMES,
    WAVEFORM_PEAK_BYTES,
    PeaksError,
    canonicalize_sample_f32,
    canonicalize_sample_f64_to_f32,
    checked_alloc_count,
    flush_ftz_f32,
    validate_channel_count,
    validate_int_no_bool,
    validate_sample_rate,
    validate_sequence_bounds,
    validate_u64,
)
from audio_waveform_peaks.warrant_ops import (
    compute_bucket_span_u64,
    select_mip_level_u64,
    validate_chunk_bounds_u64,
    validate_frame_range_u64,
)


@dataclass(frozen=True, slots=True)
class WaveformPeak:
    """Summary statistics for a contiguous span of audio samples."""

    min: float
    max: float
    rms: float

    def __post_init__(self) -> None:
        cmin = canonicalize_sample_f32("min", self.min)
        cmax = canonicalize_sample_f32("max", self.max)
        crms = canonicalize_sample_f32("rms", self.rms)
        if cmin > cmax:
            raise PeaksError.invalid_parameter(
                "min", f"min ({cmin}) must be <= max ({cmax})"
            )
        if crms < 0.0:
            raise PeaksError.invalid_parameter(
                "rms", f"rms ({crms}) must be >= 0.0"
            )
        object.__setattr__(self, "min", cmin)
        object.__setattr__(self, "max", cmax)
        object.__setattr__(self, "rms", crms)


@dataclass(frozen=True, slots=True)
class PeakQueryResult:
    """Output of ``WaveformPyramid.query_peaks``."""

    channel: int
    start_frame: int
    end_frame: int
    mip_level: int
    stride: int
    peaks: tuple[WaveformPeak, ...]

    def __post_init__(self) -> None:
        ch = validate_int_no_bool("channel", self.channel)
        if ch < 0 or ch >= MAX_CHANNELS:
            raise PeaksError.out_of_bounds("channel out of bounds")
        s, e = validate_frame_range_u64(
            self.start_frame, self.end_frame, MAX_SOURCE_FRAMES
        )
        lvl = validate_u64("mip_level", self.mip_level)
        if lvl >= MAX_LEVELS:
            raise PeaksError.limit_exceeded(
                "MAX_LEVELS", lvl + 1, MAX_LEVELS
            )
        st = validate_u64("stride", self.stride)
        if st != (1 << lvl):
            raise PeaksError.invalid_parameter(
                "stride", f"stride {st} must equal 2^{lvl}"
            )
        peaks_seq = validate_sequence_bounds(
            self.peaks, "MAX_QUERY_BINS", MAX_QUERY_BINS
        )
        for p in peaks_seq:
            if not isinstance(p, WaveformPeak):
                raise PeaksError.invalid_parameter(
                    "peaks",
                    f"expected WaveformPeak, got {type(p).__name__}",
                )
        object.__setattr__(self, "start_frame", s)
        object.__setattr__(self, "end_frame", e)
        object.__setattr__(self, "peaks", tuple(peaks_seq))


def _ceil_div(num: int, den: int) -> int:
    return (num + den - 1) // den


def _check_cumulative_pyramid_alloc(channels: int, total_frames: int) -> None:
    sum_blocks = 0
    for lvl in range(MAX_LEVELS):
        stride = 1 << lvl
        sum_blocks += _ceil_div(total_frames, stride)
    total_peaks = sum_blocks * channels
    checked_alloc_count(
        total_peaks,
        WAVEFORM_PEAK_BYTES,
        "WaveformPyramid cumulative levels",
    )


def _compute_dirty_work(
    channels: int, dirty_start: int, dirty_end: int
) -> int:
    per_ch = max(0, dirty_end - dirty_start)
    lo = dirty_start
    hi = dirty_end
    for _ in range(1, MAX_LEVELS):
        lo_k = lo >> 1
        hi_k = (hi + 1) >> 1
        per_ch += max(0, hi_k - lo_k)
        lo = lo_k
        hi = hi_k
    return per_ch * channels


def _block_frame_count(
    block_idx: int, level: int, total_frames: int
) -> int:
    stride = 1 << level
    start = block_idx << level
    if start >= total_frames:
        return 0
    return min(total_frames - start, stride)


def _combine_pair(
    left: WaveformPeak,
    left_count: int,
    right: tuple[WaveformPeak, int] | None,
) -> WaveformPeak:
    if right is None:
        return left
    r_peak, right_count = right
    lo = min(left.min, r_peak.min)
    hi = max(left.max, r_peak.max)
    total = left_count + right_count
    sum_sq = (
        left.rms * left.rms * float(left_count)
        + r_peak.rms * r_peak.rms * float(right_count)
    )
    rms = flush_ftz_f32(math.sqrt(sum_sq / float(total)))
    return WaveformPeak(min=lo, max=hi, rms=rms)


def _compute_dirty_patches(
    ch_levels: list[list[WaveformPeak]],
    dirty_start: int,
    dirty_end: int,
    total_frames: int,
    l0_base: int,
    l0_slice: list[WaveformPeak],
    budget: WorkBudget,
) -> list[tuple[int, int, list[WaveformPeak]]]:
    patches: list[tuple[int, int, list[WaveformPeak]]] = []
    lo = dirty_start
    hi = dirty_end

    for lvl in range(1, MAX_LEVELS):
        lo_k = lo >> 1
        hi_k = (hi + 1) >> 1
        prev_total_blocks = _ceil_div(total_frames, 1 << (lvl - 1))

        if lvl == 1:
            prev_base = l0_base
            prev_slice = l0_slice
        else:
            _, prev_base, prev_slice = patches[lvl - 2]

        prev_len = len(prev_slice)
        prev_end = prev_base + prev_len
        prev_level = ch_levels[lvl - 1]

        updated: list[WaveformPeak] = []
        for b in range(lo_k, hi_k):
            budget.charge(1)
            c0_idx = b * 2
            if prev_base <= c0_idx < prev_end:
                c0 = prev_slice[c0_idx - prev_base]
            else:
                c0 = prev_level[c0_idx]
            cnt0 = _block_frame_count(c0_idx, lvl - 1, total_frames)

            c1_idx = c0_idx + 1
            if c1_idx < prev_total_blocks:
                if prev_base <= c1_idx < prev_end:
                    c1_peak = prev_slice[c1_idx - prev_base]
                else:
                    c1_peak = prev_level[c1_idx]
                cnt1 = _block_frame_count(c1_idx, lvl - 1, total_frames)
                c1: tuple[WaveformPeak, int] | None = (c1_peak, cnt1)
            else:
                c1 = None

            updated.append(_combine_pair(c0, cnt0, c1))

        patches.append((lvl, lo_k, updated))
        lo = lo_k
        hi = hi_k

    return patches


def _reduce_range_iterative(
    ch_levels: list[list[WaveformPeak]],
    total_frames: int,
    b_start: int,
    b_end: int,
    budget: WorkBudget,
) -> WaveformPeak:
    left = b_start
    right = b_end
    lvl = 0
    acc_min = math.inf
    acc_max = -math.inf
    acc_sum_sq = 0.0
    acc_count = 0

    while left < right:
        budget.charge(1)
        level_blocks = ch_levels[lvl]
        if lvl + 1 == MAX_LEVELS:
            for idx in range(left, right):
                budget.charge(1)
                p = level_blocks[idx]
                cnt = _block_frame_count(idx, lvl, total_frames)
                if p.min < acc_min:
                    acc_min = p.min
                if p.max > acc_max:
                    acc_max = p.max
                acc_sum_sq += p.rms * p.rms * float(cnt)
                acc_count += cnt
            break
        if (left & 1) == 1:
            p = level_blocks[left]
            cnt = _block_frame_count(left, lvl, total_frames)
            if p.min < acc_min:
                acc_min = p.min
            if p.max > acc_max:
                acc_max = p.max
            acc_sum_sq += p.rms * p.rms * float(cnt)
            acc_count += cnt
            left += 1
        if (right & 1) == 1 and left < right:
            right -= 1
            p = level_blocks[right]
            cnt = _block_frame_count(right, lvl, total_frames)
            if p.min < acc_min:
                acc_min = p.min
            if p.max > acc_max:
                acc_max = p.max
            acc_sum_sq += p.rms * p.rms * float(cnt)
            acc_count += cnt
        left >>= 1
        right >>= 1
        lvl += 1

    if acc_count == 0:
        raise PeaksError.zero_division(
            "reduce_range_iterative (empty bucket)"
        )
    rms = flush_ftz_f32(math.sqrt(acc_sum_sq / float(acc_count)))
    return WaveformPeak(min=acc_min, max=acc_max, rms=rms)


def _extract_pcm_fields(
    pcm: object,
) -> tuple[int, float, Sequence[object]]:
    """Extract ``(channel_count, sample_rate_hz, samples)`` from PCM buffer."""
    fmt = getattr(pcm, "pcm_format", None)
    if fmt is None:
        fmt_fn = getattr(pcm, "format", None)
        if callable(fmt_fn):
            fmt = fmt_fn()
    if fmt is None:
        raise PeaksError.pcm_failure(
            "expected PCM object with pcm_format or format()"
        )

    ch_raw = getattr(fmt, "channel_count", None)
    if callable(ch_raw):
        ch_raw = ch_raw()
    sr_raw = getattr(fmt, "sample_rate_hz", None)
    if callable(sr_raw):
        sr_raw = sr_raw()
    samples_raw = getattr(pcm, "samples", None)
    if callable(samples_raw):
        samples_raw = samples_raw()

    ch_count = validate_int_no_bool("channel_count", ch_raw)
    if isinstance(sr_raw, bool) or not isinstance(sr_raw, int | float):
        raise PeaksError.pcm_failure("invalid PCM sample rate type")
    try:
        sr_f64 = float(sr_raw)
    except OverflowError as exc:
        raise PeaksError.pcm_failure("PCM sample rate overflows float") from exc
    if not math.isfinite(sr_f64) or sr_f64 <= 0.0 or sr_f64 > float(1 << 32):
        raise PeaksError.pcm_failure(f"invalid PCM sample rate {sr_f64}")
    if isinstance(samples_raw, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples_raw, Sequence
    ):
        raise PeaksError.pcm_failure("PCM samples must be a sequence")
    return ch_count, sr_f64, samples_raw


def _pcm16_to_f32(sample: object) -> float:
    iv = validate_int_no_bool("sample", sample)
    if iv < -32_768 or iv > 32_767:
        raise PeaksError.pcm_failure(
            f"PCM16 sample {iv} out of range [-32768, 32767]"
        )
    if iv >= 0:
        return float(iv) / 32_767.0
    return float(iv) / 32_768.0


class WaveformPyramid:
    """Headless multi-channel mipmap waveform peak pyramid."""

    __slots__ = ("_channels", "_sample_rate_hz", "_total_frames", "_levels")

    def __init__(self, channels: int, sample_rate_hz: int) -> None:
        self._channels = validate_channel_count(channels)
        self._sample_rate_hz = validate_sample_rate(sample_rate_hz)
        self._total_frames = 0
        self._levels: list[list[list[WaveformPeak]]] = [
            [[] for _ in range(MAX_LEVELS)] for _ in range(self._channels)
        ]

    @classmethod
    def new(cls, channels: int, sample_rate_hz: int) -> WaveformPyramid:
        """Construct an empty ``WaveformPyramid``."""
        return cls(channels, sample_rate_hz)

    @classmethod
    def from_samples(
        cls,
        sample_rate_hz: int,
        channels: Sequence[Sequence[float]],
    ) -> WaveformPyramid:
        """Construct a ``WaveformPyramid`` from ``[channel][frame]`` samples."""
        return cls.from_samples_with_budget(
            sample_rate_hz, channels, WorkBudget.default_max()
        )

    @classmethod
    def from_samples_with_budget(
        cls,
        sample_rate_hz: int,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> WaveformPyramid:
        """Construct a ``WaveformPyramid`` charging ``budget``."""
        resolved = resolve_work_budget(budget)
        chs = validate_sequence_bounds(
            channels, "MAX_CHANNELS", MAX_CHANNELS
        )
        pyr = cls(len(chs), sample_rate_hz)
        pyr.push_chunk_with_budget(chs, resolved)
        return pyr

    @classmethod
    def from_samples_f64(
        cls,
        sample_rate_hz: int,
        channels: Sequence[Sequence[float]],
    ) -> WaveformPyramid:
        """Construct a ``WaveformPyramid`` from ``[channel][frame]`` f64 samples."""
        return cls.from_samples_f64_with_budget(
            sample_rate_hz, channels, WorkBudget.default_max()
        )

    @classmethod
    def from_samples_f64_with_budget(
        cls,
        sample_rate_hz: int,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> WaveformPyramid:
        """Construct a ``WaveformPyramid`` from f64 samples charging ``budget``."""
        resolved = resolve_work_budget(budget)
        chs = validate_sequence_bounds(
            channels, "MAX_CHANNELS", MAX_CHANNELS
        )
        pyr = cls(len(chs), sample_rate_hz)
        pyr.push_chunk_f64_with_budget(chs, resolved)
        return pyr

    @classmethod
    def from_pcm_audio(cls, pcm: object) -> WaveformPyramid:
        """Construct a ``WaveformPyramid`` from an interleaved PCM16 buffer."""
        return cls.from_pcm_audio_with_budget(pcm, WorkBudget.default_max())

    @classmethod
    def from_pcm_audio_with_budget(
        cls, pcm: object, budget: WorkBudget
    ) -> WaveformPyramid:
        """Construct a ``WaveformPyramid`` from PCM16 charging ``budget``."""
        resolved = resolve_work_budget(budget)
        ch_count, sr_f64, samples = _extract_pcm_fields(pcm)
        sr = round(sr_f64)
        pyr = cls(ch_count, sr)
        n_samples = len(samples)
        if n_samples == 0:
            return pyr
        if n_samples % ch_count != 0:
            raise PeaksError.pcm_failure(
                "PCM sample buffer length is not divisible by channel count"
            )
        total = n_samples // ch_count
        if total > MAX_SOURCE_FRAMES:
            raise PeaksError.limit_exceeded(
                "MAX_SOURCE_FRAMES", total, MAX_SOURCE_FRAMES
            )

        offset = 0
        while offset < total:
            chunk_frames = min(total - offset, MAX_CHUNK_FRAMES)
            next_total = validate_chunk_bounds_u64(
                pyr._total_frames, chunk_frames
            ).frames
            _check_cumulative_pyramid_alloc(pyr._channels, next_total)
            work = _compute_dirty_work(
                pyr._channels, pyr._total_frames, next_total
            )
            resolved.check_available(work + chunk_frames * ch_count)

            per_ch: list[list[float]] = [[] for _ in range(ch_count)]
            for f in range(chunk_frames):
                base = (offset + f) * ch_count
                for c in range(ch_count):
                    resolved.charge(1)
                    per_ch[c].append(_pcm16_to_f32(samples[base + c]))
            pyr.push_chunk_with_budget(per_ch, resolved)
            offset += chunk_frames
        return pyr

    def channels(self) -> int:
        """Return number of audio channels in this pyramid."""
        return self._channels

    def sample_rate_hz(self) -> int:
        """Return sample rate in Hertz."""
        return self._sample_rate_hz

    def total_frames(self) -> int:
        """Return total frames currently stored per channel."""
        return self._total_frames

    def num_levels(self) -> int:
        """Return number of mipmap levels (``MAX_LEVELS = 20``)."""
        return MAX_LEVELS

    def level_peaks(self, channel: int, level: int) -> tuple[WaveformPeak, ...]:
        """Return read-only tuple of blocks at ``level`` for ``channel``."""
        ch = validate_int_no_bool("channel", channel)
        lvl = validate_int_no_bool("level", level)
        if ch < 0 or ch >= self._channels:
            raise PeaksError.out_of_bounds(
                "channel index exceeds pyramid channels"
            )
        if lvl < 0 or lvl >= MAX_LEVELS:
            raise PeaksError.out_of_bounds("mip level index >= MAX_LEVELS")
        return tuple(self._levels[ch][lvl])

    def clone(self) -> WaveformPyramid:
        """Return an independent deep copy of this pyramid."""
        copy_pyr = WaveformPyramid(self._channels, self._sample_rate_hz)
        copy_pyr._total_frames = self._total_frames
        copy_pyr._levels = [
            [list(lvl) for lvl in ch] for ch in self._levels
        ]
        return copy_pyr

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, WaveformPyramid):
            return NotImplemented
        return (
            self._channels == other._channels
            and self._sample_rate_hz == other._sample_rate_hz
            and self._total_frames == other._total_frames
            and self._levels == other._levels
        )

    def push_chunk(self, channels: Sequence[Sequence[float]]) -> None:
        """Append a chunk of ``[channel][frame]`` f32 samples."""
        self.push_chunk_with_budget(channels, WorkBudget.default_max())

    def push_chunk_f64(self, channels: Sequence[Sequence[float]]) -> None:
        """Append a chunk of ``[channel][frame]`` f64 samples."""
        self.push_chunk_f64_with_budget(channels, WorkBudget.default_max())

    def push_chunk_with_budget(
        self,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Append a chunk charging ``budget`` upfront and per inner loop."""
        self._push_chunk_impl(channels, budget, canonicalize_sample_f32)

    def push_chunk_f64_with_budget(
        self,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Append an f64 chunk charging ``budget`` upfront and per inner loop."""
        self._push_chunk_impl(channels, budget, canonicalize_sample_f64_to_f32)

    def _push_chunk_impl(
        self,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
        canon_fn: object,
    ) -> None:
        resolved = resolve_work_budget(budget)
        ch_seqs, chunk_frames, next_total = self._validate_chunk_layout(
            channels
        )
        work = _compute_dirty_work(
            self._channels, self._total_frames, next_total
        )
        resolved.check_available(work)

        clean: list[list[float]] = []
        for ch_seq in ch_seqs:
            buf = [0.0] * chunk_frames
            for idx in range(chunk_frames):
                resolved.charge(1)
                buf[idx] = canon_fn("sample", ch_seq[idx])  # type: ignore[operator]
            clean.append(buf)
        self._apply_push_clean(clean, chunk_frames, next_total, resolved)

    def update_dirty_range(
        self, start_frame: int, channels: Sequence[Sequence[float]]
    ) -> None:
        """Incrementally update ``[start_frame, start_frame + len)``."""
        self.update_dirty_range_with_budget(
            start_frame, channels, WorkBudget.default_max()
        )

    def update_dirty_range_f64(
        self, start_frame: int, channels: Sequence[Sequence[float]]
    ) -> None:
        """Incrementally update ``[start_frame, start_frame + len)`` with f64."""
        self.update_dirty_range_f64_with_budget(
            start_frame, channels, WorkBudget.default_max()
        )

    def update_dirty_range_with_budget(
        self,
        start_frame: int,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Incrementally update dirty range charging ``budget``."""
        self._update_dirty_impl(
            start_frame, channels, budget, canonicalize_sample_f32
        )

    def update_dirty_range_f64_with_budget(
        self,
        start_frame: int,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Incrementally update dirty range with f64 charging ``budget``."""
        self._update_dirty_impl(
            start_frame, channels, budget, canonicalize_sample_f64_to_f32
        )

    def _update_dirty_impl(
        self,
        start_frame: int,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
        canon_fn: object,
    ) -> None:
        resolved = resolve_work_budget(budget)
        s_frame = validate_u64("start_frame", start_frame)
        ch_seqs, dirty_frames, end_frame = self._validate_dirty_layout(
            s_frame, channels
        )
        work = _compute_dirty_work(self._channels, s_frame, end_frame)
        resolved.check_available(work)

        clean: list[list[float]] = []
        for ch_seq in ch_seqs:
            buf = [0.0] * dirty_frames
            for idx in range(dirty_frames):
                resolved.charge(1)
                buf[idx] = canon_fn("sample", ch_seq[idx])  # type: ignore[operator]
            clean.append(buf)
        self._apply_dirty_clean(
            s_frame, end_frame, dirty_frames, clean, resolved
        )

    def query_peaks(
        self,
        channel: int,
        start_frame: int,
        end_frame: int,
        num_buckets: int,
    ) -> PeakQueryResult:
        """Query ``num_buckets`` peak buckets across ``[start_frame, end_frame)``."""
        return self.query_peaks_with_budget(
            channel,
            start_frame,
            end_frame,
            num_buckets,
            WorkBudget.default_max(),
        )

    def query_peaks_with_budget(
        self,
        channel: int,
        start_frame: int,
        end_frame: int,
        num_buckets: int,
        budget: WorkBudget,
    ) -> PeakQueryResult:
        """Query ``num_buckets`` peak buckets charging ``budget``."""
        resolved = resolve_work_budget(budget)
        ch = validate_int_no_bool("channel", channel)
        if ch < 0 or ch >= self._channels:
            raise PeaksError.out_of_bounds(
                "channel index exceeds pyramid channels"
            )
        nb = validate_int_no_bool("num_buckets", num_buckets)
        if nb < 0:
            raise PeaksError.invalid_parameter(
                "num_buckets", "num_buckets must be >= 1"
            )
        if nb == 0:
            raise PeaksError.zero_division("query_peaks (num_buckets == 0)")
        if nb > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", nb, MAX_QUERY_BINS
            )

        s, e = validate_frame_range_u64(
            start_frame, end_frame, self._total_frames
        )
        span = e - s
        bucket_frames = max(1, span // nb)
        mip = select_mip_level_u64(bucket_frames, MAX_LEVELS)

        checked_alloc_count(
            nb, WAVEFORM_PEAK_BYTES, "PeakQueryResult peaks"
        )
        resolved.check_available(nb)

        ch_levels = self._levels[ch]
        peaks: list[WaveformPeak] = []
        for b in range(nb):
            b_start, b_end = compute_bucket_span_u64(s, e, nb, b)
            peaks.append(
                _reduce_range_iterative(
                    ch_levels, self._total_frames, b_start, b_end, resolved
                )
            )

        return PeakQueryResult(
            channel=ch,
            start_frame=s,
            end_frame=e,
            mip_level=mip.level,
            stride=mip.stride,
            peaks=tuple(peaks),
        )

    def _validate_chunk_layout(
        self, channels: Sequence[Sequence[float]]
    ) -> tuple[list[Sequence[object]], int, int]:
        chs = validate_sequence_bounds(
            channels, "MAX_CHANNELS", MAX_CHANNELS
        )
        if len(chs) != self._channels:
            raise PeaksError.invalid_parameter(
                "channels",
                f"expected {self._channels} channels, got {len(chs)}",
            )
        ch_seqs: list[Sequence[object]] = []
        chunk_frames: int | None = None
        for ch_raw in chs:
            ch_seq = validate_sequence_bounds(
                ch_raw, "MAX_CHUNK_FRAMES", MAX_CHUNK_FRAMES
            )
            if chunk_frames is None:
                chunk_frames = len(ch_seq)
            elif len(ch_seq) != chunk_frames:
                raise PeaksError.invalid_parameter(
                    "channels",
                    "all channels in chunk must have identical frame length",
                )
            ch_seqs.append(ch_seq)
        assert chunk_frames is not None
        next_total = validate_chunk_bounds_u64(
            self._total_frames, chunk_frames
        ).frames
        _check_cumulative_pyramid_alloc(self._channels, next_total)
        return ch_seqs, chunk_frames, next_total

    def _validate_dirty_layout(
        self, start_frame: int, channels: Sequence[Sequence[float]]
    ) -> tuple[list[Sequence[object]], int, int]:
        chs = validate_sequence_bounds(
            channels, "MAX_CHANNELS", MAX_CHANNELS
        )
        if len(chs) != self._channels:
            raise PeaksError.invalid_parameter(
                "channels",
                f"expected {self._channels} channels, got {len(chs)}",
            )
        ch_seqs: list[Sequence[object]] = []
        dirty_frames: int | None = None
        for ch_raw in chs:
            ch_seq = validate_sequence_bounds(
                ch_raw, "MAX_CHUNK_FRAMES", MAX_CHUNK_FRAMES
            )
            if dirty_frames is None:
                dirty_frames = len(ch_seq)
            elif len(ch_seq) != dirty_frames:
                raise PeaksError.invalid_parameter(
                    "channels",
                    (
                        "all channels in dirty update must have identical "
                        "frame length"
                    ),
                )
            ch_seqs.append(ch_seq)
        assert dirty_frames is not None
        if dirty_frames == 0:
            raise PeaksError.invalid_parameter(
                "dirty_frames", "dirty range length must be >= 1"
            )
        end_frame = start_frame + dirty_frames
        if end_frame > (1 << 64) - 1:
            raise PeaksError.arithmetic_overflow("dirty range end")
        validate_frame_range_u64(start_frame, end_frame, self._total_frames)
        return ch_seqs, dirty_frames, end_frame

    def _apply_push_clean(
        self,
        clean: list[list[float]],
        chunk_frames: int,
        next_total: int,
        budget: WorkBudget,
    ) -> None:
        old_total = self._total_frames
        l0_tails: list[list[WaveformPeak]] = []
        patches_by_ch: list[list[tuple[int, int, list[WaveformPeak]]]] = []

        for ch, ch_samples in enumerate(clean):
            l0_new = [
                WaveformPeak(min=s, max=s, rms=flush_ftz_f32(abs(s)))
                for s in ch_samples
            ]
            patch = _compute_dirty_patches(
                self._levels[ch],
                old_total,
                next_total,
                next_total,
                old_total,
                l0_new,
                budget,
            )
            l0_tails.append(l0_new)
            patches_by_ch.append(patch)

        for ch in range(self._channels):
            self._levels[ch][0].extend(l0_tails[ch])
            for lvl, lo_idx, vals in patches_by_ch[ch]:
                target = self._levels[ch][lvl]
                target[lo_idx : lo_idx + len(vals)] = vals
        self._total_frames = next_total

    def _apply_dirty_clean(
        self,
        start_frame: int,
        end_frame: int,
        dirty_frames: int,
        clean: list[list[float]],
        budget: WorkBudget,
    ) -> None:
        staged_l0: list[list[WaveformPeak]] = []
        patches_by_ch: list[list[tuple[int, int, list[WaveformPeak]]]] = []

        for ch, ch_samples in enumerate(clean):
            slice_peaks = [
                WaveformPeak(min=s, max=s, rms=flush_ftz_f32(abs(s)))
                for s in ch_samples
            ]
            patch = _compute_dirty_patches(
                self._levels[ch],
                start_frame,
                end_frame,
                self._total_frames,
                start_frame,
                slice_peaks,
                budget,
            )
            staged_l0.append(slice_peaks)
            patches_by_ch.append(patch)

        for ch in range(self._channels):
            self._levels[ch][0][start_frame : start_frame + dirty_frames] = (
                staged_l0[ch]
            )
            for lvl, lo_idx, vals in patches_by_ch[ch]:
                self._levels[ch][lvl][lo_idx : lo_idx + len(vals)] = vals
