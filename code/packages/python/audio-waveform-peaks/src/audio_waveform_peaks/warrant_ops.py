"""Exact-domain ``U64`` validation and geometry operations matching
``audio-waveform-peaks.warrant`` (``AUD07`` / ``VER04h``).

All 7 functions execute purely in checked ``[0, 2^64 - 1]`` integer arithmetic
with zero heap allocation, zero floating-point math, and zero recursion.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_waveform_peaks.error import (
    MAX_CHUNK_FRAMES,
    MAX_LEVELS,
    MAX_QUERY_BINS,
    MAX_SOURCE_FRAMES,
    MAX_TILES,
    MAX_WORK_BUDGET,
    U64_MAX,
    PeaksError,
    validate_u64,
)


@dataclass(frozen=True, slots=True)
class FrameTotal:
    """Validated total frame count returned by ``validate_chunk_bounds_u64``."""

    frames: int

    def __post_init__(self) -> None:
        f = validate_u64("frames", self.frames)
        if f > MAX_SOURCE_FRAMES:
            raise PeaksError.limit_exceeded(
                "MAX_SOURCE_FRAMES", f, MAX_SOURCE_FRAMES
            )


@dataclass(frozen=True, slots=True)
class MipChoice:
    """Selected mipmap level and stride (``2^level``) from ``select_mip_level_u64``."""

    level: int
    stride: int

    def __post_init__(self) -> None:
        lvl = validate_u64("level", self.level)
        st = validate_u64("stride", self.stride)
        if lvl >= MAX_LEVELS:
            raise PeaksError.limit_exceeded(
                "MAX_LEVELS", lvl + 1, MAX_LEVELS
            )
        if st != (1 << lvl):
            raise PeaksError.invalid_parameter(
                "stride", f"stride {st} must equal 2^{lvl}"
            )


@dataclass(frozen=True, slots=True)
class TileCount:
    """Validated cumulative tile count returned by ``validate_tile_budget_u64``."""

    tiles: int

    def __post_init__(self) -> None:
        t = validate_u64("tiles", self.tiles)
        if t > MAX_TILES:
            raise PeaksError.limit_exceeded("MAX_TILES", t, MAX_TILES)


@dataclass(frozen=True, slots=True)
class BudgetRemaining:
    """Remaining work budget returned by ``validate_work_budget_u64``."""

    remaining: int

    def __post_init__(self) -> None:
        r = validate_u64("remaining", self.remaining)
        if r > MAX_WORK_BUDGET:
            raise PeaksError.limit_exceeded(
                "MAX_WORK_BUDGET", r, MAX_WORK_BUDGET
            )


def validate_frame_range_u64(
    start_frame: int, end_frame: int, total_frames: int
) -> tuple[int, int]:
    """Validate half-open frame range ``[start_frame, end_frame)``."""
    s = validate_u64("start_frame", start_frame)
    e = validate_u64("end_frame", end_frame)
    tot = validate_u64("total_frames", total_frames)
    if tot > MAX_SOURCE_FRAMES:
        raise PeaksError.limit_exceeded(
            "MAX_SOURCE_FRAMES", tot, MAX_SOURCE_FRAMES
        )
    if s >= e:
        raise PeaksError.invalid_parameter(
            "start_frame",
            "start_frame must be strictly less than end_frame",
        )
    if e > tot:
        raise PeaksError.out_of_bounds("end_frame exceeds total_frames")
    return s, e


def validate_chunk_bounds_u64(
    current_frames: int, chunk_frames: int
) -> FrameTotal:
    """Validate appending ``chunk_frames`` onto ``current_frames``."""
    cur = validate_u64("current_frames", current_frames)
    chk = validate_u64("chunk_frames", chunk_frames)
    if chk == 0:
        raise PeaksError.invalid_parameter(
            "chunk_frames", "chunk length must be >= 1"
        )
    if chk > MAX_CHUNK_FRAMES:
        raise PeaksError.limit_exceeded(
            "MAX_CHUNK_FRAMES", chk, MAX_CHUNK_FRAMES
        )
    next_total = cur + chk
    if next_total > U64_MAX:
        raise PeaksError.arithmetic_overflow("chunk total frames")
    if next_total > MAX_SOURCE_FRAMES:
        raise PeaksError.limit_exceeded(
            "MAX_SOURCE_FRAMES", next_total, MAX_SOURCE_FRAMES
        )
    return FrameTotal(frames=next_total)


def select_mip_level_u64(bucket_frames: int, max_levels: int) -> MipChoice:
    """Pick coarsest level ``k in 0..max_levels`` with ``2^k <= bucket_frames``."""
    bf = validate_u64("bucket_frames", bucket_frames)
    ml = validate_u64("max_levels", max_levels)
    if bf == 0:
        raise PeaksError.zero_division(
            "select_mip_level_u64 (bucket_frames == 0)"
        )
    if ml == 0:
        raise PeaksError.invalid_parameter(
            "max_levels", "max_levels must be >= 1"
        )
    if ml > MAX_LEVELS:
        raise PeaksError.limit_exceeded("MAX_LEVELS", ml, MAX_LEVELS)
    raw_level = bf.bit_length() - 1
    level = min(raw_level, ml - 1)
    stride = 1 << level
    return MipChoice(level=level, stride=stride)


def compute_bucket_span_u64(
    start_frame: int, end_frame: int, num_buckets: int, bucket_idx: int
) -> tuple[int, int]:
    """Compute half-open sample span ``[b_start, b_end)`` for ``bucket_idx``."""
    s = validate_u64("start_frame", start_frame)
    e = validate_u64("end_frame", end_frame)
    nb = validate_u64("num_buckets", num_buckets)
    idx = validate_u64("bucket_idx", bucket_idx)
    if nb == 0:
        raise PeaksError.zero_division(
            "compute_bucket_span_u64 (num_buckets == 0)"
        )
    if nb > MAX_QUERY_BINS:
        raise PeaksError.limit_exceeded("MAX_QUERY_BINS", nb, MAX_QUERY_BINS)
    if e > MAX_SOURCE_FRAMES:
        raise PeaksError.limit_exceeded(
            "MAX_SOURCE_FRAMES", e, MAX_SOURCE_FRAMES
        )
    if s >= e:
        raise PeaksError.invalid_parameter(
            "start_frame",
            "start_frame must be strictly less than end_frame",
        )
    if idx >= nb:
        raise PeaksError.out_of_bounds("bucket_idx >= num_buckets")

    span = e - s
    b_start = s + (idx * span) // nb
    b_end = (
        b_start + 1
        if span < nb
        else s + ((idx + 1) * span) // nb
    )
    return b_start, b_end


def validate_tile_budget_u64(
    tiles_x: int, tiles_y: int, existing_tiles: int
) -> TileCount:
    """Validate adding ``tiles_x * tiles_y`` onto ``existing_tiles``."""
    tx = validate_u64("tiles_x", tiles_x)
    ty = validate_u64("tiles_y", tiles_y)
    ex = validate_u64("existing_tiles", existing_tiles)
    if tx == 0 or ty == 0:
        raise PeaksError.zero_division(
            "validate_tile_budget_u64 (zero tile grid dimension)"
        )
    grid = tx * ty
    if grid > U64_MAX:
        raise PeaksError.arithmetic_overflow("tile grid product")
    total = ex + grid
    if total > U64_MAX:
        raise PeaksError.arithmetic_overflow("total tile count")
    if total > MAX_TILES:
        raise PeaksError.limit_exceeded("MAX_TILES", total, MAX_TILES)
    return TileCount(tiles=total)


def validate_work_budget_u64(
    remaining: int, requested: int
) -> BudgetRemaining:
    """Deduct ``requested`` work units from ``remaining`` (``<= MAX_WORK_BUDGET``)."""
    rem = validate_u64("remaining", remaining)
    req = validate_u64("requested", requested)
    if rem > MAX_WORK_BUDGET:
        raise PeaksError.limit_exceeded(
            "MAX_WORK_BUDGET", rem, MAX_WORK_BUDGET
        )
    if req > rem:
        raise PeaksError.work_budget_exhausted(req, rem)
    return BudgetRemaining(remaining=rem - req)


def dirty_stft_frame_bounds_u64(
    dirty_start: int,
    dirty_end: int,
    n_fft: int,
    hop_length: int,
    total_stft_frames: int,
) -> tuple[int, int]:
    """Compute half-open STFT frame range ``[first_stft, last_stft)``."""
    ds = validate_u64("dirty_start", dirty_start)
    de = validate_u64("dirty_end", dirty_end)
    nf = validate_u64("n_fft", n_fft)
    hop = validate_u64("hop_length", hop_length)
    tot = validate_u64("total_stft_frames", total_stft_frames)
    if nf == 0 or hop == 0:
        raise PeaksError.zero_division(
            "dirty_stft_frame_bounds_u64 (n_fft or hop_length == 0)"
        )
    if de > MAX_SOURCE_FRAMES:
        raise PeaksError.limit_exceeded(
            "MAX_SOURCE_FRAMES", de, MAX_SOURCE_FRAMES
        )
    if tot > MAX_SOURCE_FRAMES:
        raise PeaksError.limit_exceeded(
            "MAX_SOURCE_FRAMES", tot, MAX_SOURCE_FRAMES
        )
    if ds >= de:
        raise PeaksError.invalid_parameter(
            "dirty_start",
            "dirty_start must be strictly less than dirty_end",
        )

    first_raw = 0 if ds < nf else (ds - nf) // hop + 1
    first = min(first_raw, tot)
    last_raw = (de - 1) // hop + 1
    last = max(first, min(last_raw, tot))
    return first, last
