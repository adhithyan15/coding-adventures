"""Zero-CVE hostile-input test suite for audio-waveform-peaks (AUD07)."""

from __future__ import annotations

import math
from dataclasses import dataclass

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_waveform_peaks import (
    MAX_ALLOC_BYTES,
    MAX_CHANNELS,
    MAX_CHUNK_FRAMES,
    MAX_LEVELS,
    MAX_QUERY_BINS,
    MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_AMPLITUDE_F32,
    MAX_SOURCE_FRAMES,
    MAX_TILES,
    MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
    SUBNORMAL_THRESHOLD_F32,
    U64_MAX,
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
    canonicalize_sample_f32,
    canonicalize_sample_f64_to_f32,
    checked_alloc_count,
    compute_bucket_span_u64,
    dirty_stft_frame_bounds_u64,
    flush_ftz_f32,
    resolve_work_budget,
    rfft_scalar,
    select_mip_level_u64,
    stft,
    validate_chunk_bounds_u64,
    validate_frame_range_u64,
    validate_tile_budget_u64,
    validate_u64,
    validate_work_budget_u64,
)
from audio_waveform_peaks._fft import DSP_STFT_MAX_FFT_LEN
from audio_waveform_peaks.waveform import _check_cumulative_pyramid_alloc


@dataclass(frozen=True)
class _MockPcmFormat:
    sample_rate_hz: float
    channel_count: int


@dataclass(frozen=True)
class _MockPcmBuffer:
    pcm_format: _MockPcmFormat
    samples: tuple[int, ...]


def test_hostile_cwe20_non_finite_amplitude_subnormal_and_neg_zero() -> None:
    for bad_f32 in (
        math.nan,
        math.inf,
        -math.inf,
        MAX_SAMPLE_AMPLITUDE_F32 + 1.0,
        -(MAX_SAMPLE_AMPLITUDE_F32 + 1.0),
        True,
        False,
        "1.0",
        None,
    ):
        with raises(PeaksError) as ei:
            canonicalize_sample_f32("s", bad_f32)
        assert ei.value is not None
        assert ei.value.kind == "InvalidParameter"

    for bad_f64 in (
        math.nan,
        math.inf,
        -math.inf,
        MAX_SAMPLE_AMPLITUDE + 0.5,
        -(MAX_SAMPLE_AMPLITUDE + 0.5),
        True,
        "0.5",
    ):
        with raises(PeaksError) as ei:
            canonicalize_sample_f64_to_f32("s", bad_f64)
        assert ei.value is not None
        assert ei.value.kind == "InvalidParameter"

    # Subnormals and -0.0 canonicalize to +0.0.
    for tiny in (-0.0, 1.0e-31, -1.0e-31, 1.0e-40, -1.0e-40):
        c = canonicalize_sample_f32("s", tiny)
        assert c == 0.0
        assert math.copysign(1.0, c) > 0.0
    assert (
        canonicalize_sample_f32("s", SUBNORMAL_THRESHOLD_F32)
        == SUBNORMAL_THRESHOLD_F32
    )
    assert canonicalize_sample_f64_to_f32("s", -1.0e-31) == 0.0
    c_neg0 = canonicalize_sample_f64_to_f32("s", -0.0)
    assert c_neg0 == 0.0 and math.copysign(1.0, c_neg0) > 0.0
    assert (
        canonicalize_sample_f64_to_f32("s", SUBNORMAL_THRESHOLD)
        == SUBNORMAL_THRESHOLD_F32
    )
    with raises(PeaksError):
        flush_ftz_f32(1.0e39)

    for bad_sr in (0, 1, 7_999, 384_001, (1 << 32) - 1, True):
        with raises(PeaksError):
            WaveformPyramid(1, bad_sr)  # type: ignore[arg-type]
        with raises(PeaksError):
            SpectrogramConfig(sample_rate_hz=bad_sr)  # type: ignore[arg-type]

    for bad_ch in (0, -1, True):
        with raises(PeaksError):
            WaveformPyramid(bad_ch, 48_000)  # type: ignore[arg-type]
    with raises(PeaksError):
        SpectrogramConfig(n_fft=1)
    with raises(PeaksError):
        SpectrogramConfig(db_floor=math.nan)
    with raises(PeaksError):
        SpectrogramConfig(db_floor=-201.0)
    with raises(PeaksError):
        SpectrogramConfig(db_floor=0.0)


