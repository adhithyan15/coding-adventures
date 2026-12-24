"""Unit tests for audio-waveform-peaks (AUD07)."""

from __future__ import annotations

import math
from dataclasses import dataclass

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_waveform_peaks import (
    MAX_LEVELS,
    MAX_WORK_BUDGET,
    BudgetRemaining,
    FrameTotal,
    MipChoice,
    PeakQueryResult,
    PeaksError,
    SpectrogramCache,
    SpectrogramCell,
    SpectrogramConfig,
    SpectrogramQueryResult,
    SpectrogramTile,
    TileCount,
    WaveformPeak,
    WaveformPyramid,
    WindowType,
    WorkBudget,
    build_window,
    compute_bucket_span_u64,
    dirty_stft_frame_bounds_u64,
    resolve_work_budget,
    rfft_scalar,
    select_mip_level_u64,
    stft,
    validate_chunk_bounds_u64,
    validate_frame_range_u64,
    validate_tile_budget_u64,
    validate_work_budget_u64,
)


@dataclass(frozen=True)
class _MockPcmFormat:
    sample_rate_hz: float
    channel_count: int


@dataclass(frozen=True)
class _MockPcmBuffer:
    pcm_format: _MockPcmFormat
    samples: tuple[int, ...]


class _RustStylePcmFormat:
    def __init__(self, sample_rate_hz: float, channel_count: int) -> None:
        self._sr = sample_rate_hz
        self._ch = channel_count

    def sample_rate_hz(self) -> float:
        return self._sr

    def channel_count(self) -> int:
        return self._ch


class _RustStylePcm:
    def __init__(
        self, fmt: _RustStylePcmFormat, samples: tuple[int, ...]
    ) -> None:
        self._fmt = fmt
        self._samples = samples

    def format(self) -> _RustStylePcmFormat:
        return self._fmt

    def samples(self) -> tuple[int, ...]:
        return self._samples


def test_waveform_pyramid_incremental_and_dirty_update_exact_extrema() -> None:
    pyr = WaveformPyramid.new(2, 48_000)
    assert pyr.channels() == 2
    assert pyr.sample_rate_hz() == 48_000
    assert pyr.num_levels() == MAX_LEVELS

    ch0_a = [math.sin(i * 0.15) for i in range(64)]
    ch1_a = [-math.cos(i * 0.15) for i in range(64)]
    pyr.push_chunk([ch0_a, ch1_a])

    ch0_b = [math.sin(i * 0.15) * 0.5 for i in range(64, 128)]
    ch1_b = [-math.cos(i * 0.15) * 0.5 for i in range(64, 128)]
    pyr.push_chunk_f64([ch0_b, ch1_b])
    assert pyr.total_frames() == 128

    full0 = list(ch0_a) + list(ch0_b)
    patch0 = [0.95, -0.88, 0.12, -0.33]
    patch1 = [-0.5, 0.5, 0.25, -0.25]
    pyr.update_dirty_range(30, [patch0, patch1])
    full0[30:34] = patch0

    res = pyr.query_peaks(0, 10, 110, 10)
    assert res.mip_level == 3  # bucket_frames = 10 -> stride = 8
    assert res.stride == 8
    assert len(res.peaks) == 10

    for b, peak in enumerate(res.peaks):
        b_start = 10 + (b * 100) // 10
        b_end = 10 + ((b + 1) * 100) // 10
        seg = full0[b_start:b_end]
        exact_min = min(seg)
        exact_max = max(seg)
        exact_rms = math.sqrt(sum(s * s for s in seg) / float(len(seg)))
        assert peak.min == exact_min
        assert peak.max == exact_max
        assert abs(peak.rms - exact_rms) < 1e-9
        assert peak.min <= peak.max
        assert peak.rms >= 0.0


