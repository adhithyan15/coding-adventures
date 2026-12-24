"""Deterministic SplitMix64 property-based tests & Warrant oracle (AUD07)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from coding_adventures_test_bootstrap.prng import SplitMix64

from audio_waveform_peaks import (
    MAX_CHUNK_FRAMES,
    MAX_LEVELS,
    MAX_QUERY_BINS,
    MAX_SOURCE_FRAMES,
    MAX_TILES,
    MAX_WORK_BUDGET,
    U64_MAX,
    PeaksError,
    SpectrogramCache,
    SpectrogramConfig,
    WaveformPyramid,
    WindowType,
    WorkBudget,
    compute_bucket_span_u64,
    dirty_stft_frame_bounds_u64,
    select_mip_level_u64,
    validate_chunk_bounds_u64,
    validate_frame_range_u64,
    validate_tile_budget_u64,
    validate_work_budget_u64,
)


def _rand_bounded(rng: SplitMix64, upper: int) -> int:
    threshold = ((1 << 64) - upper) % upper
    while True:
        x = rng.next_u64()
        if x >= threshold:
            return x % upper


def _rand_sample_f32(rng: SplitMix64) -> float:
    bits = float(rng.next_u64() & 0x00FF_FFFF) / float(0x0100_0000)
    raw = (bits * 2.0 - 1.0) * 100.0
    if abs(raw) < 1.0e-30:
        return 0.0
    return raw


def _brute_force_span(
    samples: list[float], start: int, end: int
) -> tuple[float, float, float]:
    seg = samples[start:end]
    min_v = min(seg)
    max_v = max(seg)
    sum_sq = sum(s * s for s in seg)
    rms = math.sqrt(sum_sq / float(len(seg)))
    if rms == 0.0 or abs(rms) < 1.0e-30:
        rms = 0.0
    return min_v, max_v, rms


def test_pbt_waveform_pyramid_matches_brute_force_all_levels_and_queries() -> (
    None
):
    rng = SplitMix64(0x4155_4430_375F_5042)

    for _trial in range(32):
        channels = _rand_bounded(rng, 4) + 1
        pyr = WaveformPyramid(channels, 48_000)
        ref_buf: list[list[float]] = [[] for _ in range(channels)]

        num_pushes = _rand_bounded(rng, 6) + 2
        for _ in range(num_pushes):
            chunk_len = _rand_bounded(rng, 300) + 1
            chunk: list[list[float]] = []
            for ch in range(channels):
                ch_vals = [_rand_sample_f32(rng) for _ in range(chunk_len)]
                chunk.append(ch_vals)
                ref_buf[ch].extend(ch_vals)
            pyr.push_chunk(chunk)

        total = len(ref_buf[0])
        for _ in range(6):
            start = _rand_bounded(rng, total)
            max_len = max(1, min(120, total - start))
            length = _rand_bounded(rng, max_len) + 1
            patch: list[list[float]] = []
            for ch in range(channels):
                p_vals = [_rand_sample_f32(rng) for _ in range(length)]
                patch.append(p_vals)
                ref_buf[ch][start : start + length] = p_vals
            pyr.update_dirty_range(start, patch)

        for ch in range(channels):
            ch_ref = ref_buf[ch]
            for lvl in range(MAX_LEVELS):
                stride = 1 << lvl
                peaks = pyr.level_peaks(ch, lvl)
                expected_blocks = (total + stride - 1) // stride
                assert len(peaks) == expected_blocks
                for b, peak in enumerate(peaks):
                    b_start = b * stride
                    b_end = min(b_start + stride, total)
                    emin, emax, erms = _brute_force_span(ch_ref, b_start, b_end)
                    assert peak.min == emin
                    assert peak.max == emax
                    assert peak.min <= peak.max
                    assert peak.rms >= 0.0 and math.copysign(1.0, peak.rms) > 0
                    assert abs(peak.rms - erms) <= 1e-6 * max(erms, 1.0)

        for _ in range(24):
            ch = _rand_bounded(rng, channels)
            a = _rand_bounded(rng, total)
            b = _rand_bounded(rng, total)
            if a < b:
                s, e = a, b
            elif a > b:
                s, e = b, a
            elif a < total:
                s, e = a, a + 1
            else:
                s, e = a - 1, a
            span = e - s
            num_buckets = _rand_bounded(rng, 128) + 1
            res = pyr.query_peaks(ch, s, e, num_buckets)
            assert len(res.peaks) == num_buckets
            bucket_frames = max(1, span // num_buckets)
            assert res.stride <= bucket_frames
            if res.mip_level + 1 < MAX_LEVELS:
                assert (1 << (res.mip_level + 1)) > bucket_frames

            for idx, peak in enumerate(res.peaks):
                bs, be = compute_bucket_span_u64(s, e, num_buckets, idx)
                emin, emax, erms = _brute_force_span(ref_buf[ch], bs, be)
                assert peak.min == emin
                assert peak.max == emax
                assert peak.min <= peak.max
                assert peak.rms >= 0.0 and math.copysign(1.0, peak.rms) > 0
                assert abs(peak.rms - erms) <= 1e-6 * max(erms, 1.0)


def test_pbt_spectrogram_incremental_matches_fresh_and_dirty_work() -> None:
    rng = SplitMix64(0x5350_4543_5F50_4254)

    for trial in range(12):
        n_fft = (64, 128)[trial % 2]
        hop = n_fft // 2
        cfg = SpectrogramConfig.new(
            48_000, n_fft, hop, WindowType.HANN, 4, 16, -120.0
        )
        cache = SpectrogramCache.new(cfg)
        ref_sig: list[float] = []

        for _ in range(4):
            chunk_len = _rand_bounded(rng, 512) + 64
            chunk = [_rand_sample_f32(rng) for _ in range(chunk_len)]
            ref_sig.extend(chunk)
            cache.push_chunk(chunk)

        for _ in range(4):
            total = len(ref_sig)
            start = _rand_bounded(rng, total)
            max_len = max(1, min(128, total - start))
            length = _rand_bounded(rng, max_len) + 1
            patch = [_rand_sample_f32(rng) for _ in range(length)]
            ref_sig[start : start + length] = patch

            budget = WorkBudget.default_max()
            cache.update_dirty_range_with_budget(start, patch, budget)
            assert budget.spent() >= length

        fresh = SpectrogramCache.from_samples(cfg, ref_sig)
        assert cache.num_levels() == fresh.num_levels()
        for lvl in range(cache.num_levels()):
            assert cache.level_tiles(lvl) == fresh.level_tiles(lvl)

        l0_tiles = cache.level_tiles(0)
        total_stft = cache.total_stft_frames()
        tiles_y = (cache.freq_bins() + 15) // 16

        for lvl in range(cache.num_levels()):
            stride = 1 << lvl
            for tile in cache.level_tiles(lvl):
                for lc in range(tile.width):
                    abs_col = tile.tile_x * 4 + lc
                    c_start = abs_col * stride
                    c_end = min(c_start + stride, total_stft)
                    cnt = float(c_end - c_start)
                    for lr in range(tile.height):
                        bin_idx = tile.bin_offset + lr
                        cell = tile.cell(lc, lr)
                        assert cell is not None
                        emin = math.inf
                        emax = -math.inf
                        sum_sq = 0.0
                        for c in range(c_start, c_end):
                            tx = c // 4
                            lc0 = c % 4
                            ty = bin_idx // 16
                            lb0 = bin_idx % 16
                            base = l0_tiles[tx * tiles_y + ty].cell(lc0, lb0)
                            assert base is not None
                            emin = min(emin, base.mag_min)
                            emax = max(emax, base.mag_max)
                            sum_sq += base.mag_rms * base.mag_rms
                        erms = math.sqrt(sum_sq / cnt)
                        assert cell.mag_min == emin
                        assert cell.mag_max == emax
                        assert abs(cell.mag_rms - erms) <= 1e-6 * max(erms, 1.0)

        q = cache.query_tiles(0, len(ref_sig), 0, cache.freq_bins(), 16, 16)
        for cell in q.summary:
            assert cell.mag_min <= cell.mag_max
            assert cell.mag_rms >= 0.0
            assert cell.db_max >= cfg.db_floor


def test_pbt_warrant_u64_ops_match_oracle() -> None:
    rng = SplitMix64(0x5741_5252_414E_5437)
    edges = (
        0,
        1,
        2,
        19,
        20,
        21,
        64,
        1024,
        MAX_QUERY_BINS,
        MAX_QUERY_BINS + 1,
        MAX_TILES,
        MAX_TILES + 1,
        MAX_CHUNK_FRAMES,
        MAX_CHUNK_FRAMES + 1,
        MAX_SOURCE_FRAMES,
        MAX_SOURCE_FRAMES + 1,
        U64_MAX - 1,
        U64_MAX,
    )

    for i in range(4096):
        if i < 256:
            a = edges[i % len(edges)]
            b = edges[(i // len(edges)) % len(edges)]
        else:
            a = rng.next_u64() % (MAX_SOURCE_FRAMES + 100)
            b = rng.next_u64() % (MAX_SOURCE_FRAMES + 100)
        c = rng.next_u64() % (MAX_SOURCE_FRAMES + 100)

        # 1. validate_frame_range_u64
        try:
            res_range = validate_frame_range_u64(a, b, c)
            assert c <= MAX_SOURCE_FRAMES and a < b <= c
            assert res_range == (a, b)
        except PeaksError as exc:
            if c > MAX_SOURCE_FRAMES:
                assert exc.kind == "LimitExceeded"
            elif a >= b:
                assert exc.kind == "InvalidParameter"
            else:
                assert b > c and exc.kind == "OutOfBounds"

        # 2. validate_chunk_bounds_u64
        try:
            res_chunk = validate_chunk_bounds_u64(a, b)
            assert 1 <= b <= MAX_CHUNK_FRAMES and a + b <= MAX_SOURCE_FRAMES
            assert res_chunk.frames == a + b
        except PeaksError as exc:
            if b == 0:
                assert exc.kind == "InvalidParameter"
            elif b > MAX_CHUNK_FRAMES:
                assert exc.kind == "LimitExceeded"
            elif a + b > U64_MAX:
                assert exc.kind == "ArithmeticOverflow"
            else:
                assert a + b > MAX_SOURCE_FRAMES and exc.kind == "LimitExceeded"

        # 3. select_mip_level_u64
        ml = rng.next_u64() % 24
        try:
            mc = select_mip_level_u64(a, ml)
            assert a > 0 and 1 <= ml <= MAX_LEVELS
            assert mc.level < ml
            assert mc.stride == (1 << mc.level)
            assert mc.stride <= a
            if mc.level + 1 < ml:
                assert (1 << (mc.level + 1)) > a
        except PeaksError as exc:
            if a == 0:
                assert exc.kind == "ZeroDivision"
            elif ml == 0:
                assert exc.kind == "InvalidParameter"
            else:
                assert ml > MAX_LEVELS and exc.kind == "LimitExceeded"

        # 4. validate_tile_budget_u64
        try:
            tc = validate_tile_budget_u64(a, b, c)
            assert a > 0 and b > 0 and (a * b + c) <= MAX_TILES
            assert tc.tiles == a * b + c
        except PeaksError as exc:
            if a == 0 or b == 0:
                assert exc.kind == "ZeroDivision"
            elif a * b > U64_MAX or a * b + c > U64_MAX:
                assert exc.kind == "ArithmeticOverflow"
            else:
                assert (a * b + c) > MAX_TILES and exc.kind == "LimitExceeded"

        # 5. validate_work_budget_u64
        try:
            br = validate_work_budget_u64(a, b)
            assert a <= MAX_WORK_BUDGET and b <= a
            assert br.remaining == a - b
        except PeaksError as exc:
            if a > MAX_WORK_BUDGET:
                assert exc.kind == "LimitExceeded"
            else:
                assert b > a and exc.kind == "WorkBudgetExhausted"

        # 6. dirty_stft_frame_bounds_u64
        nf = rng.next_u64() % 512
        hop = rng.next_u64() % 512
        try:
            f0, f1 = dirty_stft_frame_bounds_u64(a, b, nf, hop, c)
            assert nf > 0 and hop > 0
            assert b <= MAX_SOURCE_FRAMES and c <= MAX_SOURCE_FRAMES and a < b
            assert 0 <= f0 <= f1 <= c
        except PeaksError as exc:
            if nf == 0 or hop == 0:
                assert exc.kind == "ZeroDivision"
            elif b > MAX_SOURCE_FRAMES or c > MAX_SOURCE_FRAMES:
                assert exc.kind == "LimitExceeded"
            else:
                assert a >= b and exc.kind == "InvalidParameter"

        # 7. compute_bucket_span_u64
        nb = rng.next_u64() % (MAX_QUERY_BINS + 10)
        idx = rng.next_u64() % (max(1, nb) + 4)
        try:
            bs, be = compute_bucket_span_u64(a, b, nb, idx)
            assert 1 <= nb <= MAX_QUERY_BINS and b <= MAX_SOURCE_FRAMES
            assert a < b and idx < nb
            span = b - a
            exp_bs = a + (idx * span) // nb
            exp_be = (
                exp_bs + 1
                if span < nb
                else a + ((idx + 1) * span) // nb
            )
            assert (bs, be) == (exp_bs, exp_be)
            assert a <= bs < be <= b
        except PeaksError as exc:
            if nb == 0:
                assert exc.kind == "ZeroDivision"
            elif nb > MAX_QUERY_BINS or b > MAX_SOURCE_FRAMES:
                assert exc.kind == "LimitExceeded"
            elif a >= b:
                assert exc.kind == "InvalidParameter"
            else:
                assert idx >= nb and exc.kind == "OutOfBounds"


def register_tests(suite: Suite) -> None:
    """Register all PBT tests with ``suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