def test_hostile_cwe369_zero_division_rejected() -> None:
    pyr = WaveformPyramid.from_samples(48_000, [[0.1] * 64])
    with raises(PeaksError) as ei:
        pyr.query_peaks(0, 0, 64, 0)
    assert ei.value is not None and ei.value.kind == "ZeroDivision"

    for fn_call in (
        lambda: select_mip_level_u64(0, MAX_LEVELS),
        lambda: compute_bucket_span_u64(0, 100, 0, 0),
        lambda: validate_tile_budget_u64(0, 4, 0),
        lambda: validate_tile_budget_u64(4, 0, 0),
        lambda: dirty_stft_frame_bounds_u64(0, 64, 0, 32, 10),
        lambda: dirty_stft_frame_bounds_u64(0, 64, 64, 0, 10),
        lambda: SpectrogramConfig(n_fft=0),
        lambda: SpectrogramConfig(hop_length=0),
        lambda: SpectrogramConfig(tile_frames=0),
        lambda: SpectrogramConfig(tile_bins=0),
        lambda: build_window(WindowType.HANN, 0),
        lambda: stft([0.1] * 16, 0, 4, WindowType.HANN),
        lambda: stft([0.1] * 16, 4, 0, WindowType.HANN),
    ):
        with raises(PeaksError) as ei2:
            fn_call()
        assert ei2.value is not None and ei2.value.kind == "ZeroDivision"

    cache = SpectrogramCache.from_samples(
        SpectrogramConfig.default(), [0.2] * 512
    )
    with raises(PeaksError) as ei3:
        cache.query_tiles(0, 512, 0, cache.freq_bins(), 0, 16)
    assert ei3.value is not None and ei3.value.kind == "ZeroDivision"
    with raises(PeaksError) as ei4:
        cache.query_tiles(0, 512, 0, cache.freq_bins(), 16, 0)
    assert ei4.value is not None and ei4.value.kind == "ZeroDivision"


def test_hostile_cwe190_cwe789_overflow_and_alloc_caps() -> None:
    for fn_call in (
        lambda: validate_chunk_bounds_u64(U64_MAX, 1),
        lambda: validate_tile_budget_u64(U64_MAX, 2, 0),
        lambda: validate_tile_budget_u64(100, 100, U64_MAX - 10),
        lambda: checked_alloc_count(U64_MAX, 16, "overflow"),
    ):
        with raises(PeaksError) as ei:
            fn_call()
        assert ei.value is not None and ei.value.kind == "ArithmeticOverflow"

    with raises(PeaksError) as ei_alloc:
        checked_alloc_count(MAX_ALLOC_BYTES + 1, 1, "too big")
    assert (
        ei_alloc.value is not None
        and ei_alloc.value.kind == "LimitExceeded"
        and ei_alloc.value.limit == "MAX_ALLOC_BYTES"
    )

    pyr = WaveformPyramid.from_samples(48_000, [[0.5] * 16])
    with raises(PeaksError) as ei_pyr:
        pyr.update_dirty_range(U64_MAX - 4, [[0.1] * 8])
    assert (
        ei_pyr.value is not None
        and ei_pyr.value.kind == "ArithmeticOverflow"
    )

    spec = SpectrogramCache.from_samples(
        SpectrogramConfig.default(), [0.1] * 512
    )
    with raises(PeaksError) as ei_spec:
        spec.update_dirty_range(U64_MAX - 4, [0.1] * 8)
    assert (
        ei_spec.value is not None
        and ei_spec.value.kind == "ArithmeticOverflow"
    )