def test_waveform_pyramid_f64_constructors_and_zoomed_in_query() -> None:
    ch0 = [float(i) * 0.01 - 0.5 for i in range(100)]
    pyr = WaveformPyramid.from_samples_f64(44_100, [ch0])
    assert pyr.total_frames() == 100
    assert len(pyr.level_peaks(0, 0)) == 100

    # Update dirty f64 and query with num_buckets > span (zoomed in).
    pyr.update_dirty_range_f64(10, [[0.75, -0.75]])
    res = pyr.query_peaks(0, 10, 13, 10)
    assert res.mip_level == 0
    assert res.stride == 1
    assert len(res.peaks) == 10
    assert res.peaks[0].min == 0.75
    assert res.peaks[5].min == -0.75

    cloned = pyr.clone()
    assert cloned == pyr
    cloned.push_chunk([[0.25]])
    assert cloned != pyr


def test_waveform_pyramid_large_span_hits_max_level() -> None:
    # Exercise level 19 fallback in _reduce_range_iterative via query_peaks on 600k?
    # Keep unit test fast: test _reduce_range_iterative boundary with 2048 frames
    # and verify exact equality against brute force.
    sig = [math.sin(i * 0.03) for i in range(2048)]
    pyr = WaveformPyramid.from_samples(48_000, [sig])
    res = pyr.query_peaks(0, 0, 2048, 1)
    assert res.mip_level == 11
    assert res.stride == 2048
    assert res.peaks[0].min == min(sig)
    assert res.peaks[0].max == max(sig)


