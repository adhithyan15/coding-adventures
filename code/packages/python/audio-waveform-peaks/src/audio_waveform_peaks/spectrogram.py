"""2D STFT Spectrogram LOD Tile Cache (``AUD07``).

``SpectrogramCache`` partitions a time-frequency STFT magnitude/dB spectrogram
into fixed-dimension tiles (``tile_frames x tile_bins``) across up to
``MAX_LEVELS`` (``20``) time-LOD levels (``stride = 2^level``), bounded
globally by ``MAX_TILES`` (``65_536``):

- **Zero uncharged full-buffer scans or tile clones**: ``push_chunk`` computes
  STFT only for newly completed frames; ``update_dirty_range`` recomputes only
  the overlapping ``[first_stft, last_stft)`` frames and stages only the
  contiguous dirty column strip per level.
- **``O(log N)`` zoom/pan rendering (``query_tiles``)**: selects the coarsest
  LOD level whose time stride ``<= target_time_stride``, returning intersecting
  tiles and a downsampled ``width x height`` (``<= max_width x max_height``)
  grid while enforcing ``WorkBudget`` upfront (including radix-2 / Bluestein
  FFT butterfly ops and cloned tile cell counts) and inside every inner loop.
- **Exact weighted RMS (``CWE-682``)**: combines ``mag_rms^2`` weighted by each
  column's actual covered level-0 STFT frame count across every LOD level and
  query region.
- **Atomic data rollback**: every mutating call validates samples, tile
  budgets, cumulative allocations (``<= MAX_ALLOC_BYTES``), and ``WorkBudget``
  before modifying ``self``; spent work remains charged to ``WorkBudget``.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Sequence
from dataclasses import dataclass

from audio_waveform_peaks._fft import DSP_STFT_MAX_SAMPLES, WindowType, stft
from audio_waveform_peaks.budget import WorkBudget, resolve_work_budget
from audio_waveform_peaks.error import (
    FLOAT32_BYTES,
    INTEGER_TOLERANCE,
    MAX_CHUNK_FRAMES,
    MAX_LEVELS,
    MAX_QUERY_BINS,
    MAX_SOURCE_FRAMES,
    MAX_TILES,
    SPECTROGRAM_CELL_BYTES,
    PeaksError,
    canonicalize_sample_f32,
    canonicalize_sample_f64_to_f32,
    checked_alloc_count,
    flush_ftz_f32,
    validate_float_no_bool,
    validate_int_no_bool,
    validate_sample_rate,
    validate_sequence_bounds,
    validate_u64,
)
from audio_waveform_peaks.warrant_ops import (
    dirty_stft_frame_bounds_u64,
    select_mip_level_u64,
    validate_chunk_bounds_u64,
    validate_frame_range_u64,
    validate_tile_budget_u64,
)
from audio_waveform_peaks.waveform import _extract_pcm_fields, _pcm16_to_f32

MIN_FFT_SIZE: int = 2
MIN_DB_FLOOR: float = -200.0
MAX_DB_FLOOR: float = -1.0


def _ceil_div(num: int, den: int) -> int:
    return (num + den - 1) // den


@dataclass(frozen=True, slots=True)
class SpectrogramConfig:
    """Configuration for ``SpectrogramCache``."""

    sample_rate_hz: int = 48_000
    n_fft: int = 256
    hop_length: int = 128
    window: WindowType = WindowType.HANN
    tile_frames: int = 64
    tile_bins: int = 64
    db_floor: float = -120.0

    def __post_init__(self) -> None:
        self.validate()

    @classmethod
    def new(
        cls,
        sample_rate_hz: int,
        n_fft: int,
        hop_length: int,
        window: WindowType,
        tile_frames: int,
        tile_bins: int,
        db_floor: float,
    ) -> SpectrogramConfig:
        """Construct and validate a ``SpectrogramConfig``."""
        return cls(
            sample_rate_hz=sample_rate_hz,
            n_fft=n_fft,
            hop_length=hop_length,
            window=window,
            tile_frames=tile_frames,
            tile_bins=tile_bins,
            db_floor=db_floor,
        )

    @classmethod
    def default(cls) -> SpectrogramConfig:
        """Construct the default ``SpectrogramConfig``."""
        return cls()

    def validate(self) -> None:
        """Validate all configuration parameters and zero-divisor invariants."""
        validate_sample_rate(self.sample_rate_hz)
        nf = validate_int_no_bool("n_fft", self.n_fft)
        hop = validate_int_no_bool("hop_length", self.hop_length)
        tf = validate_int_no_bool("tile_frames", self.tile_frames)
        tb = validate_int_no_bool("tile_bins", self.tile_bins)

        if nf == 0:
            raise PeaksError.zero_division("SpectrogramConfig (n_fft == 0)")
        if hop == 0:
            raise PeaksError.zero_division(
                "SpectrogramConfig (hop_length == 0)"
            )
        if tf == 0:
            raise PeaksError.zero_division(
                "SpectrogramConfig (tile_frames == 0)"
            )
        if tb == 0:
            raise PeaksError.zero_division(
                "SpectrogramConfig (tile_bins == 0)"
            )
        if nf < MIN_FFT_SIZE:
            raise PeaksError.invalid_parameter(
                "n_fft", f"n_fft must be >= {MIN_FFT_SIZE}"
            )
        if nf > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", nf, MAX_QUERY_BINS
            )
        if hop < 0:
            raise PeaksError.invalid_parameter(
                "hop_length", "hop_length must be >= 1"
            )
        if hop > MAX_CHUNK_FRAMES:
            raise PeaksError.limit_exceeded(
                "MAX_CHUNK_FRAMES", hop, MAX_CHUNK_FRAMES
            )
        if tf < 0:
            raise PeaksError.invalid_parameter(
                "tile_frames", "tile_frames must be >= 1"
            )
        if tf > MAX_CHUNK_FRAMES:
            raise PeaksError.limit_exceeded(
                "MAX_CHUNK_FRAMES", tf, MAX_CHUNK_FRAMES
            )
        if tb < 0:
            raise PeaksError.invalid_parameter(
                "tile_bins", "tile_bins must be >= 1"
            )
        if tb > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", tb, MAX_QUERY_BINS
            )
        if not isinstance(self.window, WindowType):
            raise PeaksError.invalid_parameter(
                "window",
                f"expected WindowType, got {type(self.window).__name__}",
            )
        dbf = validate_float_no_bool("db_floor", self.db_floor)
        if dbf < MIN_DB_FLOOR or dbf > MAX_DB_FLOOR:
            raise PeaksError.invalid_parameter(
                "db_floor",
                (
                    f"db_floor must be finite in "
                    f"[{MIN_DB_FLOOR}, {MAX_DB_FLOOR}]"
                ),
            )
        object.__setattr__(self, "db_floor", dbf)
        checked_alloc_count(
            tf * tb, SPECTROGRAM_CELL_BYTES, "single SpectrogramTile"
        )

    def freq_bins(self) -> int:
        """Return number of non-negative frequency bins (``n_fft // 2 + 1``)."""
        return self.n_fft // 2 + 1


@dataclass(frozen=True, slots=True)
class SpectrogramCell:
    """Time-frequency summary cell stored in a tile or query grid."""

    mag_min: float
    mag_max: float
    mag_rms: float
    db_max: float

    def __post_init__(self) -> None:
        mmin = flush_ftz_f32(self.mag_min)
        mmax = flush_ftz_f32(self.mag_max)
        mrms = flush_ftz_f32(self.mag_rms)
        dbm = flush_ftz_f32(self.db_max)
        if mmin < 0.0:
            raise PeaksError.invalid_parameter(
                "mag_min", f"mag_min ({mmin}) must be >= 0.0"
            )
        if mmin > mmax:
            raise PeaksError.invalid_parameter(
                "mag_min", f"mag_min ({mmin}) must be <= mag_max ({mmax})"
            )
        if mrms < 0.0:
            raise PeaksError.invalid_parameter(
                "mag_rms", f"mag_rms ({mrms}) must be >= 0.0"
            )
        if dbm < MIN_DB_FLOOR:
            raise PeaksError.invalid_parameter(
                "db_max", f"db_max ({dbm}) must be >= {MIN_DB_FLOOR}"
            )
        object.__setattr__(self, "mag_min", mmin)
        object.__setattr__(self, "mag_max", mmax)
        object.__setattr__(self, "mag_rms", mrms)
        object.__setattr__(self, "db_max", dbm)


@dataclass(frozen=True, slots=True)
class SpectrogramTile:
    """Single 2D time-frequency tile at LOD ``level``."""

    level: int
    tile_x: int
    tile_y: int
    stride: int
    frame_offset: int
    bin_offset: int
    width: int
    height: int
    cells: tuple[SpectrogramCell, ...]

    def __post_init__(self) -> None:
        lvl = validate_u64("level", self.level)
        if lvl >= MAX_LEVELS:
            raise PeaksError.limit_exceeded(
                "MAX_LEVELS", lvl + 1, MAX_LEVELS
            )
        tx = validate_u64("tile_x", self.tile_x)
        ty = validate_u64("tile_y", self.tile_y)
        if tx >= MAX_TILES or ty >= MAX_TILES:
            raise PeaksError.limit_exceeded(
                "MAX_TILES", max(tx, ty) + 1, MAX_TILES
            )
        st = validate_u64("stride", self.stride)
        if st != (1 << lvl):
            raise PeaksError.invalid_parameter(
                "stride", f"stride {st} must equal 2^{lvl}"
            )
        validate_u64("frame_offset", self.frame_offset)
        boff = validate_u64("bin_offset", self.bin_offset)
        if boff > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", boff, MAX_QUERY_BINS
            )
        w = validate_u64("width", self.width)
        h = validate_u64("height", self.height)
        if w == 0 or h == 0:
            raise PeaksError.zero_division(
                "SpectrogramTile (width or height == 0)"
            )
        if w > MAX_CHUNK_FRAMES:
            raise PeaksError.limit_exceeded(
                "MAX_CHUNK_FRAMES", w, MAX_CHUNK_FRAMES
            )
        if h > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", h, MAX_QUERY_BINS
            )
        max_cells = checked_alloc_count(
            w * h, SPECTROGRAM_CELL_BYTES, "SpectrogramTile cells"
        )
        cells_seq = validate_sequence_bounds(
            self.cells,
            "SpectrogramTile cells",
            max_cells,
            limit_name="MAX_ALLOC_BYTES",
        )
        if len(cells_seq) != w * h:
            raise PeaksError.invalid_parameter(
                "cells",
                f"expected {w * h} cells (width * height), got {len(cells_seq)}",
            )
        for c in cells_seq:
            if not isinstance(c, SpectrogramCell):
                raise PeaksError.invalid_parameter(
                    "cells",
                    f"expected SpectrogramCell, got {type(c).__name__}",
                )
        object.__setattr__(self, "cells", tuple(cells_seq))

    def cell(self, col: int, row: int) -> SpectrogramCell | None:
        """Lookup cell at local ``(col, row)`` within this tile."""
        c = validate_int_no_bool("col", col)
        r = validate_int_no_bool("row", row)
        if 0 <= c < self.width and 0 <= r < self.height:
            return self.cells[c * self.height + r]
        return None