def test_hostile_sequence_types_and_dataclass_post_init() -> None:
    # Upfront rejection of str/bytes/bytearray/memoryview/non-sequences
    pyr = WaveformPyramid(1, 48_000)
    spec = SpectrogramCache(SpectrogramConfig.default())
    for bad_seq in (
        "1234",
        b"1234",
        bytearray(b"1234"),
        memoryview(b"1234"),
        123,
        True,
        {1, 2},
    ):
        with raises(PeaksError):
            pyr.push_chunk([bad_seq])  # type: ignore[list-item]
        with raises(PeaksError):
            pyr.push_chunk(bad_seq)  # type: ignore[arg-type]
        with raises(PeaksError):
            spec.push_chunk(bad_seq)  # type: ignore[arg-type]
        with raises(PeaksError):
            rfft_scalar(bad_seq)  # type: ignore[arg-type]
        with raises(PeaksError):
            stft(bad_seq, 4, 2, WindowType.HANN)  # type: ignore[arg-type]

    # __post_init__ validation on ALL public dataclasses
    with raises(PeaksError):
        FrameTotal(True)  # type: ignore[arg-type]
    with raises(PeaksError):
        FrameTotal(MAX_SOURCE_FRAMES + 1)
    with raises(PeaksError):
        MipChoice(MAX_LEVELS, 1 << MAX_LEVELS)
    with raises(PeaksError):
        MipChoice(2, 5)
    with raises(PeaksError):
        TileCount(MAX_TILES + 1)
    with raises(PeaksError):
        BudgetRemaining(MAX_WORK_BUDGET + 1)
    with raises(PeaksError):
        WaveformPeak(0.5, -0.5, 0.1)
    with raises(PeaksError):
        WaveformPeak(math.nan, 0.5, 0.1)
    with raises(PeaksError):
        WaveformPeak(0.0, 0.5, True)  # type: ignore[arg-type]
    with raises(PeaksError):
        PeakQueryResult(-1, 0, 10, 0, 1, (WaveformPeak(0.0, 0.0, 0.0),))
    with raises(PeaksError):
        PeakQueryResult(0, 0, 10, 1, 1, (WaveformPeak(0.0, 0.0, 0.0),))
    with raises(PeaksError):
        PeakQueryResult(0, 0, 10, 0, 1, ("bad",))  # type: ignore[arg-type]

    good_cell = SpectrogramCell(0.0, 1.0, 0.5, -10.0)
    with raises(PeaksError):
        SpectrogramCell(-0.1, 1.0, 0.5, -10.0)
    with raises(PeaksError):
        SpectrogramCell(1.0, 0.5, 0.5, -10.0)
    with raises(PeaksError):
        SpectrogramCell(0.0, 1.0, 0.5, -250.0)
    with raises(PeaksError):
        SpectrogramCell(0.0, math.inf, 0.5, -10.0)
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 2, 0, 0, 1, 1, (good_cell,))
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, (good_cell, good_cell))
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, ("bad",))  # type: ignore[arg-type]
    good_tile = SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, (good_cell,))
    with raises(PeaksError):
        SpectrogramQueryResult(0, 10, 2, 2, 0, 1, 1, 1, (good_tile,), (good_cell,))
    with raises(PeaksError):
        SpectrogramQueryResult(0, 10, 0, 1, 0, 1, 1, 1, (good_tile,), ())
    with raises(PeaksError):
        SpectrogramQueryResult(
            0, 10, 0, 1, 0, 1, 1, 1, ("bad",), (good_cell,)  # type: ignore[arg-type]
        )