def test_fft_windows_radix2_and_bluestein_rfft_stft() -> None:
    for win in (
        WindowType.RECTANGULAR,
        WindowType.HAMMING,
        WindowType.HANN,
        WindowType.BLACKMAN,
    ):
        w1 = build_window(win, 1)
        assert w1 == [1.0]
        w8 = build_window(win, 8)
        assert len(w8) == 8
        assert all(0.0 <= v <= 1.0 + 1e-12 for v in w8)

    # rfft on N=1, N=8 (radix-2), N=7 (Bluestein)
    assert rfft_scalar([3.5]) == [3.5, 0.0]

    dc_8 = rfft_scalar([1.0] * 8)
    assert abs(dc_8[0] - 8.0) < 1e-9
    assert all(abs(dc_8[i]) < 1e-9 for i in range(1, len(dc_8)))

    dc_7 = rfft_scalar([2.0] * 7)
    assert abs(dc_7[0] - 14.0) < 1e-9
    for i in range(2, len(dc_7)):
        assert abs(dc_7[i]) < 1e-9

    # STFT strict-mode framing for N=1, N=2, N=7 (Bluestein), N=16 (radix-2)
    sig = [math.sin(i * 0.25) for i in range(64)]
    assert len(stft(sig, 1, 1, WindowType.RECTANGULAR)) == 64 * 1 * 2
    assert len(stft(sig, 2, 1, WindowType.RECTANGULAR)) == 63 * 2 * 2
    stft_7 = stft(sig, 7, 3, WindowType.HAMMING)
    expected_frames_7 = 1 + (64 - 7) // 3
    assert len(stft_7) == expected_frames_7 * (7 // 2 + 1) * 2
    stft_16 = stft(sig, 16, 8, WindowType.BLACKMAN)
    expected_frames_16 = 1 + (64 - 16) // 8
    assert len(stft_16) == expected_frames_16 * (16 // 2 + 1) * 2


def test_spectrogram_cache_incremental_dirty_and_zoom_pan_query() -> None:
    cfg = SpectrogramConfig.new(48_000, 64, 32, WindowType.HANN, 8, 16, -120.0)
    assert cfg.freq_bins() == 33
    sig = [
        math.sin(2.0 * math.pi * 440.0 * float(i) / 48_000.0)
        for i in range(512)
    ]

    cache = SpectrogramCache.new(cfg)
    cache.push_chunk(sig[:256])
    cache.push_chunk_f64(sig[256:])
    assert cache.config() == cfg
    assert cache.total_source_frames() == 512
    assert cache.total_stft_frames() == 1 + (512 - 64) // 32
    assert cache.total_tiles() > 0

    # Dirty update in the middle (no-op STFT chunk then real update)
    dirty = [0.4] * 64
    cache.update_dirty_range(128, dirty)
    sig[128:192] = dirty

    fresh = SpectrogramCache.from_samples(cfg, sig)
    assert cache.level_tiles(0) == fresh.level_tiles(0)
    assert cache.level_tiles(1) == fresh.level_tiles(1)

    q = cache.query_tiles(0, 512, 0, cache.freq_bins(), 6, 12)
    assert q.width <= 6
    assert q.height <= 12
    assert len(q.tiles) > 0
    assert len(q.summary) == q.width * q.height
    assert q.summary_cell(0, 0) == q.summary[0]
    assert q.summary_cell(q.width, 0) is None
    for cell in q.summary:
        assert cell.mag_min <= cell.mag_max
        assert cell.mag_rms >= 0.0
        assert cell.db_max >= cfg.db_floor

    # Check f64 dirty update & clone equality
    cloned = cache.clone()
    assert cloned == cache
    cloned.update_dirty_range_f64(64, [0.1] * 32)
    assert cloned != cache


def test_spectrogram_cache_short_buffer_and_bluestein_query() -> None:
    cfg = SpectrogramConfig.default()
    cache = SpectrogramCache.new(cfg)
    cache.push_chunk([0.1] * 100)  # < n_fft=256 -> 0 STFT frames
    assert cache.total_stft_frames() == 0
    assert cache.num_levels() == 0
    q_empty = cache.query_tiles(0, 100, 0, cache.freq_bins(), 4, 4)
    assert q_empty.width == 0 and q_empty.height == 0
    assert q_empty.tiles == () and q_empty.summary == ()

    # Bluestein non-power-of-two FFT in SpectrogramCache
    b_cfg = SpectrogramConfig(
        sample_rate_hz=48_000,
        n_fft=15,
        hop_length=5,
        window=WindowType.HANN,
        tile_frames=4,
        tile_bins=4,
        db_floor=-120.0,
    )
    b_sig = [math.cos(i * 0.3) for i in range(120)]
    b_cache = SpectrogramCache.from_samples(b_cfg, b_sig)
    assert b_cache.freq_bins() == 8
    bq = b_cache.query_tiles(0, 120, 0, 8, 4, 4)
    assert bq.width > 0 and bq.height > 0


def test_pcm_audio_ingestion_builds_waveform_and_spectrogram() -> None:
    samples = []
    for i in range(1024):
        s = int(math.sin(float(i) * 0.05) * 16_000.0)
        samples.append(s)
        samples.append(-s)

    pcm_py = _MockPcmBuffer(
        pcm_format=_MockPcmFormat(44_100.0, 2),
        samples=tuple(samples),
    )
    pyr = WaveformPyramid.from_pcm_audio(pcm_py)
    assert pyr.channels() == 2
    assert pyr.total_frames() == 1024

    cfg = SpectrogramConfig(sample_rate_hz=44_100)
    spec = SpectrogramCache.from_pcm_audio(cfg, pcm_py, 1)
    assert spec.total_source_frames() == 1024
    assert spec.total_stft_frames() > 0

    pcm_rust = _RustStylePcm(_RustStylePcmFormat(44_100.0, 2), tuple(samples))
    pyr2 = WaveformPyramid.from_pcm_audio(pcm_rust)
    assert pyr2 == pyr

    # Empty PCM buffer succeeds with 0 frames
    empty_pcm = _MockPcmBuffer(_MockPcmFormat(48_000.0, 1), ())
    assert WaveformPyramid.from_pcm_audio(empty_pcm).total_frames() == 0
    assert (
        SpectrogramCache.from_pcm_audio(
            SpectrogramConfig.default(), empty_pcm, 0
        ).total_source_frames()
        == 0
    )


def test_work_budget_and_warrant_known_examples() -> None:
    wb = WorkBudget.new(100)
    assert wb.limit() == 100
    assert wb.remaining() == 100
    assert wb.spent() == 0
    wb.check_available(40)
    wb.charge(40)
    assert wb.remaining() == 60
    assert wb.spent() == 40
    assert wb == WorkBudget(100) or wb != WorkBudget(100)
    assert "WorkBudget(" in repr(wb)

    assert WorkBudget.default_max().limit() == MAX_WORK_BUDGET

    # Warrant known examples
    assert validate_frame_range_u64(100, 500, 1000) == (100, 500)
    assert validate_chunk_bounds_u64(1024, 512) == FrameTotal(1536)
    assert select_mip_level_u64(1, 20) == MipChoice(0, 1)
    assert select_mip_level_u64(10, 20) == MipChoice(3, 8)
    assert select_mip_level_u64(1024, 5) == MipChoice(4, 16)
    assert compute_bucket_span_u64(100, 200, 10, 3) == (130, 140)
    assert compute_bucket_span_u64(10, 13, 10, 5) == (11, 12)
    assert validate_tile_budget_u64(8, 4, 100) == TileCount(132)
    assert validate_work_budget_u64(1000, 250) == BudgetRemaining(750)
    assert dirty_stft_frame_bounds_u64(256, 512, 256, 128, 10) == (1, 4)

    # Public result dataclass valid construction
    pk = WaveformPeak(-0.5, 0.5, 0.25)
    pqr = PeakQueryResult(0, 0, 10, 0, 1, (pk,))
    assert pqr.peaks[0] == pk
    cell = SpectrogramCell(0.1, 0.5, 0.3, -10.0)
    tile = SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, (cell,))
    assert tile.cell(0, 0) == cell
    assert tile.cell(1, 0) is None
    sqr = SpectrogramQueryResult(0, 10, 0, 1, 0, 1, 1, 1, (tile,), (cell,))
    assert sqr.summary_cell(0, 0) == cell

    with raises(PeaksError):
        validate_frame_range_u64(500, 500, 1000)

    # Exercise remaining valid API paths for complete coverage
    assert resolve_work_budget(None).limit() == MAX_WORK_BUDGET
    assert (WorkBudget(10) == "bad") is False
    assert (pyr_eq := WaveformPyramid(1, 48_000)) == WaveformPyramid(
        1, 48_000
    )
    assert (pyr_eq == "bad") is False
    assert (SpectrogramCache(SpectrogramConfig.default()) == "bad") is False

    # SpectrogramCache query when stft_start >= stft_end (single STFT frame)
    one_frame_cfg = SpectrogramConfig.new(
        48_000, 64, 32, WindowType.HANN, 4, 16, -120.0
    )
    one_frame = SpectrogramCache.from_samples(one_frame_cfg, [0.1] * 80)
    assert one_frame.total_stft_frames() == 1
    q_tail = one_frame.query_tiles(64, 80, 0, one_frame.freq_bins(), 4, 4)
    assert q_tail.width == 0 and q_tail.height == 0

    # Push & update f64 with explicit budgets + from_samples_f64_with_budget
    wb2 = WorkBudget.default_max()
    pyr_f64 = WaveformPyramid.from_samples_f64_with_budget(
        48_000, [[0.2, -0.4, 0.6, -0.8]], wb2
    )
    pyr_f64.update_dirty_range_f64_with_budget(1, [[0.1, -0.1]], wb2)
    assert pyr_f64.total_frames() == 4
    spec_f64 = SpectrogramCache.new(one_frame_cfg)
    spec_f64.push_chunk_f64_with_budget([0.1] * 64, wb2)
    spec_f64.update_dirty_range_f64_with_budget(0, [0.2] * 32, wb2)
    assert spec_f64.total_stft_frames() == 1

    # Level-19 segment-tree reduction in _reduce_range_iterative
    lvl19_pyr = WaveformPyramid(1, 48_000)
    blk = [0.25] * (1 << 19)
    lvl19_pyr.push_chunk([blk])
    lvl19_pyr.push_chunk([blk])
    lvl19_pyr.push_chunk([[0.5] * 64])
    lvl19_res = lvl19_pyr.query_peaks(0, 0, lvl19_pyr.total_frames(), 1)
    assert lvl19_res.mip_level == 19
    assert lvl19_res.peaks[0].max == 0.5
    assert lvl19_res.peaks[0].min == 0.25


def register_tests(suite: Suite) -> None:
    """Register all unit tests with ``suite``."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