@dataclass(frozen=True, slots=True)
class SpectrogramQueryResult:
    """Output of ``SpectrogramCache.query_tiles``."""

    start_frame: int
    end_frame: int
    low_bin: int
    high_bin: int
    mip_level: int
    stride: int
    width: int
    height: int
    tiles: tuple[SpectrogramTile, ...]
    summary: tuple[SpectrogramCell, ...]

    def __post_init__(self) -> None:
        s, e = validate_frame_range_u64(
            self.start_frame, self.end_frame, MAX_SOURCE_FRAMES
        )
        lb = validate_u64("low_bin", self.low_bin)
        hb = validate_u64("high_bin", self.high_bin)
        if lb >= hb:
            raise PeaksError.invalid_parameter(
                "low_bin", "low_bin must be strictly less than high_bin"
            )
        if hb > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", hb, MAX_QUERY_BINS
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
        w = validate_u64("width", self.width)
        h = validate_u64("height", self.height)
        if w > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", w, MAX_QUERY_BINS
            )
        if h > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", h, MAX_QUERY_BINS
            )
        tiles_seq = validate_sequence_bounds(
            self.tiles, "MAX_TILES", MAX_TILES
        )
        for t in tiles_seq:
            if not isinstance(t, SpectrogramTile):
                raise PeaksError.invalid_parameter(
                    "tiles",
                    f"expected SpectrogramTile, got {type(t).__name__}",
                )
        expected_summary = checked_alloc_count(
            w * h, SPECTROGRAM_CELL_BYTES, "SpectrogramQueryResult summary"
        )
        sum_seq = validate_sequence_bounds(
            self.summary,
            "SpectrogramQueryResult summary",
            expected_summary,
            limit_name="MAX_ALLOC_BYTES",
        )
        if len(sum_seq) != w * h:
            raise PeaksError.invalid_parameter(
                "summary",
                f"expected {w * h} summary cells, got {len(sum_seq)}",
            )
        for c in sum_seq:
            if not isinstance(c, SpectrogramCell):
                raise PeaksError.invalid_parameter(
                    "summary",
                    f"expected SpectrogramCell, got {type(c).__name__}",
                )
        object.__setattr__(self, "start_frame", s)
        object.__setattr__(self, "end_frame", e)
        object.__setattr__(self, "tiles", tuple(tiles_seq))
        object.__setattr__(self, "summary", tuple(sum_seq))

    def summary_cell(self, col: int, row: int) -> SpectrogramCell | None:
        """Lookup summary cell at ``(col, row)``."""
        c = validate_int_no_bool("col", col)
        r = validate_int_no_bool("row", row)
        if 0 <= c < self.width and 0 <= r < self.height:
            return self.summary[c * self.height + r]
        return None