def test_hostile_cwe400_cwe407_resource_caps_and_work_budget() -> None:
    with raises(PeaksError) as ei:
        WaveformPyramid(MAX_CHANNELS + 1, 48_000)
    assert ei.value is not None and ei.value.limit == "MAX_CHANNELS"

    with raises(PeaksError) as ei2:
        select_mip_level_u64(1, MAX_LEVELS + 1)
    assert ei2.value is not None and ei2.value.limit == "MAX_LEVELS"

    with raises(PeaksError) as ei3:
        validate_frame_range_u64(0, 1, MAX_SOURCE_FRAMES + 1)
    assert ei3.value is not None and ei3.value.limit == "MAX_SOURCE_FRAMES"

    with raises(PeaksError) as ei4:
        validate_chunk_bounds_u64(0, MAX_CHUNK_FRAMES + 1)
    assert ei4.value is not None and ei4.value.limit == "MAX_CHUNK_FRAMES"

    with raises(PeaksError) as ei5:
        validate_chunk_bounds_u64(MAX_SOURCE_FRAMES, 1)
    assert ei5.value is not None and ei5.value.limit == "MAX_SOURCE_FRAMES"

    with raises(PeaksError) as ei6:
        validate_tile_budget_u64(256, 257, 0)
    assert ei6.value is not None and ei6.value.limit == "MAX_TILES"

    with raises(PeaksError) as ei7:
        WorkBudget(MAX_WORK_BUDGET + 1)
    assert ei7.value is not None and ei7.value.limit == "MAX_WORK_BUDGET"

    with raises(PeaksError):
        WorkBudget(-1)
    with raises(PeaksError):
        WorkBudget(True)
    with raises(PeaksError):
        resolve_work_budget("not a budget")  # type: ignore[arg-type]

    with raises(PeaksError) as ei8:
        validate_work_budget_u64(10, 11)
    assert ei8.value is not None and ei8.value.kind == "WorkBudgetExhausted"

    pyr = WaveformPyramid.from_samples(48_000, [[0.1] * 64])
    with raises(PeaksError) as ei9:
        pyr.query_peaks(0, 0, 64, MAX_QUERY_BINS + 1)
    assert ei9.value is not None and ei9.value.limit == "MAX_QUERY_BINS"

    # Spectrogram tile cap enforcement before allocation:
    tight_tile_cfg = SpectrogramConfig.new(
        48_000, 16_384, 1024, WindowType.HANN, 1, 1, -120.0
    )
    tile_cache = SpectrogramCache.new(tight_tile_cfg)
    long_sig = [0.1] * (16_384 + 7 * 1024)
    snap_tiles = tile_cache.clone()
    with raises(PeaksError) as ei10:
        tile_cache.push_chunk(long_sig)
    assert ei10.value is not None and ei10.value.limit == "MAX_TILES"
    assert tile_cache == snap_tiles

    # WorkBudget exhaustion zeroes _remaining on BOTH check_available and charge
    wb_chk = WorkBudget(10)
    with raises(PeaksError) as ei_chk:
        wb_chk.check_available(11)
    assert ei_chk.value is not None and ei_chk.value.kind == "WorkBudgetExhausted"
    assert wb_chk.remaining() == 0

    wb_chg = WorkBudget(10)
    wb_chg.charge(4)
    assert wb_chg.remaining() == 6
    with raises(PeaksError) as ei_chg:
        wb_chg.charge(7)
    assert ei_chg.value is not None and ei_chg.value.kind == "WorkBudgetExhausted"
    assert wb_chg.remaining() == 0
    assert wb_chg.spent() == 10


