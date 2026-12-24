"""Deterministic SplitMix64 property-based tests & Warrant oracles (AUD05)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_mastering_fx import (
    MAX_GRAPHIC_GAIN_DB,
    MAX_IR_SAMPLES,
    MAX_SAMPLE_AMPLITUDE,
    MIN_GRAPHIC_GAIN_DB,
    NUM_GRAPHIC_BANDS,
    SUBNORMAL_THRESHOLD,
    AutoDuck,
    AutoDuckConfig,
    BandCompressorConfig,
    ConvolutionConfig,
    ConvolutionReverb,
    DitherConfig,
    DitherMode,
    DitherProcessor,
    GraphicEq,
    MasteringError,
    MatchEq,
    MidSideImager,
    MidSideImagerConfig,
    MultibandCompressor,
    MultibandConfig,
    SpectralProfile,
    decode_mid_side,
    encode_mid_side,
    measure_true_peak,
    validate_channels,
    validate_convolver_bounds,
    validate_crossovers_hz,
    validate_duck_db_centi,
    validate_graphic_gain_cdb,
    validate_input_frames,
    validate_ms_width_milli,
    validate_multiband_ratio_centi,
    validate_wet_dry_milli,
    validate_work_budget,
)
from audio_mastering_fx._fft import rfft_scalar

_MASK64: int = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT harness."""

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded(self, n: int) -> int:
        threshold = ((-n) & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def _assert_hygienic(v: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert abs(v) <= MAX_SAMPLE_AMPLITUDE
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD
    assert not (v == 0.0 and math.copysign(1.0, v) == -1.0)


def test_pbt_lr4_crossover_flat_allpass_sum_and_pole_stability() -> None:
    rng = SplitMix64(0xA0D5_0001_0002_0003)
    for _ in range(15):
        sr = 32_000.0 + rng.unit() * 160_000.0
        max_hz = 0.44 * sr
        f0 = 30.0 + rng.unit() * 200.0
        f1 = f0 * (2.0 + rng.unit() * 3.0)
        f2 = min(max_hz, f1 * (2.0 + rng.unit() * 3.0))
        if not (f0 < f1 < f2 <= max_hz):
            continue
        bypass = BandCompressorConfig(bypass=True)
        cfg = MultibandConfig(
            crossover_hz=(f0, f1, f2),
            bands=(bypass, bypass, bypass, bypass),
        )
        mb = MultibandCompressor(sr, 1, cfg)
        assert mb.max_crossover_pole_radius() < 1.0

        n = 8_192
        impulse = [0.0] * n
        impulse[0] = 0.5
        mb.process_block([impulse])
        for s in impulse:
            _assert_hygienic(s)

        spec = rfft_scalar(impulse)
        bin_hz = sr / float(n)
        for k in range(2, n // 2 + 1):
            freq = float(k) * bin_hz
            if 30.0 <= freq <= 0.44 * sr:
                mag = math.hypot(spec[2 * k], spec[2 * k + 1])
                assert abs(mag - 0.5) < 5.0e-4


def test_pbt_multiband_compressor_respects_ceiling_and_hygiene() -> None:
    rng = SplitMix64(0xA0D5_1111_2222_3333)
    for _ in range(25):
        sr = 16_000.0 + rng.unit() * 80_000.0
        ch = 1 + rng.bounded(4)
        max_hz = 0.42 * sr
        f0 = 25.0 + rng.unit() * 150.0
        f1 = min(max_hz * 0.5, f0 + 100.0 + rng.unit() * 1_000.0)
        f2 = min(max_hz, f1 + 100.0 + rng.unit() * 3_000.0)
        bands = tuple(
            BandCompressorConfig(
                threshold_db=-48.0 + rng.unit() * 48.0,
                ratio=1.0 + rng.unit() * 19.0,
                attack_ms=0.5 + rng.unit() * 30.0,
                release_ms=5.0 + rng.unit() * 200.0,
                makeup_db=-6.0 + rng.unit() * 18.0,
                knee_db=rng.unit() * 12.0,
                solo=rng.bounded(8) == 0,
                bypass=rng.bounded(4) == 0,
            )
            for _ in range(4)
        )
        ceiling_db = -12.0 + rng.unit() * 12.0
        mb = MultibandCompressor(
            sr,
            ch,
            MultibandConfig(
                crossover_hz=(f0, f1, f2),
                bands=bands,  # type: ignore[arg-type]
                ceiling_db=ceiling_db,
                limiter_lookahead_ms=rng.unit() * 5.0,
                limiter_release_ms=10.0 + rng.unit() * 100.0,
            ),
        )
        frames = 128
        bufs = [[rng.bipolar() * 2.0 for _ in range(frames)] for _ in range(ch)]
        tel = mb.process_block(bufs)
        ceil_lin = mb.ceiling_linear()
        assert tel.output_peak <= ceil_lin + 1.0e-9
        assert measure_true_peak(bufs) <= ceil_lin + 1.0e-9
        for ch_buf in bufs:
            for s in ch_buf:
                _assert_hygienic(s)
                assert abs(s) <= ceil_lin + 1.0e-9


def test_pbt_graphic_eq_and_match_eq_pole_stable_and_bounded() -> None:
    rng = SplitMix64(0xA0D5_2222_3333_4444)
    for _ in range(30):
        sr = 8_000.0 + rng.unit() * 184_000.0
        ch = 1 + rng.bounded(4)
        gains = [
            MIN_GRAPHIC_GAIN_DB
            + rng.unit() * (MAX_GRAPHIC_GAIN_DB - MIN_GRAPHIC_GAIN_DB)
            for _ in range(NUM_GRAPHIC_BANDS)
        ]
        q = 0.5 + rng.unit() * 10.0
        geq = GraphicEq.with_gains_and_q(sr, ch, gains, q)
        for idx in range(NUM_GRAPHIC_BANDS):
            if geq.is_band_in_nyquist(idx):
                r = geq.band_max_pole_radius(idx)
                assert r is not None and r < 1.0
            else:
                assert geq.band_max_pole_radius(idx) is None

        bufs = [[rng.bipolar() for _ in range(64)] for _ in range(ch)]
        geq.process_block(bufs)
        for ch_buf in bufs:
            for s in ch_buf:
                _assert_hygienic(s)

        src = SpectralProfile(
            tuple(-60.0 + rng.unit() * 60.0 for _ in range(NUM_GRAPHIC_BANDS))
        )
        ref_p = SpectralProfile(
            tuple(-60.0 + rng.unit() * 60.0 for _ in range(NUM_GRAPHIC_BANDS))
        )
        curve = MatchEq.compute_match_curve(
            src, ref_p, rng.bounded(8), rng.unit()
        )
        for g in curve:
            _assert_hygienic(g)
            assert MIN_GRAPHIC_GAIN_DB <= g <= MAX_GRAPHIC_GAIN_DB


def test_pbt_mid_side_auto_duck_and_dither_invariants() -> None:
    rng = SplitMix64(0xA0D5_3333_4444_5555)
    for _ in range(40):
        l_in = rng.bipolar() * 100.0
        r_in = rng.bipolar() * 100.0
        m, s = encode_mid_side(l_in, r_in)
        assert abs(m - (l_in + r_in) * 0.5) < 1.0e-12
        assert abs(s - (l_in - r_in) * 0.5) < 1.0e-12
        l_rec, r_rec = decode_mid_side(m, s)
        assert abs(l_rec - l_in) < 1.0e-11
        assert abs(r_rec - r_in) < 1.0e-11

        sr = 16_000.0 + rng.unit() * 80_000.0
        zero_width = MidSideImager(
            sr, MidSideImagerConfig(width=0.0, mono_below_hz=None)
        )
        l_buf = [rng.bipolar() for _ in range(64)]
        r_buf = [rng.bipolar() for _ in range(64)]
        zero_width.process_block([l_buf, r_buf])
        for a, b in zip(l_buf, r_buf, strict=True):
            _assert_hygienic(a)
            assert a == b

        duck_db = rng.unit() * 48.0
        duck = AutoDuck(
            sr,
            2,
            AutoDuckConfig(
                threshold_db=-40.0 + rng.unit() * 30.0,
                duck_db=duck_db,
                attack_ms=0.5 + rng.unit() * 20.0,
                release_ms=5.0 + rng.unit() * 100.0,
                hold_ms=rng.unit() * 20.0,
            ),
        )
        t0 = [rng.bipolar() for _ in range(64)]
        t1 = [rng.bipolar() for _ in range(64)]
        sc = [rng.bipolar() for _ in range(64)]
        tel = duck.process_block([t0, t1], [sc])
        assert -duck_db - 1.0e-12 <= tel.max_attenuation_db <= 0.0
        for val in t0 + t1:
            _assert_hygienic(val)

        dp = DitherProcessor(
            1, DitherConfig(bit_depth=16, mode=DitherMode.NOISE_SHAPED)
        )
        d_buf = [rng.bipolar() * 0.5 for _ in range(64)]
        dp.process_block([d_buf])
        for val in d_buf:
            _assert_hygienic(val)


def test_pbt_convolver_matches_direct_across_random_chunks() -> None:
    rng = SplitMix64(0xA0D5_4444_5555_6666)
    block_sizes = (64, 128, 256, 512)
    for _ in range(25):
        block_size = block_sizes[rng.bounded(len(block_sizes))]
        ir_len = 1 + rng.bounded(140)
        sig_len = 1 + rng.bounded(400)
        ir = [rng.bipolar() * 0.25 for _ in range(ir_len)]
        sig = [rng.bipolar() for _ in range(sig_len)]

        direct = [0.0] * sig_len
        for n in range(sig_len):
            acc = 0.0
            for k in range(ir_len):
                if n >= k:
                    acc += ir[k] * sig[n - k]
            direct[n] = acc

        conv = ConvolutionReverb(
            48_000.0,
            1,
            [ir],
            ConvolutionConfig(
                block_size=block_size, wet_dry=1.0, ir_gain_norm=False
            ),
        )
        actual = list(sig)
        pos = 0
        while pos < sig_len:
            step = min(1 + rng.bounded(120), sig_len - pos)
            chunk = actual[pos : pos + step]
            conv.process_block([chunk])
            actual[pos : pos + step] = chunk
            pos += step

        for a, d in zip(actual, direct, strict=True):
            _assert_hygienic(a)
            assert abs(a - d) < 1.0e-9


def test_convolver_max_ir_samples_960k_and_match_eq_parseval() -> None:
    ir = [0.0] * MAX_IR_SAMPLES
    for i in range(0, MAX_IR_SAMPLES, 64):
        ir[i] = math.exp(-float(i) / 120_000.0) * 0.25
    conv = ConvolutionReverb(
        48_000.0,
        1,
        [ir],
        ConvolutionConfig(block_size=2_048, wet_dry=0.5, ir_gain_norm=True),
    )
    assert conv.ir_len() == MAX_IR_SAMPLES
    assert conv.num_partitions() == 469
    buf = [0.5 * math.sin(2.0 * math.pi * 440.0 * i / 48_000.0) for i in range(4_096)]
    conv.process_block([buf])
    for s in buf:
        _assert_hygienic(s)

    # MatchEq Parseval consistency across clip lengths (8192 vs 1024 vs 256)
    sr = 48_000.0
    sine_8192 = [0.5 * math.sin(2.0 * math.pi * 1_000.0 * i / sr) for i in range(8_192)]
    sine_1024 = [0.5 * math.sin(2.0 * math.pi * 1_000.0 * i / sr) for i in range(1_024)]
    sine_256 = [0.5 * math.sin(2.0 * math.pi * 1_000.0 * i / sr) for i in range(256)]
    p_8192 = MatchEq.measure_profile(sr, [sine_8192])
    p_1024 = MatchEq.measure_profile(sr, [sine_1024])
    p_256 = MatchEq.measure_profile(sr, [sine_256])
    assert abs(p_8192.band_db[17] - p_1024.band_db[17]) < 0.5
    assert abs(p_8192.band_db[17] - p_256.band_db[17]) < 2.5


def test_pbt_warrant_exact_domain_oracles() -> None:
    rng = SplitMix64(0xA0D5_7777_8888_9999)
    for _ in range(200):
        c = rng.bounded(25)
        try:
            v = validate_channels(c)
            assert 1 <= v <= 16
        except MasteringError:
            assert c == 0 or c > 16

        f = rng.bounded(2_000_000)
        try:
            vf = validate_input_frames(f)
            assert vf <= 1_048_576
        except MasteringError:
            assert f > 1_048_576

        wc = rng.bounded(17)
        wf = rng.bounded(1_048_577)
        wo = rng.bounded(33)
        try:
            wt = validate_work_budget(wc, wf, wo)
            assert wt <= 268_435_456
        except MasteringError:
            assert wc == 0 or wc * wf * wo > 268_435_456

        ir_len = rng.bounded(1_000_000)
        b_size = (64, 100, 128, 256, 512, 1_024, 2_048, 4_096)[rng.bounded(8)]
        try:
            assert validate_convolver_bounds(ir_len, b_size) is True
        except MasteringError:
            assert (
                ir_len == 0
                or ir_len > 960_000
                or b_size == 100
                or ir_len > 512 * b_size
            )

        f0 = rng.bounded(1_000)
        f1 = rng.bounded(5_000)
        f2 = rng.bounded(25_000)
        try:
            assert validate_crossovers_hz(f0, f1, f2, 21_600) is True
        except MasteringError:
            assert f0 < 20 or f2 > 21_600 or f0 >= f1 or f1 >= f2

        g = rng.bounded(4_000) - 2_000
        try:
            vg = validate_graphic_gain_cdb(g)
            assert -1_800 <= vg <= 1_800
        except MasteringError:
            assert g < -1_800 or g > 1_800

        r = rng.bounded(3_000)
        try:
            vr = validate_multiband_ratio_centi(r)
            assert 100 <= vr <= 2_000
        except MasteringError:
            assert r < 100 or r > 2_000

        d = rng.bounded(6_000)
        try:
            vd = validate_duck_db_centi(d)
            assert vd <= 4_800
        except MasteringError:
            assert d > 4_800

        w = rng.bounded(3_000)
        try:
            vw = validate_ms_width_milli(w)
            assert vw <= 2_000
        except MasteringError:
            assert w > 2_000

        wd = rng.bounded(2_000)
        try:
            vwd = validate_wet_dry_milli(wd)
            assert vwd <= 1_000
        except MasteringError:
            assert wd > 1_000


def register_tests(suite: Suite) -> None:
    """Register all PBT tests with ``Suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