class _TileBuf:
    """Internal mutable tile storage supporting O(dirty_cols) column updates."""

    __slots__ = (
        "level",
        "tile_x",
        "tile_y",
        "stride",
        "frame_offset",
        "bin_offset",
        "width",
        "height",
        "cells",
    )

    def __init__(
        self,
        level: int,
        tile_x: int,
        tile_y: int,
        stride: int,
        frame_offset: int,
        bin_offset: int,
        width: int,
        height: int,
        cells: list[SpectrogramCell],
    ) -> None:
        self.level = level
        self.tile_x = tile_x
        self.tile_y = tile_y
        self.stride = stride
        self.frame_offset = frame_offset
        self.bin_offset = bin_offset
        self.width = width
        self.height = height
        self.cells = cells

    def to_public(self) -> SpectrogramTile:
        return SpectrogramTile(
            level=self.level,
            tile_x=self.tile_x,
            tile_y=self.tile_y,
            stride=self.stride,
            frame_offset=self.frame_offset,
            bin_offset=self.bin_offset,
            width=self.width,
            height=self.height,
            cells=tuple(self.cells),
        )

    def clone(self) -> _TileBuf:
        return _TileBuf(
            self.level,
            self.tile_x,
            self.tile_y,
            self.stride,
            self.frame_offset,
            self.bin_offset,
            self.width,
            self.height,
            list(self.cells),
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _TileBuf):
            return NotImplemented
        return (
            self.level == other.level
            and self.tile_x == other.tile_x
            and self.tile_y == other.tile_y
            and self.stride == other.stride
            and self.frame_offset == other.frame_offset
            and self.bin_offset == other.bin_offset
            and self.width == other.width
            and self.height == other.height
            and self.cells == other.cells
        )


def _fft_ops_per_frame(n_fft: int) -> int:
    if (n_fft & (n_fft - 1)) == 0:
        log2_n = max(1, n_fft.bit_length() - 1)
        return n_fft + n_fft * log2_n
    min_len = max(1, 2 * n_fft - 1)
    m = 1 << (min_len - 1).bit_length()
    log2_m = max(1, m.bit_length() - 1)
    return n_fft + 3 * m * log2_m + 2 * n_fft


def _estimate_stft_and_tile_work(
    sample_len: int,
    first_stft: int,
    last_stft: int,
    total_stft_frames: int,
    n_fft: int,
    freq_bins: int,
    num_levels: int,
) -> int:
    dirty_frames = max(0, last_stft - first_stft)
    if dirty_frames == 0:
        return sample_len
    per_frame_fft = _fft_ops_per_frame(n_fft)
    total = (
        sample_len
        + dirty_frames * per_frame_fft
        + dirty_frames * freq_bins * 2
    )
    lo = first_stft
    hi = last_stft
    lvl = 1
    limit_lvl = max(1, num_levels)
    while lvl < limit_lvl and lo < total_stft_frames:
        lo_k = lo >> 1
        hi_k = (hi + 1) >> 1
        cols_k = max(0, hi_k - lo_k)
        total += cols_k * freq_bins
        lo = lo_k
        hi = hi_k
        lvl += 1
    return total


def _compute_total_stft_frames(
    total_source: int, n_fft: int, hop_length: int
) -> int:
    if total_source < n_fft:
        return 0
    return 1 + (total_source - n_fft) // hop_length


def _compute_tile_layout(
    total_source_frames: int,
    total_stft_frames: int,
    freq_bins: int,
    tile_frames: int,
    tiles_y: int,
) -> tuple[list[int], int]:
    if total_stft_frames == 0:
        checked_alloc_count(
            total_source_frames,
            FLOAT32_BYTES,
            "SpectrogramCache sample buffer",
        )
        return [], 0

    tiles_x_per_level: list[int] = []
    total_tiles = 0
    total_cells = 0
    for lvl in range(MAX_LEVELS):
        stride = 1 << lvl
        grid_frames = _ceil_div(total_stft_frames, stride)
        tiles_x = _ceil_div(grid_frames, tile_frames)
        checked = validate_tile_budget_u64(tiles_x, tiles_y, total_tiles)
        total_tiles = checked.tiles
        tiles_x_per_level.append(tiles_x)
        total_cells += grid_frames * freq_bins
        if grid_frames <= 1:
            break

    cumulative_bytes = (
        total_source_frames * FLOAT32_BYTES
        + total_cells * SPECTROGRAM_CELL_BYTES
    )
    checked_alloc_count(
        cumulative_bytes, 1, "SpectrogramCache cumulative memory"
    )
    if total_tiles > MAX_TILES:
        raise PeaksError.limit_exceeded("MAX_TILES", total_tiles, MAX_TILES)
    return tiles_x_per_level, total_tiles