def test_hostile_atomic_rollback_and_non_rollback_work_budget() -> None:
    pyr = WaveformPyramid.from_samples(48_000, [[0.1] * 64, [0.2] * 64])
    pyr_snap = pyr.clone()

    bad_ch1 = [0.3] * 16
    bad_ch1[15] = math.nan
    with raises(PeaksError):
        pyr.push_chunk([[0.3] * 16, bad_ch1])
    assert pyr == pyr_snap

    with raises(PeaksError):
        pyr.push_chunk([[0.1] * 16])
    with raises(PeaksError):
        pyr.push_chunk([[0.1] * 16, [0.1] * 15])
    with raises(PeaksError):
        pyr.update_dirty_range(0, [[0.1] * 8, [MAX_SAMPLE_AMPLITUDE_F32 * 2.0] * 8])
    with raises(PeaksError):
        pyr.update_dirty_range(60, [[0.1] * 8, [0.1] * 8])
    with raises(PeaksError):
        pyr.update_dirty_range(0, [[], []])
    tight = WorkBudget(5)
    with raises(PeaksError):
        pyr.update_dirty_range_with_budget(
            0, [[0.1] * 16, [0.1] * 16], tight
        )
    assert tight.remaining() == 0
    assert pyr == pyr_snap

    cfg = SpectrogramConfig.default()
    spec = SpectrogramCache.from_samples(cfg, [0.2] * 512)
    spec_snap = spec.clone()
    bad_sig = [0.1] * 128
    bad_sig[127] = math.inf
    with raises(PeaksError):
        spec.push_chunk(bad_sig)
    with raises(PeaksError):
        spec.update_dirty_range(64, bad_sig)
    with raises(PeaksError):
        spec.update_dirty_range(400, [0.1] * 200)
    with raises(PeaksError):
        spec.push_chunk([])
    with raises(PeaksError):
        spec.update_dirty_range(0, [])
    assert spec == spec_snap

    # Bluestein non-power-of-two upfront budget exhaustion
    bluestein_cfg = SpectrogramConfig.new(
        48_000, 16_383, 1, WindowType.HANN, 64, 64, -120.0
    )
    b_sig = [0.1] * (16_383 + 255)
    default_b = WorkBudget.default_max()
    with raises(PeaksError) as ei_b:
        SpectrogramCache.from_samples_with_budget(bluestein_cfg, b_sig, default_b)
    assert ei_b.value is not None and ei_b.value.kind == "WorkBudgetExhausted"
    assert default_b.remaining() == 0

    # query_tiles_with_budget charges cloned tile cell counts
    q_cfg = SpectrogramConfig.new(
        48_000, 256, 32, WindowType.HANN, 128, 129, -120.0
    )
    q_cache = SpectrogramCache.from_samples(q_cfg, [0.2] * 4096)
    tiny_q = WorkBudget(100)
    with raises(PeaksError) as ei_q:
        q_cache.query_tiles_with_budget(
            0, 4096, 0, q_cache.freq_bins(), 128, 129, tiny_q
        )
    assert ei_q.value is not None and ei_q.value.kind == "WorkBudgetExhausted"
    assert tiny_q.remaining() == 0

    # Spent work is NOT rolled back when mutating call fails mid-way
    spec2 = SpectrogramCache.from_samples(
        SpectrogramConfig.new(48_000, 64, 32, WindowType.HANN, 8, 16, -120.0),
        [0.3] * 512,
    )
    spec2_snap = spec2.clone()
    bad_patch = [0.1] * 64
    bad_patch[63] = math.nan
    tracked = WorkBudget(100_000)
    with raises(PeaksError):
        spec2.update_dirty_range_with_budget(64, bad_patch, tracked)
    assert spec2 == spec2_snap
    assert tracked.spent() == 64


