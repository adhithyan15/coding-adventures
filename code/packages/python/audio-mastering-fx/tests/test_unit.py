"""Unit tests for audio-mastering-fx (AUD05)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_mastering_fx import (
    NUM_GRAPHIC_BANDS,
    AutoDuck,
    AutoDuckConfig,
    BandCompressorConfig,
    ConvolutionConfig,
    ConvolutionReverb,
    DitherConfig,
    DitherMode,
    DitherProcessor,
    EqBand,
    EqBandType,
    EqTopology,
    GraphicEq,
    LinearPhaseEq,
    LookaheadLimiter,
    LookaheadLimiterConfig,
    MatchEq,
    MidSideImager,
    MidSideImagerConfig,
    MultibandCompressor,
    MultibandConfig,
    ParametricEq,
    WorkBudget,
    db_to_linear,
    decode_mid_side,
    encode_mid_side,
    linear_to_db_floored,
    measure_true_peak,
    ms_to_samples,
)
from audio_mastering_fx._fft import irfft_scalar, rfft_scalar


def _sine_wave(
    freq_hz: float, sr: float, length: int, amp: float
) -> list[float]:
    return [
        amp * math.sin(2.0 * math.pi * freq_hz * float(n) / sr)
        for n in range(length)
    ]


def test_fft_roundtrip_and_parseval() -> None:
    n = 1024
    sig = _sine_wave(1_000.0, 48_000.0, n, 0.5)
    budget = WorkBudget(100_000)
    spec = rfft_scalar(sig, budget)
    assert len(spec) == 2 * (n // 2 + 1)
    assert budget.used() > 0
    rec = irfft_scalar(spec, n, budget)
    err = max(abs(a - b) for a, b in zip(sig, rec, strict=True))
    assert err < 1.0e-12


def test_lr4_bypassed_crossover_sum_is_flat_allpass() -> None:
    sr = 48_000.0
    bypass_band = BandCompressorConfig(bypass=True)
    cfg = MultibandConfig(
        bands=(bypass_band, bypass_band, bypass_band, bypass_band)
    )
    mb = MultibandCompressor(sr, 1, cfg)
    assert mb.max_crossover_pole_radius() < 1.0
    assert mb.sample_rate_hz() == sr
    assert mb.channels() == 1

    n = 4_096
    impulse = [0.0] * n
    impulse[0] = 0.5
    mb.process_block([impulse])

    spec = rfft_scalar(impulse)
    bin_hz = sr / float(n)
    for k in range(2, n // 2 + 1):
        freq = float(k) * bin_hz
        if 20.0 <= freq <= 0.44 * sr:
            re_v = spec[2 * k]
            im_v = spec[2 * k + 1]
            mag = math.hypot(re_v, im_v)
            assert abs(mag - 0.5) < 5.0e-4, f"drift at {freq} Hz: {mag}"


def test_multiband_compressor_and_limiter_ceiling() -> None:
    sr = 48_000.0
    hot_band = BandCompressorConfig(makeup_db=24.0)
    cfg = MultibandConfig(
        bands=(hot_band, hot_band, hot_band, hot_band),
        ceiling_db=0.0,
        limiter_lookahead_ms=2.0,
        limiter_release_ms=50.0,
    )
    mb = MultibandCompressor(sr, 2, cfg)
    hl = _sine_wave(440.0, sr, 2_048, 0.9)
    hr = _sine_wave(440.0, sr, 2_048, 0.9)
    tel = mb.process_block([hl, hr])
    assert tel.output_peak <= 1.0 + 1.0e-12
    assert tel.limiter_min_gain < 1.0
    assert max(abs(x) for x in hl) <= 1.0 + 1.0e-12
    assert max(abs(x) for x in hr) <= 1.0 + 1.0e-12
    assert measure_true_peak([hl, hr]) <= mb.ceiling_linear() + 1.0e-9

    # Solo + set_config + reset + eq
    solo_band = BandCompressorConfig(solo=True)
    mb.set_config(
        MultibandConfig(
            bands=(
                solo_band,
                BandCompressorConfig(),
                BandCompressorConfig(),
                BandCompressorConfig(),
            )
        )
    )
    assert mb.config().bands[0].solo is True
    mb.reset()
    mb2 = mb.clone()
    assert mb2 == mb


def test_standalone_lookahead_limiter_linked_and_unlinked() -> None:
    sr = 48_000.0
    for linked in (True, False):
        lim = LookaheadLimiter(
            sr,
            2,
            LookaheadLimiterConfig(
                ceiling_db=-3.0,
                lookahead_ms=3.0,
                release_ms=30.0,
                link_channels=linked,
            ),
        )
        assert lim.sample_rate_hz() == sr
        assert lim.channels() == 2
        assert lim.lookahead_frames() > 0
        l_buf = _sine_wave(1_000.0, sr, 1_024, 1.5)
        r_buf = _sine_wave(2_500.0, sr, 1_024, 0.4)
        tel = lim.process_block([l_buf, r_buf])
        ceil = lim.ceiling_linear()
        assert tel.output_peak <= ceil + 1.0e-12
        assert tel.limited_samples > 0
        assert measure_true_peak([l_buf, r_buf]) <= ceil + 1.0e-9
        lim.reset()
        assert lim.clone() == lim


def test_graphic_eq_nyquist_skip_and_match_eq() -> None:
    geq = GraphicEq(44_100.0, 2)
    assert geq.sample_rate_hz() == 44_100.0
    assert geq.channels() == 2
    assert geq.q() > 4.0
    assert geq.is_band_in_nyquist(30) is False
    assert geq.band_max_pole_radius(30) is None
    assert geq.is_band_in_nyquist(17) is True
    rad = geq.band_max_pole_radius(17)
    assert rad is not None and rad < 1.0
    assert geq.is_band_in_nyquist(99) is None
    assert geq.band_max_pole_radius(-1) is None

    orig = _sine_wave(1_000.0, 44_100.0, 512, 0.3)
    l_buf = list(orig)
    r_buf = list(orig)
    geq.process_block([l_buf, r_buf])
    assert l_buf == orig

    geq.set_band_gain_db(17, 6.0)
    assert geq.gains_db()[17] == 6.0
    geq.reset()
    assert geq.clone() == geq

    meq = MatchEq(48_000.0, 1)
    src = _sine_wave(1_000.0, 48_000.0, 8_192, 0.1)
    ref_sig = _sine_wave(1_000.0, 48_000.0, 8_192, 0.8)
    curve = meq.fit_audio([src], [ref_sig], 2, 1.0)
    assert len(curve) == NUM_GRAPHIC_BANDS
    assert all(-18.0 <= g <= 18.0 for g in curve)
    assert curve[17] > 10.0
    assert meq.matched_curve_db() == curve
    assert meq.graphic_eq().gains_db() == curve
    out_src = list(src[:512])
    meq.process_block([out_src])
    meq.reset()
    assert meq.clone() == meq


def test_parametric_eq_and_linear_phase_eq() -> None:
    sr = 48_000.0
    for topo in (EqTopology.ZDF_SVF, EqTopology.BIQUAD_DF2T):
        bands = [
            EqBand(True, EqBandType.HPF, topo, 40.0, 0.707, 0.0),
            EqBand(True, EqBandType.LPF, topo, 16_000.0, 0.707, 0.0),
            EqBand(True, EqBandType.BANDPASS, topo, 1_000.0, 1.5, 0.0),
            EqBand(True, EqBandType.NOTCH, topo, 2_000.0, 4.0, 0.0),
            EqBand(True, EqBandType.PEAKING, topo, 1_000.0, 2.0, 6.0),
            EqBand(True, EqBandType.LOW_SHELF, topo, 120.0, 0.707, 3.0),
            EqBand(True, EqBandType.HIGH_SHELF, topo, 8_000.0, 0.707, -3.0),
            EqBand(False, EqBandType.PEAKING, topo, 500.0, 1.0, 12.0),
        ]
        peq = ParametricEq(sr, 2, bands)
        assert peq.max_pole_radius() < 1.0
        assert len(peq.bands()) == 8
        l_buf = _sine_wave(1_000.0, sr, 256, 0.4)
        r_buf = _sine_wave(1_000.0, sr, 256, 0.4)
        peq.process_block([l_buf, r_buf])
        peq.reset()
        peq2 = peq.clone()
        assert len(peq2.bands()) == 8

    # LinearPhaseEq flat identity & boost
    lpeq = LinearPhaseEq(sr, 1, block_size=128)
    assert lpeq.sample_rate_hz() == sr
    assert lpeq.channels() == 1
    assert lpeq.block_size() == 128
    assert lpeq.latency_samples() == 64
    sig = _sine_wave(1_000.0, sr, 300, 0.5)
    out = list(sig)
    lpeq.process_block([out])
    # Flat LinearPhaseEq delays by exactly latency_samples() = 64
    for i in range(64, 300):
        assert abs(out[i] - sig[i - 64]) < 1.0e-12

    boost = [0.0] * NUM_GRAPHIC_BANDS
    boost[17] = 6.0
    lpeq.set_gains_db(boost)
    assert lpeq.gains_db()[17] == 6.0
    lpeq.reset()
    out2 = _sine_wave(1_000.0, sr, 512, 0.3)
    lpeq.clone().process_block([out2])


def test_mid_side_imager_and_autoduck() -> None:
    m, s = encode_mid_side(0.6, 0.2)
    assert abs(m - 0.4) < 1.0e-12
    assert abs(s - 0.2) < 1.0e-12
    l_dec, r_dec = decode_mid_side(m, s)
    assert abs(l_dec - 0.6) < 1.0e-12
    assert abs(r_dec - 0.2) < 1.0e-12

    imager = MidSideImager(48_000.0, MidSideImagerConfig())
    orig_l = [0.123_456_789, -0.987_654_321, 0.5, -0.25]
    orig_r = [-0.444_444_444, 0.777_777_777, 0.1, 0.8]
    l_buf = list(orig_l)
    r_buf = list(orig_r)
    imager.process_block([l_buf, r_buf])
    assert l_buf == orig_l
    assert r_buf == orig_r

    mono_imager = MidSideImager(
        48_000.0, MidSideImagerConfig(width=1.0, mono_below_hz=200.0)
    )
    bl = _sine_wave(50.0, 48_000.0, 4_096, 0.5)
    br = [-x for x in bl]
    mono_imager.process_block([bl, br])
    diff_peak = max(abs(a - b) for a, b in zip(bl[2_048:], br[2_048:], strict=True))
    assert diff_peak < 0.02
    mono_imager.set_config(MidSideImagerConfig(width=1.5, mono_below_hz=None))
    mono_imager.reset()
    assert mono_imager.clone() == mono_imager

    duck = AutoDuck(
        48_000.0,
        2,
        AutoDuckConfig(
            threshold_db=-20.0,
            duck_db=12.0,
            attack_ms=0.5,
            release_ms=20.0,
            hold_ms=5.0,
        ),
    )
    assert duck.hold_frames() == 240
    bed_l = [0.5] * 1_024
    bed_r = [0.5] * 1_024
    sc = [0.8] * 1_024
    tel = duck.process_block([bed_l, bed_r], [sc])
    assert tel.max_attenuation_db < -11.0
    assert abs(bed_l[1_000]) < 0.14
    duck.set_config(AutoDuckConfig())
    duck.reset()
    assert duck.clone() == duck


def test_convolver_matches_direct_convolution_and_dither() -> None:
    ir = [0.6, -0.35, 0.2, 0.1, -0.05]
    conv = ConvolutionReverb(
        48_000.0,
        1,
        [ir],
        ConvolutionConfig(block_size=64, wet_dry=1.0, ir_gain_norm=False),
    )
    assert conv.ir_len() == len(ir)
    assert conv.num_partitions() == 1
    assert conv.ir_scale(0) == 1.0
    assert conv.ir_scale(5) is None

    x = [math.sin(float(i) * 0.17) * 0.7 for i in range(173)]
    direct = [0.0] * len(x)
    for n in range(len(x)):
        acc = 0.0
        for k, h in enumerate(ir):
            if n >= k:
                acc += h * x[n - k]
        direct[n] = acc

    y = list(x)
    conv.process_block([y])
    max_err = max(abs(a - b) for a, b in zip(y, direct, strict=True))
    assert max_err < 1.0e-10
    conv.set_wet_dry(0.5)
    assert conv.config().wet_dry == 0.5
    conv.reset()
    assert conv.clone() == conv

    # Dither 16-bit & 24-bit across all modes
    for bits in (16, 24):
        for mode in (DitherMode.NONE, DitherMode.TPDF, DitherMode.NOISE_SHAPED):
            dp = DitherProcessor(
                2, DitherConfig(bit_depth=bits, mode=mode, noise_shaping_gain=0.5)
            )
            assert dp.channels() == 2
            assert abs(dp.lsb_step() - 1.0 / float(1 << (bits - 1))) < 1.0e-15
            l_d = _sine_wave(1_000.0, 48_000.0, 256, 0.5)
            r_d = _sine_wave(1_000.0, 48_000.0, 256, -0.5)
            dp.process_block([l_d, r_d])
            assert max(abs(v) for v in l_d) <= 1.0
            dp.reset()
            assert dp.clone().config() == dp.config()

    # Edge cases: empty blocks, zero lookahead, zero-energy IR, empty ParametricEq
    lim0 = LookaheadLimiter(
        48_000.0,
        1,
        LookaheadLimiterConfig(ceiling_db=-1.0, lookahead_ms=0.0, release_ms=10.0),
    )
    buf_lim0 = _sine_wave(1_000.0, 48_000.0, 128, 1.4)
    lim0.process_block([buf_lim0])
    assert measure_true_peak([buf_lim0]) <= lim0.ceiling_linear() + 1.0e-9
    assert measure_true_peak([[0.5]]) == 0.5
    assert (lim0 == "other") is False

    conv_zero = ConvolutionReverb(
        48_000.0,
        2,
        [[0.0, 0.0]],
        ConvolutionConfig(block_size=64, wet_dry=0.5, ir_gain_norm=True),
    )
    assert conv_zero.ir_scale(0) == 0.0
    conv_zero.process_block([[], []])
    assert (conv_zero == "other") is False

    peq_empty = ParametricEq(48_000.0, 1)
    assert peq_empty.max_pole_radius() == 0.0
    buf_peq = [0.25, -0.25]
    peq_empty.process_block([buf_peq])
    assert buf_peq == [0.25, -0.25]

    lpeq_empty = LinearPhaseEq(48_000.0, 1, block_size=64)
    lpeq_empty.process_block([[]])
    geq_set = GraphicEq(48_000.0, 1)
    geq_set.set_gains_db([1.0] * NUM_GRAPHIC_BANDS)
    assert geq_set.gains_db()[0] == 1.0
    assert (geq_set == "other") is False
    prof_empty = MatchEq.measure_profile(48_000.0, [[]])
    assert len(prof_empty.band_db) == NUM_GRAPHIC_BANDS
    assert (MatchEq(48_000.0, 1) == "other") is False
    assert (MidSideImager(48_000.0) == "other") is False
    assert (AutoDuck(48_000.0, 1) == "other") is False
    assert (MultibandCompressor(48_000.0, 1) == "other") is False

    # Misc math helpers
    assert abs(db_to_linear(0.0) - 1.0) < 1.0e-12
    assert linear_to_db_floored(0.0) == -144.0
    assert ms_to_samples("hold_ms", 0.0, 100.0, 48_000.0) == 0
    assert ms_to_samples("hold_ms", 10.0, 100.0, 48_000.0) == 480
    wb_copy = WorkBudget(500).clone()
    assert wb_copy.remaining() == 500 and wb_copy.limit() == 500


def register_tests(suite: Suite) -> None:
    """Register all unit tests with ``Suite``."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