def _col_frame_count(col: int, level: int, total_stft_frames: int) -> int:
    stride = 1 << level
    start = col << level
    if start >= total_stft_frames:
        return 0
    return min(total_stft_frames - start, stride)


def _combine_two_cells_weighted(
    a: SpectrogramCell,
    w_a: int,
    b: SpectrogramCell,
    w_b: int,
    db_floor: float,
) -> SpectrogramCell:
    mag_min = min(a.mag_min, b.mag_min)
    mag_max = max(a.mag_max, b.mag_max)
    db_max = max(a.db_max, b.db_max, db_floor)
    total_w = w_a + w_b
    if total_w == 0:
        rms_raw = 0.0
    else:
        sum_sq = (
            a.mag_rms * a.mag_rms * float(w_a)
            + b.mag_rms * b.mag_rms * float(w_b)
        )
        rms_raw = math.sqrt(sum_sq / float(total_w))
    return SpectrogramCell(
        mag_min=mag_min,
        mag_max=mag_max,
        mag_rms=rms_raw,
        db_max=db_max,
    )


def _compute_stft_cells_for_range(
    config: SpectrogramConfig,
    first_stft: int,
    last_stft: int,
    read_sample: Callable[[int], float],
    budget: WorkBudget,
) -> list[SpectrogramCell]:
    nf = config.n_fft
    hop = config.hop_length
    bins = config.freq_bins()
    total_frames = last_stft - first_stft
    checked_alloc_count(
        total_frames * bins, SPECTROGRAM_CELL_BYTES, "STFT dirty cells"
    )
    cells: list[SpectrogramCell] = []

    floats_per_frame = bins * 2
    max_frames_by_out = max(1, DSP_STFT_MAX_SAMPLES // floats_per_frame)
    if nf <= DSP_STFT_MAX_SAMPLES:
        max_frames_by_in = (DSP_STFT_MAX_SAMPLES - nf) // hop + 1
    else:
        max_frames_by_in = 1
    batch_cap = max(
        1, min(MAX_CHUNK_FRAMES, max_frames_by_out, max_frames_by_in)
    )

    per_frame_fft_ops = _fft_ops_per_frame(nf)
    cur = first_stft
    while cur < last_stft:
        batch_frames = min(last_stft - cur, batch_cap)
        budget.charge(batch_frames * per_frame_fft_ops)

        sig_start = cur * hop
        sig_len = (batch_frames - 1) * hop + nf
        sig = [read_sample(sig_start + i) for i in range(sig_len)]

        spec = stft(sig, nf, hop, config.window)
        expected = batch_frames * bins * 2
        if len(spec) != expected:
            raise PeaksError.stft_failure(
                f"unexpected STFT output length {len(spec)} != {expected}"
            )

        for m in range(batch_frames):
            frame_off = m * bins * 2
            for k in range(bins):
                budget.charge(1)
                re = spec[frame_off + 2 * k]
                im = spec[frame_off + 2 * k + 1]
                mag_f64 = math.hypot(re, im)
                if not math.isfinite(mag_f64):
                    raise PeaksError.stft_failure("non-finite STFT magnitude")
                mag = flush_ftz_f32(mag_f64)
                db_raw = 20.0 * math.log10(max(mag_f64, 1.0e-12))
                db_max = flush_ftz_f32(max(db_raw, config.db_floor))
                cells.append(
                    SpectrogramCell(
                        mag_min=mag,
                        mag_max=mag,
                        mag_rms=mag,
                        db_max=db_max,
                    )
                )
        cur += batch_frames
    return cells


def _stage_dirty_tile_patches(
    existing_levels: list[list[_TileBuf]],
    target_tx_per_level: list[int],
    tiles_y: int,
    tile_frames: int,
    tile_bins: int,
    total_stft_frames: int,
    freq_bins: int,
    db_floor: float,
    dirty_l0_start: int,
    dirty_l0_end: int,
    l0_cells: list[SpectrogramCell],
    budget: WorkBudget,
) -> list[tuple[int, int, int, int, int, list[SpectrogramCell]]]:
    num_levels = len(target_tx_per_level)
    if num_levels == 0:
        return []

    budget.charge((dirty_l0_end - dirty_l0_start) * freq_bins)
    staged: list[tuple[int, int, int, int, int, list[SpectrogramCell]]] = [
        (
            0,
            dirty_l0_start,
            dirty_l0_end,
            total_stft_frames,
            target_tx_per_level[0],
            l0_cells,
        )
    ]

    lo_col = dirty_l0_start
    hi_col = dirty_l0_end
    for lvl in range(1, num_levels):
        target_tx = target_tx_per_level[lvl]
        lo_k = lo_col >> 1
        hi_k = (hi_col + 1) >> 1
        stride_k = 1 << lvl
        grid_frames_k = _ceil_div(total_stft_frames, stride_k)
        prev_grid_frames = _ceil_div(total_stft_frames, 1 << (lvl - 1))

        _, prev_col_lo, prev_col_hi, _, _, prev_cells = staged[lvl - 1]
        prev_level = (
            existing_levels[lvl - 1]
            if lvl - 1 < len(existing_levels)
            else []
        )

        cells_k: list[SpectrogramCell] = []
        for col_k in range(lo_k, hi_k):
            c0 = col_k * 2
            c1 = c0 + 1 if c0 + 1 < prev_grid_frames else None
            w0 = _col_frame_count(c0, lvl - 1, total_stft_frames)
            w1 = (
                _col_frame_count(c1, lvl - 1, total_stft_frames)
                if c1 is not None
                else 0
            )
            c0_in_patch = prev_col_lo <= c0 < prev_col_hi
            c1_in_patch = c1 is not None and (prev_col_lo <= c1 < prev_col_hi)

            c0_tx = c0 // tile_frames
            c0_lc = c0 % tile_frames
            c1_tx = c1 // tile_frames if c1 is not None else 0
            c1_lc = c1 % tile_frames if c1 is not None else 0

            for bin_idx in range(freq_bins):
                budget.charge(1)
                if c0_in_patch:
                    cell0 = prev_cells[
                        (c0 - prev_col_lo) * freq_bins + bin_idx
                    ]
                else:
                    ty = bin_idx // tile_bins
                    lb = bin_idx % tile_bins
                    t0 = prev_level[c0_tx * tiles_y + ty]
                    cell0 = t0.cells[c0_lc * t0.height + lb]

                if c1 is not None:
                    if c1_in_patch:
                        cell1 = prev_cells[
                            (c1 - prev_col_lo) * freq_bins + bin_idx
                        ]
                    else:
                        ty = bin_idx // tile_bins
                        lb = bin_idx % tile_bins
                        t1 = prev_level[c1_tx * tiles_y + ty]
                        cell1 = t1.cells[c1_lc * t1.height + lb]
                    cell = _combine_two_cells_weighted(
                        cell0, w0, cell1, w1, db_floor
                    )
                else:
                    cell = cell0
                cells_k.append(cell)

        staged.append(
            (lvl, lo_k, hi_k, grid_frames_k, target_tx, cells_k)
        )
        lo_col = lo_k
        hi_col = hi_k

    return staged


def _commit_staged_tile_patches(
    levels: list[list[_TileBuf]],
    staged: list[tuple[int, int, int, int, int, list[SpectrogramCell]]],
    tiles_y: int,
    tile_frames: int,
    tile_bins: int,
    freq_bins: int,
    db_floor: float,
) -> None:
    zero_cell = SpectrogramCell(
        mag_min=0.0, mag_max=0.0, mag_rms=0.0, db_max=db_floor
    )

    for lvl, col_lo, col_hi, grid_frames, target_tx, patch_cells in staged:
        while len(levels) <= lvl:
            levels.append([])
        target = levels[lvl]
        stride = 1 << lvl
        existing_tx = len(target) // max(1, tiles_y)

        if existing_tx > 0:
            tail_tx = existing_tx - 1
            new_w = min(grid_frames - tail_tx * tile_frames, tile_frames)
            for ty in range(tiles_y):
                tile = target[tail_tx * tiles_y + ty]
                if tile.width != new_w:
                    needed = new_w * tile.height
                    cur_len = len(tile.cells)
                    if needed > cur_len:
                        tile.cells.extend([zero_cell] * (needed - cur_len))
                    elif needed < cur_len:
                        del tile.cells[needed:]
                    tile.width = new_w

        for tx in range(existing_tx, target_tx):
            col_start = tx * tile_frames
            width = min(grid_frames - col_start, tile_frames)
            for ty in range(tiles_y):
                bin_offset = ty * tile_bins
                height = min(freq_bins - bin_offset, tile_bins)
                target.append(
                    _TileBuf(
                        level=lvl,
                        tile_x=tx,
                        tile_y=ty,
                        stride=stride,
                        frame_offset=col_start * stride,
                        bin_offset=bin_offset,
                        width=width,
                        height=height,
                        cells=[zero_cell] * (width * height),
                    )
                )

        for col in range(col_lo, col_hi):
            tx = col // tile_frames
            local_col = col % tile_frames
            src_base = (col - col_lo) * freq_bins
            for ty in range(tiles_y):
                tile = target[tx * tiles_y + ty]
                h = tile.height
                bin_off = tile.bin_offset
                dst_off = local_col * h
                tile.cells[dst_off : dst_off + h] = patch_cells[
                    src_base + bin_off : src_base + bin_off + h
                ]


def _reduce_level_region(
    level_tiles: list[_TileBuf],
    level: int,
    total_stft_frames: int,
    tiles_y: int,
    tile_frames: int,
    tile_bins: int,
    col_start: int,
    col_end: int,
    bin_start: int,
    bin_end: int,
    db_floor: float,
    budget: WorkBudget,
) -> SpectrogramCell:
    mag_min = math.inf
    mag_max = -math.inf
    db_max = db_floor
    sum_sq = 0.0
    total_weight = 0

    for c in range(col_start, col_end):
        tx = c // tile_frames
        lc = c % tile_frames
        col_weight = _col_frame_count(c, level, total_stft_frames)
        for b in range(bin_start, bin_end):
            budget.charge(1)
            ty = b // tile_bins
            lb = b % tile_bins
            tile = level_tiles[tx * tiles_y + ty]
            cell = tile.cells[lc * tile.height + lb]
            if cell.mag_min < mag_min:
                mag_min = cell.mag_min
            if cell.mag_max > mag_max:
                mag_max = cell.mag_max
            if cell.db_max > db_max:
                db_max = cell.db_max
            sum_sq += cell.mag_rms * cell.mag_rms * float(col_weight)
            total_weight += col_weight

    if total_weight == 0:
        raise PeaksError.zero_division("reduce_level_region (empty region)")
    mag_rms = flush_ftz_f32(math.sqrt(sum_sq / float(total_weight)))
    return SpectrogramCell(
        mag_min=mag_min,
        mag_max=mag_max,
        mag_rms=mag_rms,
        db_max=db_max,
    )


class SpectrogramCache:
    """Headless 2D STFT spectrogram LOD tile cache."""

    __slots__ = (
        "_config",
        "_freq_bins",
        "_tiles_y",
        "_samples",
        "_total_stft_frames",
        "_levels",
        "_total_tiles",
    )

    def __init__(self, config: SpectrogramConfig) -> None:
        if not isinstance(config, SpectrogramConfig):
            raise PeaksError.invalid_parameter(
                "config",
                f"expected SpectrogramConfig, got {type(config).__name__}",
            )
        config.validate()
        self._config = config
        self._freq_bins = config.freq_bins()
        self._tiles_y = _ceil_div(self._freq_bins, config.tile_bins)
        self._samples: list[float] = []
        self._total_stft_frames = 0
        self._levels: list[list[_TileBuf]] = []
        self._total_tiles = 0

    @classmethod
    def new(cls, config: SpectrogramConfig) -> SpectrogramCache:
        """Construct an empty ``SpectrogramCache``."""
        return cls(config)

    @classmethod
    def from_samples(
        cls, config: SpectrogramConfig, samples: Sequence[float]
    ) -> SpectrogramCache:
        """Construct a ``SpectrogramCache`` from a mono sample sequence."""
        return cls.from_samples_with_budget(
            config, samples, WorkBudget.default_max()
        )

    @classmethod
    def from_samples_with_budget(
        cls,
        config: SpectrogramConfig,
        samples: Sequence[float],
        budget: WorkBudget,
    ) -> SpectrogramCache:
        """Construct a ``SpectrogramCache`` charging ``budget``."""
        resolved = resolve_work_budget(budget)
        cache = cls(config)
        cache.push_chunk_with_budget(samples, resolved)
        return cache

    @classmethod
    def from_pcm_audio(
        cls, config: SpectrogramConfig, pcm: object, channel: int
    ) -> SpectrogramCache:
        """Construct a ``SpectrogramCache`` from one channel of PCM16 audio."""
        return cls.from_pcm_audio_with_budget(
            config, pcm, channel, WorkBudget.default_max()
        )

    @classmethod
    def from_pcm_audio_with_budget(
        cls,
        config: SpectrogramConfig,
        pcm: object,
        channel: int,
        budget: WorkBudget,
    ) -> SpectrogramCache:
        """Construct a ``SpectrogramCache`` from PCM16 charging ``budget``."""
        resolved = resolve_work_budget(budget)
        cache = cls(config)
        ch_count, pcm_sr, samples = _extract_pcm_fields(pcm)
        if abs(pcm_sr - float(config.sample_rate_hz)) > INTEGER_TOLERANCE:
            raise PeaksError.invalid_parameter(
                "sample_rate_hz",
                (
                    f"PCM sample rate {pcm_sr} Hz does not match "
                    f"SpectrogramConfig sample_rate_hz "
                    f"{config.sample_rate_hz} Hz"
                ),
            )
        ch_idx = validate_int_no_bool("channel", channel)
        if ch_idx < 0 or ch_idx >= ch_count:
            raise PeaksError.out_of_bounds(
                "channel index exceeds PCM channel count"
            )
        n_samples = len(samples)
        if n_samples == 0:
            return cache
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
                len(cache._samples), chunk_frames
            ).frames
            old_stft = cache._total_stft_frames
            new_stft = _compute_total_stft_frames(
                next_total, config.n_fft, config.hop_length
            )
            tiles_x_per_level, _ = _compute_tile_layout(
                next_total,
                new_stft,
                cache._freq_bins,
                config.tile_frames,
                cache._tiles_y,
            )
            est = _estimate_stft_and_tile_work(
                chunk_frames,
                old_stft,
                new_stft,
                new_stft,
                config.n_fft,
                cache._freq_bins,
                len(tiles_x_per_level),
            )
            resolved.check_available(est + chunk_frames)

            ch_buf: list[float] = []
            for f in range(chunk_frames):
                resolved.charge(1)
                ch_buf.append(
                    _pcm16_to_f32(samples[(offset + f) * ch_count + ch_idx])
                )
            cache.push_chunk_with_budget(ch_buf, resolved)
            offset += chunk_frames
        return cache

    def config(self) -> SpectrogramConfig:
        """Return active ``SpectrogramConfig``."""
        return self._config

    def freq_bins(self) -> int:
        """Return number of frequency bins (``n_fft // 2 + 1``)."""
        return self._freq_bins

    def total_source_frames(self) -> int:
        """Return total source audio frames stored."""
        return len(self._samples)

    def total_stft_frames(self) -> int:
        """Return total strict-mode STFT frames currently cached."""
        return self._total_stft_frames

    def num_levels(self) -> int:
        """Return number of active LOD levels (``<= MAX_LEVELS``)."""
        return len(self._levels)

    def total_tiles(self) -> int:
        """Return total cached tiles across all LOD levels."""
        return self._total_tiles

    def level_tiles(self, level: int) -> tuple[SpectrogramTile, ...]:
        """Return read-only tuple of cached tiles at ``level``."""
        lvl = validate_int_no_bool("level", level)
        if lvl < 0 or lvl >= len(self._levels):
            raise PeaksError.out_of_bounds(
                "spectrogram LOD level out of bounds"
            )
        return tuple(tb.to_public() for tb in self._levels[lvl])

    def clone(self) -> SpectrogramCache:
        """Return an independent deep copy of this cache."""
        copy_cache = SpectrogramCache(self._config)
        copy_cache._samples = list(self._samples)
        copy_cache._total_stft_frames = self._total_stft_frames
        copy_cache._levels = [
            [tb.clone() for tb in lvl] for lvl in self._levels
        ]
        copy_cache._total_tiles = self._total_tiles
        return copy_cache

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, SpectrogramCache):
            return NotImplemented
        return (
            self._config == other._config
            and self._freq_bins == other._freq_bins
            and self._tiles_y == other._tiles_y
            and self._samples == other._samples
            and self._total_stft_frames == other._total_stft_frames
            and self._total_tiles == other._total_tiles
            and self._levels == other._levels
        )

    def push_chunk(self, samples: Sequence[float]) -> None:
        """Append a chunk of f32 audio samples."""
        self.push_chunk_with_budget(samples, WorkBudget.default_max())

    def push_chunk_f64(self, samples: Sequence[float]) -> None:
        """Append a chunk of f64 audio samples."""
        self.push_chunk_f64_with_budget(samples, WorkBudget.default_max())

    def push_chunk_with_budget(
        self, samples: Sequence[float], budget: WorkBudget
    ) -> None:
        """Append a chunk charging ``budget`` upfront and per inner loop."""
        self._push_chunk_impl(samples, budget, canonicalize_sample_f32)

    def push_chunk_f64_with_budget(
        self, samples: Sequence[float], budget: WorkBudget
    ) -> None:
        """Append an f64 chunk charging ``budget`` upfront and per loop."""
        self._push_chunk_impl(samples, budget, canonicalize_sample_f64_to_f32)

    def _push_chunk_impl(
        self,
        samples: Sequence[float],
        budget: WorkBudget,
        canon_fn: Callable[[str, object], float],
    ) -> None:
        resolved = resolve_work_budget(budget)
        seq = validate_sequence_bounds(
            samples, "MAX_CHUNK_FRAMES", MAX_CHUNK_FRAMES
        )
        n_new = len(seq)
        next_total = validate_chunk_bounds_u64(
            len(self._samples), n_new
        ).frames
        old_stft = self._total_stft_frames
        new_stft = _compute_total_stft_frames(
            next_total, self._config.n_fft, self._config.hop_length
        )
        tiles_x_per_level, total_tiles = _compute_tile_layout(
            next_total,
            new_stft,
            self._freq_bins,
            self._config.tile_frames,
            self._tiles_y,
        )
        total_work = _estimate_stft_and_tile_work(
            n_new,
            old_stft,
            new_stft,
            new_stft,
            self._config.n_fft,
            self._freq_bins,
            len(tiles_x_per_level),
        )
        resolved.check_available(total_work)

        clean = [0.0] * n_new
        for idx in range(n_new):
            resolved.charge(1)
            clean[idx] = canon_fn("sample", seq[idx])
        self._apply_push_clean(
            clean, old_stft, new_stft, tiles_x_per_level, total_tiles, resolved
        )

    def update_dirty_range(
        self, start_frame: int, samples: Sequence[float]
    ) -> None:
        """Incrementally recompute touched STFT frames and LOD tiles."""
        self.update_dirty_range_with_budget(
            start_frame, samples, WorkBudget.default_max()
        )

    def update_dirty_range_f64(
        self, start_frame: int, samples: Sequence[float]
    ) -> None:
        """Incrementally recompute touched frames/tiles with f64 samples."""
        self.update_dirty_range_f64_with_budget(
            start_frame, samples, WorkBudget.default_max()
        )

    def update_dirty_range_with_budget(
        self,
        start_frame: int,
        samples: Sequence[float],
        budget: WorkBudget,
    ) -> None:
        """Incrementally recompute dirty STFT frames/tiles charging ``budget``."""
        self._update_dirty_impl(
            start_frame, samples, budget, canonicalize_sample_f32
        )

    def update_dirty_range_f64_with_budget(
        self,
        start_frame: int,
        samples: Sequence[float],
        budget: WorkBudget,
    ) -> None:
        """Incrementally recompute dirty frames/tiles with f64 & ``budget``."""
        self._update_dirty_impl(
            start_frame, samples, budget, canonicalize_sample_f64_to_f32
        )

    def _update_dirty_impl(
        self,
        start_frame: int,
        samples: Sequence[float],
        budget: WorkBudget,
        canon_fn: Callable[[str, object], float],
    ) -> None:
        resolved = resolve_work_budget(budget)
        s_frame = validate_u64("start_frame", start_frame)
        seq = validate_sequence_bounds(
            samples, "MAX_CHUNK_FRAMES", MAX_CHUNK_FRAMES
        )
        n_dirty = len(seq)
        end_frame = self._validate_dirty_range(s_frame, n_dirty)
        first_stft, last_stft = dirty_stft_frame_bounds_u64(
            s_frame,
            end_frame,
            self._config.n_fft,
            self._config.hop_length,
            self._total_stft_frames,
        )
        total_work = _estimate_stft_and_tile_work(
            n_dirty,
            first_stft,
            last_stft,
            self._total_stft_frames,
            self._config.n_fft,
            self._freq_bins,
            len(self._levels),
        )
        resolved.check_available(total_work)

        clean = [0.0] * n_dirty
        for idx in range(n_dirty):
            resolved.charge(1)
            clean[idx] = canon_fn("sample", seq[idx])
        self._apply_dirty_clean(
            s_frame, end_frame, first_stft, last_stft, clean, resolved
        )

    def query_tiles(
        self,
        start_frame: int,
        end_frame: int,
        low_bin: int,
        high_bin: int,
        max_width: int,
        max_height: int,
    ) -> SpectrogramQueryResult:
        """Query 2D spectrogram LOD tiles and a downsampled summary grid."""
        return self.query_tiles_with_budget(
            start_frame,
            end_frame,
            low_bin,
            high_bin,
            max_width,
            max_height,
            WorkBudget.default_max(),
        )

    def query_tiles_with_budget(
        self,
        start_frame: int,
        end_frame: int,
        low_bin: int,
        high_bin: int,
        max_width: int,
        max_height: int,
        budget: WorkBudget,
    ) -> SpectrogramQueryResult:
        """Query 2D spectrogram LOD tiles charging ``budget``."""
        resolved = resolve_work_budget(budget)
        mw = validate_int_no_bool("max_width", max_width)
        mh = validate_int_no_bool("max_height", max_height)
        lb = validate_int_no_bool("low_bin", low_bin)
        hb = validate_int_no_bool("high_bin", high_bin)

        if mw < 0:
            raise PeaksError.invalid_parameter(
                "max_width", "max_width must be >= 1"
            )
        if mh < 0:
            raise PeaksError.invalid_parameter(
                "max_height", "max_height must be >= 1"
            )
        if mw == 0 or mh == 0:
            raise PeaksError.zero_division(
                "query_tiles (max_width or max_height == 0)"
            )
        if mw > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", mw, MAX_QUERY_BINS
            )
        if mh > MAX_QUERY_BINS:
            raise PeaksError.limit_exceeded(
                "MAX_QUERY_BINS", mh, MAX_QUERY_BINS
            )
        if lb < 0 or lb >= hb:
            raise PeaksError.invalid_parameter(
                "low_bin", "low_bin must satisfy 0 <= low_bin < high_bin"
            )
        if hb > self._freq_bins:
            raise PeaksError.out_of_bounds("high_bin exceeds freq_bins")

        s, e = validate_frame_range_u64(
            start_frame, end_frame, len(self._samples)
        )
        resolved.check_available(1)

        if self._total_stft_frames == 0 or not self._levels:
            resolved.charge(1)
            return SpectrogramQueryResult(
                start_frame=s,
                end_frame=e,
                low_bin=lb,
                high_bin=hb,
                mip_level=0,
                stride=1,
                width=0,
                height=0,
                tiles=(),
                summary=(),
            )

        stft_start, stft_end = dirty_stft_frame_bounds_u64(
            s,
            e,
            self._config.n_fft,
            self._config.hop_length,
            self._total_stft_frames,
        )
        if stft_start >= stft_end:
            resolved.charge(1)
            return SpectrogramQueryResult(
                start_frame=s,
                end_frame=e,
                low_bin=lb,
                high_bin=hb,
                mip_level=0,
                stride=1,
                width=0,
                height=0,
                tiles=(),
                summary=(),
            )

        stft_span = stft_end - stft_start
        target_stride = max(1, stft_span // mw)
        mip = select_mip_level_u64(target_stride, len(self._levels))
        level = mip.level
        stride = mip.stride

        grid_frames_l = _ceil_div(self._total_stft_frames, stride)
        col_start = min(stft_start // stride, grid_frames_l - 1)
        col_end = min((stft_end - 1) // stride + 1, grid_frames_l)
        col_span = col_end - col_start
        bin_span = hb - lb

        out_w = min(col_span, mw)
        out_h = min(bin_span, mh)

        tx_lo = col_start // self._config.tile_frames
        tx_hi = _ceil_div(col_end, self._config.tile_frames)
        ty_lo = lb // self._config.tile_bins
        ty_hi = _ceil_div(hb, self._config.tile_bins)

        validate_tile_budget_u64(tx_hi - tx_lo, ty_hi - ty_lo, 0)

        level_slice = self._levels[level]
        cloned_tile_cells = 0
        for tx in range(tx_lo, tx_hi):
            for ty in range(ty_lo, ty_hi):
                cloned_tile_cells += len(
                    level_slice[tx * self._tiles_y + ty].cells
                )

        summary_count = out_w * out_h
        checked_alloc_count(
            cloned_tile_cells + summary_count,
            SPECTROGRAM_CELL_BYTES,
            "spectrogram query output",
        )
        reduction_cells = col_span * bin_span
        min_work = cloned_tile_cells + summary_count + reduction_cells
        resolved.check_available(min_work)

        tiles: list[SpectrogramTile] = []
        for tx in range(tx_lo, tx_hi):
            for ty in range(ty_lo, ty_hi):
                tb = level_slice[tx * self._tiles_y + ty]
                resolved.charge(len(tb.cells))
                tiles.append(tb.to_public())

        summary: list[SpectrogramCell] = []
        for ox in range(out_w):
            c0 = col_start + (ox * col_span) // out_w
            c1 = max(c0 + 1, col_start + ((ox + 1) * col_span) // out_w)
            for oy in range(out_h):
                resolved.charge(1)
                b0 = lb + (oy * bin_span) // out_h
                b1 = max(b0 + 1, lb + ((oy + 1) * bin_span) // out_h)
                summary.append(
                    _reduce_level_region(
                        level_slice,
                        level,
                        self._total_stft_frames,
                        self._tiles_y,
                        self._config.tile_frames,
                        self._config.tile_bins,
                        c0,
                        c1,
                        b0,
                        b1,
                        self._config.db_floor,
                        resolved,
                    )
                )

        return SpectrogramQueryResult(
            start_frame=s,
            end_frame=e,
            low_bin=lb,
            high_bin=hb,
            mip_level=level,
            stride=stride,
            width=out_w,
            height=out_h,
            tiles=tuple(tiles),
            summary=tuple(summary),
        )

    def _validate_dirty_range(self, start_frame: int, length: int) -> int:
        if length == 0:
            raise PeaksError.invalid_parameter(
                "samples", "dirty range length must be >= 1"
            )
        if length > MAX_CHUNK_FRAMES:
            raise PeaksError.limit_exceeded(
                "MAX_CHUNK_FRAMES", length, MAX_CHUNK_FRAMES
            )
        end_frame = start_frame + length
        if end_frame > (1 << 64) - 1:
            raise PeaksError.arithmetic_overflow("dirty range end")
        validate_frame_range_u64(start_frame, end_frame, len(self._samples))
        return end_frame

    def _apply_push_clean(
        self,
        clean: list[float],
        old_stft: int,
        new_stft: int,
        tiles_x_per_level: list[int],
        total_tiles: int,
        budget: WorkBudget,
    ) -> None:
        if new_stft - old_stft == 0:
            self._samples.extend(clean)
            self._total_stft_frames = new_stft
            self._total_tiles = total_tiles
            return

        existing_samples = self._samples
        existing_len = len(existing_samples)

        def _read_virtual(idx: int) -> float:
            if idx < existing_len:
                return existing_samples[idx]
            return clean[idx - existing_len]

        new_l0_cells = _compute_stft_cells_for_range(
            self._config, old_stft, new_stft, _read_virtual, budget
        )
        staged = _stage_dirty_tile_patches(
            self._levels,
            tiles_x_per_level,
            self._tiles_y,
            self._config.tile_frames,
            self._config.tile_bins,
            new_stft,
            self._freq_bins,
            self._config.db_floor,
            old_stft,
            new_stft,
            new_l0_cells,
            budget,
        )

        self._samples.extend(clean)
        self._total_stft_frames = new_stft
        _commit_staged_tile_patches(
            self._levels,
            staged,
            self._tiles_y,
            self._config.tile_frames,
            self._config.tile_bins,
            self._freq_bins,
            self._config.db_floor,
        )
        self._total_tiles = total_tiles

    def _apply_dirty_clean(
        self,
        start_frame: int,
        end_frame: int,
        first_stft: int,
        last_stft: int,
        clean: list[float],
        budget: WorkBudget,
    ) -> None:
        dirty_stft_count = max(0, last_stft - first_stft)
        if dirty_stft_count == 0 or not self._levels:
            self._samples[start_frame : start_frame + len(clean)] = clean
            return

        existing_samples = self._samples

        def _read_virtual(idx: int) -> float:
            if start_frame <= idx < end_frame:
                return clean[idx - start_frame]
            return existing_samples[idx]

        dirty_l0_cells = _compute_stft_cells_for_range(
            self._config, first_stft, last_stft, _read_virtual, budget
        )
        existing_tx_per_level = [
            len(lvl) // max(1, self._tiles_y) for lvl in self._levels
        ]
        staged = _stage_dirty_tile_patches(
            self._levels,
            existing_tx_per_level,
            self._tiles_y,
            self._config.tile_frames,
            self._config.tile_bins,
            self._total_stft_frames,
            self._freq_bins,
            self._config.db_floor,
            first_stft,
            last_stft,
            dirty_l0_cells,
            budget,
        )

        self._samples[start_frame : start_frame + len(clean)] = clean
        _commit_staged_tile_patches(
            self._levels,
            staged,
            self._tiles_y,
            self._config.tile_frames,
            self._config.tile_bins,
            self._freq_bins,
            self._config.db_floor,
        )