def test_hostile_cumulative_alloc_weighted_rms_and_pcm_checks() -> None:
    # Cumulative MAX_ALLOC_BYTES enforcement across 20 pyramid levels
    _check_cumulative_pyramid_alloc(MAX_CHANNELS, 750_000)
    with raises(PeaksError) as ei_mem:
        _check_cumulative_pyramid_alloc(MAX_CHANNELS, 1_500_000)
    assert (
        ei_mem.value is not None
        and ei_mem.value.kind == "LimitExceeded"
        and ei_mem.value.limit == "MAX_ALLOC_BYTES"
    )

    # Single-tile MAX_ALLOC_BYTES enforcement in SpectrogramConfig
    with raises(PeaksError) as ei_tile_mem:
        SpectrogramConfig(
            tile_frames=MAX_CHUNK_FRAMES, tile_bins=MAX_QUERY_BINS
        )
    assert (
        ei_tile_mem.value is not None
        and ei_tile_mem.value.kind == "LimitExceeded"
        and ei_tile_mem.value.limit == "MAX_ALLOC_BYTES"
    )

    # Weighted spectrogram RMS across unequal LOD tail blocks
    cfg = SpectrogramConfig.new(
        48_000, 4, 4, WindowType.RECTANGULAR, 64, 4, -120.0
    )
    sig = [0.0] * (513 * 4)
    for idx in range(512 * 4, 513 * 4):
        sig[idx] = 16.0
    cache = SpectrogramCache.from_samples(cfg, sig)
    top_lvl = cache.num_levels() - 1
    top_cell = cache.level_tiles(top_lvl)[0].cell(0, 0)
    assert top_cell is not None
    expected_rms = math.sqrt((64.0 * 64.0) / 513.0)
    assert abs(top_cell.mag_rms - expected_rms) < 1e-6
    q = cache.query_tiles(0, len(sig), 0, 1, 1, 1)
    assert abs(q.summary[0].mag_rms - expected_rms) < 1e-6

    # PCM sample-rate mismatch and invalid PCM objects rejected
    pcm_8k = _MockPcmBuffer(_MockPcmFormat(8_000.0, 1), (1000,) * 256)
    cfg_384k = SpectrogramConfig.new(
        384_000, 64, 32, WindowType.HANN, 8, 16, -120.0
    )
    with raises(PeaksError) as ei_sr:
        SpectrogramCache.from_pcm_audio(cfg_384k, pcm_8k, 0)
    assert (
        ei_sr.value is not None
        and ei_sr.value.kind == "InvalidParameter"
        and ei_sr.value.field == "sample_rate_hz"
    )
    with raises(PeaksError):
        WaveformPyramid.from_pcm_audio("bad")
    with raises(PeaksError):
        WaveformPyramid.from_pcm_audio(
            _MockPcmBuffer(_MockPcmFormat(48_000.0, 2), (1, 2, 3))
        )
    with raises(PeaksError):
        WaveformPyramid.from_pcm_audio(
            _MockPcmBuffer(_MockPcmFormat(48_000.0, 1), (40_000,))
        )


def test_hostile_large_tile_frames_dirty_update_avoids_tile_clone() -> None:
    # Single huge tile: repeated 1-sample dirty updates and pushes stay O(dirty_cols)
    cfg = SpectrogramConfig.new(
        48_000, 2, 1, WindowType.RECTANGULAR, MAX_CHUNK_FRAMES, 2, -120.0
    )
    init_sig = [0.1] * 20_000
    cache = SpectrogramCache.from_samples(cfg, init_sig)
    budget = WorkBudget.default_max()

    for _ in range(10):
        cache.update_dirty_range_with_budget(10_000, [0.2], budget)
    spent_dirty = budget.spent()
    assert 0 < spent_dirty < 5_000

    for _ in range(10):
        cache.push_chunk_with_budget([0.3], budget)
    assert cache.total_source_frames() == 20_010
    assert cache.total_stft_frames() == 20_009


def test_hostile_fft_config_tile_budget_and_pcm_edge_cases() -> None:
    # _fft error branches
    with raises(PeaksError):
        build_window("bad", 4)  # type: ignore[arg-type]
    with raises(PeaksError):
        build_window(WindowType.HANN, DSP_STFT_MAX_FFT_LEN + 1)
    with raises(PeaksError):
        rfft_scalar([])
    with raises(PeaksError):
        rfft_scalar(["x"])  # type: ignore[list-item]
    with raises(PeaksError):
        rfft_scalar([math.nan])
    with raises(PeaksError):
        rfft_scalar([1e308, 1e308])
    with raises(PeaksError):
        rfft_scalar([1e308, 1.0, 1.0])
    with raises(PeaksError):
        stft([1.0] * 8, 4, 2, "bad")  # type: ignore[arg-type]
    with raises(PeaksError):
        stft([], 4, 2, WindowType.HANN)
    with raises(PeaksError):
        stft([1.0] * 8, DSP_STFT_MAX_FFT_LEN + 1, 2, WindowType.HANN)
    with raises(PeaksError):
        stft([1.0] * 2, 4, 2, WindowType.HANN)
    with raises(PeaksError):
        stft([1.0, "x", 2.0, 3.0], 4, 2, WindowType.HANN)  # type: ignore[list-item]
    with raises(PeaksError):
        stft([1.0, math.nan, 2.0, 3.0], 4, 2, WindowType.HANN)
    with raises(PeaksError):
        stft([1e308, 1e308], 2, 1, WindowType.RECTANGULAR)
    with raises(PeaksError):
        stft([1e308, 1e308, 1.0, 1.0], 4, 1, WindowType.RECTANGULAR)
    with raises(PeaksError):
        stft([1e308, 1e308, 1.0], 3, 1, WindowType.RECTANGULAR)

    # error.py & budget.py edge branches
    with raises(PeaksError):
        validate_u64("x", U64_MAX + 1)
    with raises(PeaksError):
        canonicalize_sample_f32("s", 10**400)
    wb = WorkBudget(10)
    with raises(PeaksError):
        wb.check_available(-1)
    with raises(PeaksError):
        wb.charge(-1)

    # SpectrogramConfig, SpectrogramCell, SpectrogramTile, SpectrogramQueryResult
    for bad_cfg in (
        lambda: SpectrogramConfig(n_fft=MAX_QUERY_BINS + 1),
        lambda: SpectrogramConfig(hop_length=-1),
        lambda: SpectrogramConfig(hop_length=MAX_CHUNK_FRAMES + 1),
        lambda: SpectrogramConfig(tile_frames=-1),
        lambda: SpectrogramConfig(tile_frames=MAX_CHUNK_FRAMES + 1),
        lambda: SpectrogramConfig(tile_bins=-1),
        lambda: SpectrogramConfig(tile_bins=MAX_QUERY_BINS + 1),
        lambda: SpectrogramConfig(window="bad"),  # type: ignore[arg-type]
        lambda: SpectrogramCache("bad"),  # type: ignore[arg-type]
    ):
        with raises(PeaksError):
            bad_cfg()

    cell = SpectrogramCell(0.0, 1.0, 0.5, -10.0)
    with raises(PeaksError):
        SpectrogramTile(MAX_LEVELS, 0, 0, 1, 0, 0, 1, 1, (cell,))
    with raises(PeaksError):
        SpectrogramTile(0, MAX_TILES, 0, 1, 0, 0, 1, 1, (cell,))
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 1, 0, MAX_QUERY_BINS + 1, 1, 1, (cell,))
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 1, 0, 0, 0, 1, ())
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 1, 0, 0, MAX_CHUNK_FRAMES + 1, 1, (cell,))
    with raises(PeaksError):
        SpectrogramTile(0, 0, 0, 1, 0, 0, 1, MAX_QUERY_BINS + 1, (cell,))

    tile = SpectrogramTile(0, 0, 0, 1, 0, 0, 1, 1, (cell,))
    for bad_sqr in (
        lambda: SpectrogramQueryResult(
            0, 10, 0, MAX_QUERY_BINS + 1, 0, 1, 1, 1, (tile,), (cell,)
        ),
        lambda: SpectrogramQueryResult(
            0, 10, 0, 1, MAX_LEVELS, 1, 1, 1, (tile,), (cell,)
        ),
        lambda: SpectrogramQueryResult(
            0, 10, 0, 1, 0, 2, 1, 1, (tile,), (cell,)
        ),
        lambda: SpectrogramQueryResult(
            0, 10, 0, 1, 0, 1, MAX_QUERY_BINS + 1, 1, (tile,), (cell,)
        ),
        lambda: SpectrogramQueryResult(
            0, 10, 0, 1, 0, 1, 1, MAX_QUERY_BINS + 1, (tile,), (cell,)
        ),
        lambda: SpectrogramQueryResult(
            0, 10, 0, 1, 0, 1, 1, 1, (tile,), ("bad",)  # type: ignore[arg-type]
        ),
    ):
        with raises(PeaksError):
            bad_sqr()

    # WaveformPyramid & SpectrogramCache bounds & PCM edge errors
    pyr = WaveformPyramid.from_samples(48_000, [[0.1] * 32])
    with raises(PeaksError):
        pyr.level_peaks(1, 0)
    with raises(PeaksError):
        pyr.level_peaks(0, MAX_LEVELS)
    with raises(PeaksError):
        pyr.query_peaks(0, 0, 32, -1)
    with raises(PeaksError):
        WaveformPeak(0.0, 0.5, -0.1)
    with raises(PeaksError):
        PeakQueryResult(
            0,
            0,
            10,
            MAX_LEVELS,
            1 << MAX_LEVELS,
            (WaveformPeak(0.0, 0.0, 0.0),),
        )

    spec = SpectrogramCache.from_samples(SpectrogramConfig.default(), [0.1] * 512)
    with raises(PeaksError):
        spec.level_tiles(-1)
    with raises(PeaksError):
        spec.level_tiles(99)
    with raises(PeaksError):
        spec.query_tiles(0, 512, 0, spec.freq_bins(), -1, 8)
    with raises(PeaksError):
        spec.query_tiles(0, 512, 0, spec.freq_bins(), 8, -1)
    with raises(PeaksError):
        spec.query_tiles(0, 512, -1, spec.freq_bins(), 8, 8)
    with raises(PeaksError):
        spec.query_tiles(0, 512, 0, spec.freq_bins() + 1, 8, 8)
    with raises(PeaksError):
        spec.query_tiles(0, 512, 0, spec.freq_bins(), MAX_QUERY_BINS + 1, 8)
    with raises(PeaksError):
        spec.query_tiles(0, 512, 0, spec.freq_bins(), 8, MAX_QUERY_BINS + 1)

    pcm_2ch = _MockPcmBuffer(_MockPcmFormat(48_000.0, 2), (100, -100, 200, -200))
    with raises(PeaksError):
        SpectrogramCache.from_pcm_audio(SpectrogramConfig.default(), pcm_2ch, 2)
    pcm_odd = _MockPcmBuffer(_MockPcmFormat(48_000.0, 2), (100, -100, 200))
    with raises(PeaksError):
        SpectrogramCache.from_pcm_audio(SpectrogramConfig.default(), pcm_odd, 0)
    pcm_bad_sr = _MockPcmBuffer(_MockPcmFormat(-1.0, 1), (100,))
    with raises(PeaksError):
        WaveformPyramid.from_pcm_audio(pcm_bad_sr)


def test_hostile_round1_f1_f2_huge_int_overflow_and_pcm16_budget_charging() -> None:
    from audio_waveform_peaks import WindowType, rfft_scalar, stft

    # F1: huge int (10**400) overflowing float() raises PeaksError (never OverflowError)
    with raises(PeaksError):
        rfft_scalar([10**400, 0.0])  # type: ignore[list-item]
    with raises(PeaksError):
        stft([10**400, 0.0, 0.0, 0.0], 4, 2, WindowType.HANN)  # type: ignore[list-item]
    pcm_huge_sr = _MockPcmBuffer(_MockPcmFormat(10**400, 1), (100,))
    with raises(PeaksError):
        WaveformPyramid.from_pcm_audio(pcm_huge_sr)
    with raises(PeaksError):
        SpectrogramCache.from_pcm_audio(
            SpectrogramConfig.default(), pcm_huge_sr, 0
        )

    # F2: O(N) PCM16 conversion scan charges WorkBudget per sample on late failure
    late_bad_samples = [0] * 5_000 + ["bad"]
    pcm_late_bad = _MockPcmBuffer(
        _MockPcmFormat(48_000.0, 1), late_bad_samples
    )
    wb_pyr = WorkBudget(20_000)
    with raises(PeaksError):
        WaveformPyramid.from_pcm_audio_with_budget(pcm_late_bad, wb_pyr)
    assert wb_pyr.spent() > 0

    wb_spec = WorkBudget(500_000)
    with raises(PeaksError):
        SpectrogramCache.from_pcm_audio_with_budget(
            SpectrogramConfig.default(), pcm_late_bad, 0, wb_spec
        )
    assert wb_spec.spent() > 0


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests with ``suite``."""
    register_module_tests(suite, "hostile", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
