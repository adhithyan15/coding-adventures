"""Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
CWE-681 resilience and error atomicity in ``daw_eq_dynamics`` (``DAW05``).
"""

from __future__ import annotations

import math
from collections import deque

import pytest

from daw_eq_dynamics import (
    MAX_BLOCK_FRAMES,
    MAX_CHANNELS,
    MAX_EQ_BANDS,
    MAX_EQ_GAIN_DB,
    MAX_KNEE_DB,
    MAX_LOOKAHEAD_MS,
    MAX_RATIO,
    MAX_SAMPLE_RATE_HZ,
    MIN_LOUDNESS_SAMPLE_RATE_HZ,
    SUBNORMAL_THRESHOLD,
    Compressor,
    CompressorConfig,
    DetectionMode,
    EqBand,
    EqBandType,
    EqDynamicsError,
    EqTopology,
    LookaheadLimiter,
    LookaheadLimiterConfig,
    LoudnessMeter,
    NoiseGate,
    NoiseGateConfig,
    ParametricEq,
    db_to_linear,
    flush_denormal,
    measure_true_peak,
    validate_finite,
    validate_positive_nonzero,
    validate_range,
)

NON_FINITES: tuple[float, ...] = (math.nan, math.inf, -math.inf)
FLOAT_MAX: float = 1.7976931348623157e308


def test_hostile_cwe_20_non_finite_rejected_across_all_processors() -> None:
    for bad in NON_FINITES:
        with pytest.raises(EqDynamicsError) as e:
            flush_denormal(bad)
        assert e.value.kind == "NonFiniteOutput"

        with pytest.raises(EqDynamicsError) as e:
            db_to_linear(bad)
        assert e.value.kind == "NonFiniteInput" and e.value.field == "db"

        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(bad, 2, [])
        assert e.value.kind == "NonFiniteInput" and e.value.field == "sample_rate_hz"

        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(48_000.0, 1, [EqBand(freq_hz=bad)])
        assert e.value.kind == "NonFiniteInput" and e.value.field == "freq_hz"

        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(48_000.0, 1, [EqBand(q=bad)])
        assert e.value.kind == "NonFiniteInput" and e.value.field == "q"

        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(48_000.0, 1, [EqBand(gain_db=bad)])
        assert e.value.kind == "NonFiniteInput" and e.value.field == "gain_db"

        with pytest.raises(EqDynamicsError) as e:
            Compressor(48_000.0, 2, CompressorConfig(threshold_db=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "threshold_db"

        with pytest.raises(EqDynamicsError) as e:
            Compressor(48_000.0, 2, CompressorConfig(ratio=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "ratio"

        with pytest.raises(EqDynamicsError) as e:
            Compressor(48_000.0, 2, CompressorConfig(lookahead_ms=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "lookahead_ms"

        with pytest.raises(EqDynamicsError) as e:
            LookaheadLimiter(48_000.0, 2, LookaheadLimiterConfig(ceiling_db=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "ceiling_db"

        with pytest.raises(EqDynamicsError) as e:
            LookaheadLimiter(48_000.0, 2, LookaheadLimiterConfig(lookahead_ms=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "lookahead_ms"

        with pytest.raises(EqDynamicsError) as e:
            NoiseGate(48_000.0, 2, NoiseGateConfig(hysteresis_db=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "hysteresis_db"

        with pytest.raises(EqDynamicsError) as e:
            NoiseGate(48_000.0, 2, NoiseGateConfig(floor_db=bad))
        assert e.value.kind == "NonFiniteInput" and e.value.field == "floor_db"

        with pytest.raises(EqDynamicsError) as e:
            LoudnessMeter(bad, 2)
        assert e.value.kind == "NonFiniteInput" and e.value.field == "sample_rate_hz"

        with pytest.raises(EqDynamicsError) as e:
            LoudnessMeter.with_channel_weights(48_000.0, [1.0, bad])
        assert e.value.kind == "NonFiniteInput" and e.value.field == "channel_weight"


def test_hostile_python_bool_and_huge_int_and_type_rejection() -> None:
    huge_int = 1 << 2000

    for bad_bool in (True, False):
        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(bad_bool, 1, [])  # type: ignore[arg-type]
        assert e.value.kind == "NonFiniteInput"

        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(48_000.0, bad_bool, [])  # type: ignore[arg-type]
        assert e.value.kind == "OutOfRange"

        with pytest.raises(EqDynamicsError) as e:
            flush_denormal(bad_bool)  # type: ignore[arg-type]
        assert e.value.kind == "NonFiniteOutput"

        eq = ParametricEq(48_000.0, 1, [EqBand()])
        with pytest.raises(EqDynamicsError) as e:
            eq.process_sample(bad_bool, 0.5)  # type: ignore[arg-type]
        assert e.value.kind == "ShapeMismatch"

        with pytest.raises(EqDynamicsError) as e:
            eq.set_band(bad_bool, EqBand())  # type: ignore[arg-type]
        assert e.value.kind == "OutOfRange"

        buf = [bad_bool, 0.5]
        with pytest.raises(EqDynamicsError) as e:
            eq.process_block([buf])  # type: ignore[list-item]
        assert e.value.kind == "NonFiniteInput"
        assert buf == [bad_bool, 0.5]

    with pytest.raises(EqDynamicsError) as e:
        flush_denormal(huge_int)
    assert e.value.kind == "NonFiniteOutput"

    with pytest.raises(EqDynamicsError) as e:
        ParametricEq(huge_int, 1, [])
    assert e.value.kind == "NonFiniteInput"

    eq = ParametricEq(48_000.0, 1, [EqBand()])
    huge_buf: list[float] = [0.25, huge_int]  # type: ignore[list-item]
    with pytest.raises(EqDynamicsError) as e:
        eq.process_block([huge_buf])
    assert e.value.kind == "NonFiniteInput"
    assert huge_buf[0] == 0.25

    with pytest.raises(EqDynamicsError) as e:
        measure_true_peak("not-a-buffer")  # type: ignore[arg-type]
    assert e.value.kind == "ShapeMismatch"

    # Shape mismatches across EQ, Compressor, Sidechain, and LoudnessMeter
    with pytest.raises(EqDynamicsError) as e:
        eq.process_sample(5, 0.1)
    assert e.value.kind == "ShapeMismatch"

    with pytest.raises(EqDynamicsError) as e:
        eq.set_band(5, EqBand())
    assert e.value.kind == "OutOfRange"

    with pytest.raises(EqDynamicsError) as e:
        eq.set_bands([EqBand() for _ in range(MAX_EQ_BANDS + 1)])
    assert e.value.kind == "LimitExceeded"

    eq_stereo = ParametricEq(48_000.0, 2, [EqBand()])
    with pytest.raises(EqDynamicsError) as e:
        eq_stereo.process_block([[0.1, 0.2]])
    assert e.value.kind == "ShapeMismatch"

    with pytest.raises(EqDynamicsError) as e:
        eq_stereo.process_block([[0.1, 0.2], [0.1]])
    assert e.value.kind == "ShapeMismatch"

    comp_stereo = Compressor(48_000.0, 2)
    with pytest.raises(EqDynamicsError) as e:
        comp_stereo.process_block([[0.1, 0.2], [0.1, 0.2]], sidechain=[[0.1]])
    assert e.value.kind == "ShapeMismatch"

    with pytest.raises(EqDynamicsError) as e:
        comp_stereo.process_block([[0.1, 0.2], [0.1, 0.2]], sidechain=[])
    assert e.value.kind == "ShapeMismatch"

    with pytest.raises(EqDynamicsError) as e:
        LoudnessMeter.with_channel_weights(48_000.0, [1.0, 20.0])
    assert e.value.kind == "OutOfRange"

    with pytest.raises(EqDynamicsError) as e:
        LoudnessMeter.with_channel_weights(48_000.0, "bad")  # type: ignore[arg-type]
    assert e.value.kind == "ShapeMismatch"


def test_hostile_cwe_369_zero_divisors_and_zero_dimensions_rejected() -> None:
    with pytest.raises(EqDynamicsError) as e:
        ParametricEq(0.0, 2, [])
    assert e.value.kind == "ZeroDivision" and e.value.field == "sample_rate_hz"

    with pytest.raises(EqDynamicsError) as e:
        ParametricEq(48_000.0, 0, [])
    assert e.value.kind == "ZeroDimension" and e.value.field == "channels"

    with pytest.raises(EqDynamicsError) as e:
        ParametricEq(48_000.0, 1, [EqBand(q=0.0)])
    assert e.value.kind == "ZeroDivision" and e.value.field == "q"

    with pytest.raises(EqDynamicsError) as e:
        Compressor(48_000.0, 2, CompressorConfig(ratio=0.0))
    assert e.value.kind == "ZeroDivision" and e.value.field == "ratio"

    with pytest.raises(EqDynamicsError) as e:
        NoiseGate(48_000.0, 2, NoiseGateConfig(ratio=0.0))
    assert e.value.kind == "ZeroDivision" and e.value.field == "ratio"

    with pytest.raises(EqDynamicsError) as e:
        LoudnessMeter(0.0, 2)
    assert e.value.kind == "ZeroDivision" and e.value.field == "sample_rate_hz"

    with pytest.raises(EqDynamicsError) as e:
        LoudnessMeter(48_000.0, 0)
    assert e.value.kind == "ZeroDimension" and e.value.field == "channels"

    with pytest.raises(EqDynamicsError) as e:
        measure_true_peak([])
    assert e.value.kind == "ZeroDimension" and e.value.field == "channels"


def test_hostile_cwe_20_nyquist_and_parameter_bounds_rejected() -> None:
    for bad_freq in (0.0, -100.0, 0.495 * 48_000.0, 24_000.0, 48_000.0):
        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(48_000.0, 1, [EqBand(freq_hz=bad_freq)])
        assert e.value.kind == "OutOfRange" and e.value.field == "freq_hz"

    for bad_gain in (MAX_EQ_GAIN_DB + 0.01, -MAX_EQ_GAIN_DB - 0.01):
        with pytest.raises(EqDynamicsError) as e:
            ParametricEq(48_000.0, 1, [EqBand(gain_db=bad_gain)])
        assert e.value.kind == "OutOfRange" and e.value.field == "gain_db"

    for bad_cfg in (
        CompressorConfig(ratio=0.99),
        CompressorConfig(ratio=MAX_RATIO + 0.1),
        CompressorConfig(knee_db=MAX_KNEE_DB + 0.1),
        CompressorConfig(lookahead_ms=MAX_LOOKAHEAD_MS + 0.01),
    ):
        with pytest.raises(EqDynamicsError) as e:
            Compressor(48_000.0, 1, bad_cfg)
        assert e.value.kind == "OutOfRange"

    with pytest.raises(EqDynamicsError) as e:
        LookaheadLimiter(
            48_000.0, 1, LookaheadLimiterConfig(lookahead_ms=MAX_LOOKAHEAD_MS + 0.01)
        )
    assert e.value.kind == "OutOfRange" and e.value.field == "lookahead_ms"

    with pytest.raises(EqDynamicsError) as e:
        LookaheadLimiter(48_000.0, 1, LookaheadLimiterConfig(ceiling_db=0.01))
    assert e.value.kind == "OutOfRange" and e.value.field == "ceiling_db"

    with pytest.raises(EqDynamicsError) as e:
        LoudnessMeter(MIN_LOUDNESS_SAMPLE_RATE_HZ - 1.0, 2)
    assert e.value.kind == "OutOfRange" and e.value.field == "sample_rate_hz"

    with pytest.raises(EqDynamicsError) as e:
        ParametricEq(MAX_SAMPLE_RATE_HZ + 1.0, 1, [])
    assert e.value.kind == "OutOfRange" and e.value.field == "sample_rate_hz"


def test_hostile_cwe_400_resource_caps_enforced() -> None:
    for factory in (
        lambda: ParametricEq(48_000.0, MAX_CHANNELS + 1, []),
        lambda: Compressor(48_000.0, MAX_CHANNELS + 1),
        lambda: LookaheadLimiter(48_000.0, MAX_CHANNELS + 1),
        lambda: NoiseGate(48_000.0, MAX_CHANNELS + 1),
        lambda: LoudnessMeter(48_000.0, MAX_CHANNELS + 1),
    ):
        with pytest.raises(EqDynamicsError) as e:
            factory()
        assert e.value.kind == "LimitExceeded" and e.value.limit == "MAX_CHANNELS"

    with pytest.raises(EqDynamicsError) as e:
        ParametricEq(48_000.0, 1, [EqBand() for _ in range(MAX_EQ_BANDS + 1)])
    assert e.value.kind == "LimitExceeded" and e.value.limit == "MAX_EQ_BANDS"

    eq = ParametricEq(48_000.0, 1, [EqBand()])
    huge = [0.0] * (MAX_BLOCK_FRAMES + 1)
    with pytest.raises(EqDynamicsError) as e:
        eq.process_block([huge])
    assert e.value.kind == "LimitExceeded" and e.value.limit == "MAX_BLOCK_FRAMES"


def test_hostile_cwe_20_subnormals_flushed_and_atomic_error_paths() -> None:
    for sub in (1.0e-320, -1.0e-310, 5.0e-31, -0.0):
        out = flush_denormal(sub)
        assert out == 0.0
        assert math.copysign(1.0, out) > 0.0
    assert flush_denormal(SUBNORMAL_THRESHOLD) == SUBNORMAL_THRESHOLD

    eq = ParametricEq(
        48_000.0,
        2,
        [
            EqBand(
                enabled=True,
                band_type=EqBandType.PEAKING,
                topology=EqTopology.ZDF_SVF,
                freq_hz=1_000.0,
                q=1.0,
                gain_db=6.0,
            )
        ],
    )
    eq_ref = eq.clone()
    left = [0.25, 0.5, 0.75, 1.0]
    right = [0.25, 0.5, 0.75, math.nan]
    with pytest.raises(EqDynamicsError) as e:
        eq.process_block([left, right])
    assert e.value.kind == "NonFiniteInput" and e.value.field == "sample"
    assert left == [0.25, 0.5, 0.75, 1.0]
    assert right[:3] == [0.25, 0.5, 0.75]
    assert math.isnan(right[3])
    assert eq == eq_ref

    v1 = [0.1, 0.2, 0.3, 0.4]
    v2 = [0.1, 0.2, 0.3, 0.4]
    v1_ref = v1.copy()
    v2_ref = v2.copy()
    eq.process_block([v1, v2])
    eq_ref.process_block([v1_ref, v2_ref])
    assert v1 == v1_ref
    assert v2 == v2_ref

    comp = Compressor(
        48_000.0, 2, CompressorConfig(mode=DetectionMode.RMS, lookahead_ms=2.0)
    )
    comp_ref = comp.clone()
    cl = [0.5, 0.5, 0.5, 0.5]
    cr = [0.5, 0.5, 0.5, 0.5]
    bad_sc = [0.5, 0.5, 0.5, math.inf]
    with pytest.raises(EqDynamicsError) as e:
        comp.process_block([cl, cr], sidechain=[bad_sc])
    assert e.value.kind == "NonFiniteInput" and e.value.field == "sidechain_sample"
    assert cl == [0.5] * 4
    assert cr == [0.5] * 4
    assert comp == comp_ref

    lim = LookaheadLimiter(48_000.0, 2)
    lim_ref = lim.clone()
    ll = [0.5, 0.5]
    lr = [0.5, -math.inf]
    with pytest.raises(EqDynamicsError):
        lim.process_block([ll, lr])
    assert ll == [0.5, 0.5]
    assert lim == lim_ref

    gate = NoiseGate(48_000.0, 2)
    gate_ref = gate.clone()
    with pytest.raises(EqDynamicsError):
        gate.process_block([ll, lr])
    assert ll == [0.5, 0.5]
    assert gate == gate_ref

    meter = LoudnessMeter(48_000.0, 2)
    meter_ref = meter.clone()
    with pytest.raises(EqDynamicsError):
        meter.process_block([[0.5, 0.5], [0.5, math.nan]])
    assert meter == meter_ref


def test_hostile_cwe_190_extreme_finite_samples_no_overflow_or_nan() -> None:
    comp = Compressor(
        48_000.0,
        2,
        CompressorConfig(mode=DetectionMode.RMS, attack_ms=0.0, rms_window_ms=0.1),
    )
    left = [1.0e155, -1.0e155, 1.0e155, 0.0]
    right = [-1.0e155, 1.0e155, 0.0, 1.0e155]
    comp.process_block([left, right])
    assert all(math.isfinite(s) for s in left)
    assert all(math.isfinite(s) for s in right)

    comp_huge = Compressor(
        48_000.0,
        1,
        CompressorConfig(
            mode=DetectionMode.RMS,
            threshold_db=-20.0,
            ratio=4.0,
            rms_window_ms=0.1,
        ),
    )
    huge = [1.0e250]
    tel_huge = comp_huge.process_block([huge])
    assert tel_huge.peak_detector_db > 4_000.0
    assert all(math.isfinite(s) for s in huge)

    recovery = [1.0] * 51_200
    comp_huge.process_block([recovery])
    tail = [1.0] * 256
    tel_tail = comp_huge.process_block([tail])
    assert abs(tel_tail.peak_detector_db) < 0.1
    assert abs(tail[255]) > 0.1

    lim = LookaheadLimiter(48_000.0, 2)
    ll = [0.25, FLOAT_MAX, FLOAT_MAX, 0.0, 0.0, 0.0]
    lr = [-0.25, FLOAT_MAX, -FLOAT_MAX, 0.0, 0.0, 0.0]
    tel_lim = lim.process_block([ll, lr])
    assert math.isfinite(tel_lim.input_true_peak)
    assert measure_true_peak([ll, lr]) <= lim.ceiling_linear() + 1.0e-9

    meter = LoudnessMeter(48_000.0, 1)
    snap = meter.process_block([[0.5, 1.0e155, 1.0e250, -1.0e250]])
    assert math.isfinite(snap.rms_linear) and snap.rms_linear > 1.0e240
    assert math.isfinite(snap.true_peak)


def test_regression_mid_block_non_finite_output_is_strictly_transactional() -> None:
    eq = ParametricEq(
        48_000.0,
        1,
        [
            EqBand(
                enabled=True,
                band_type=EqBandType.PEAKING,
                topology=EqTopology.BIQUAD_DF2T,
                freq_hz=1_000.0,
                q=1.0,
                gain_db=6.0,
            ),
            EqBand(
                enabled=True,
                band_type=EqBandType.PEAKING,
                topology=EqTopology.ZDF_SVF,
                freq_hz=2_000.0,
                q=1.0,
                gain_db=6.0,
            ),
        ],
    )
    eq_orig = eq.clone()
    buf = [0.25, FLOAT_MAX]
    with pytest.raises(EqDynamicsError) as e:
        eq.process_block([buf])
    assert e.value.kind == "NonFiniteOutput"
    assert buf[0] == 0.25
    assert buf[1] == FLOAT_MAX
    assert eq == eq_orig

    with pytest.raises(EqDynamicsError) as e:
        eq.process_sample(0, FLOAT_MAX)
    assert e.value.kind == "NonFiniteOutput"
    assert eq == eq_orig

    comp = Compressor(
        48_000.0,
        1,
        CompressorConfig(threshold_db=24.0, ratio=1.0, makeup_db=6.0),
    )
    comp_orig = comp.clone()
    cbuf = [0.25, FLOAT_MAX]
    with pytest.raises(EqDynamicsError) as e:
        comp.process_block([cbuf])
    assert e.value.kind == "NonFiniteOutput"
    assert cbuf[0] == 0.25
    assert comp == comp_orig

    meter = LoudnessMeter(48_000.0, 1)
    meter_orig = meter.clone()
    with pytest.raises(EqDynamicsError) as e:
        meter.process_block([[0.25, FLOAT_MAX]])
    assert e.value.kind == "NonFiniteOutput"
    assert meter == meter_orig


def test_regression_loudness_meter_pure_sine_true_peak_and_high_level_gating() -> None:
    sr = 48_000.0
    sine = [math.sin(2.0 * math.pi * 100.0 * float(n) / sr) for n in range(4_800)]
    expected_tp = measure_true_peak([sine])
    assert abs(expected_tp - 1.0) < 1.0e-6

    whole = LoudnessMeter(sr, 1)
    snap_whole = whole.process_block([sine])
    assert abs(snap_whole.true_peak - expected_tp) <= 1.0e-12

    chunked = LoudnessMeter(sr, 1)
    for pos in range(0, len(sine), 137):
        chunked.process_block([sine[pos : pos + 137]])
    snap_chunked = chunked.snapshot()
    assert abs(snap_chunked.true_peak - snap_whole.true_peak) <= 1.0e-12

    loud = [
        40.0 * math.sin(2.0 * math.pi * 997.0 * float(n) / sr) for n in range(48_000)
    ]
    loud_meter = LoudnessMeter(sr, 2)
    loud_snap = loud_meter.process_block([loud, loud])
    assert abs(loud_snap.integrated_lufs - loud_snap.momentary_lufs) < 0.1
    assert loud_snap.integrated_lufs > 30.0


def test_regression_deque_and_non_list_containers_rejected_atomically() -> None:
    eq = ParametricEq(
        48_000.0,
        2,
        [EqBand(band_type=EqBandType.PEAKING, freq_hz=1_000.0, q=1.0, gain_db=6.0)],
    )
    eq.process_block([[0.5, -0.5, 0.25], [0.25, -0.25, 0.5]])
    eq_ref = eq.clone()

    comp = Compressor(
        48_000.0,
        2,
        CompressorConfig(
            mode=DetectionMode.RMS,
            threshold_db=-24.0,
            ratio=4.0,
            lookahead_ms=1.0,
        ),
    )
    comp.process_block([[0.8] * 16, [0.8] * 16])
    comp_ref = comp.clone()

    lim = LookaheadLimiter(
        48_000.0, 2, LookaheadLimiterConfig(ceiling_db=-3.0, lookahead_ms=1.0)
    )
    lim.process_block([[1.5] * 16, [-1.5] * 16])
    lim_ref = lim.clone()

    gate = NoiseGate(
        48_000.0, 2, NoiseGateConfig(threshold_db=-24.0, hold_ms=5.0)
    )
    gate.process_block([[0.5] * 16, [0.5] * 16])
    gate_ref = gate.clone()

    for proc, ref in (
        (eq, eq_ref),
        (comp, comp_ref),
        (lim, lim_ref),
        (gate, gate_ref),
    ):
        d0 = deque([0.1, 0.2, 0.3])
        d1 = deque([0.4, 0.5, 0.6])
        with pytest.raises(EqDynamicsError) as e:
            proc.process_block([d0, d1])
        assert e.value.kind == "ShapeMismatch"
        assert list(d0) == [0.1, 0.2, 0.3]
        assert list(d1) == [0.4, 0.5, 0.6]
        assert proc == ref

        valid_ch0 = [0.1, 0.2, 0.3]
        with pytest.raises(EqDynamicsError) as e_mixed:
            proc.process_block([valid_ch0, d1])
        assert e_mixed.value.kind == "ShapeMismatch"
        assert valid_ch0 == [0.1, 0.2, 0.3]
        assert list(d1) == [0.4, 0.5, 0.6]
        assert proc == ref

        t0 = (0.1, 0.2, 0.3)
        t1 = (0.4, 0.5, 0.6)
        with pytest.raises(EqDynamicsError) as e_tuple:
            proc.process_block([t0, t1])  # type: ignore[list-item]
        assert e_tuple.value.kind == "ShapeMismatch"
        assert proc == ref


def test_regression_aliased_mutable_channel_buffers_rejected() -> None:
    eq = ParametricEq(48_000.0, 2, [EqBand(gain_db=6.0)])
    eq.process_block([[0.25, -0.25], [0.5, -0.5]])
    eq_ref = eq.clone()

    comp = Compressor(48_000.0, 2, CompressorConfig(threshold_db=-24.0, ratio=4.0))
    comp.process_block([[0.8, 0.8], [0.8, 0.8]])
    comp_ref = comp.clone()

    lim = LookaheadLimiter(48_000.0, 2, LookaheadLimiterConfig(ceiling_db=-3.0))
    lim.process_block([[1.2, -1.2], [1.2, -1.2]])
    lim_ref = lim.clone()

    gate = NoiseGate(48_000.0, 2, NoiseGateConfig(threshold_db=-24.0))
    gate.process_block([[0.5, 0.5], [0.5, 0.5]])
    gate_ref = gate.clone()

    for proc, ref in (
        (eq, eq_ref),
        (comp, comp_ref),
        (lim, lim_ref),
        (gate, gate_ref),
    ):
        shared = [0.25, -0.5, 0.75]
        with pytest.raises(EqDynamicsError) as e:
            proc.process_block([shared, shared])
        assert e.value.kind == "ShapeMismatch"
        assert shared == [0.25, -0.5, 0.75]
        assert proc == ref


def test_regression_subnormal_freq_and_scalar_canonicalization() -> None:
    for topo in (EqTopology.ZDF_SVF, EqTopology.BIQUAD_DF2T):
        for sub_freq in (5.0e-324, 1.0e-31, -1.0e-31, -0.0):
            with pytest.raises(EqDynamicsError) as e:
                ParametricEq(
                    48_000.0, 1, [EqBand(topology=topo, freq_hz=sub_freq)]
                )
            assert e.value.kind == "OutOfRange" and e.value.field == "freq_hz"

    for sub in (-0.0, 5.0e-324, -5.0e-324, 1.0e-31, -1.0e-31):
        out = validate_finite("scalar", sub)
        assert out == 0.0
        assert math.copysign(1.0, out) > 0.0

        r_out = validate_range("scalar", sub, -10.0, 10.0)
        assert r_out == 0.0
        assert math.copysign(1.0, r_out) > 0.0

    for sub_nonneg in (-0.0, 5.0e-324, 1.0e-31):
        r_nonneg = validate_range("scalar", sub_nonneg, 0.0, 10.0)
        assert r_nonneg == 0.0
        assert math.copysign(1.0, r_nonneg) > 0.0

    for sub_neg in (-5.0e-324, -1.0e-31):
        with pytest.raises(EqDynamicsError) as e_neg:
            validate_range("scalar", sub_neg, 0.0, 10.0)
        assert e_neg.value.kind == "OutOfRange"

    assert validate_finite("scalar", SUBNORMAL_THRESHOLD) == SUBNORMAL_THRESHOLD

    for zero_val in (0.0, -0.0):
        with pytest.raises(EqDynamicsError) as e_zero:
            validate_positive_nonzero("divisor", zero_val, 1.0e-4, 100.0)
        assert e_zero.value.kind == "ZeroDivision"

    for sub_pos in (5.0e-324, 1.0e-31, -1.0e-31):
        with pytest.raises(EqDynamicsError) as e_sub:
            validate_positive_nonzero("divisor", sub_pos, 1.0e-4, 100.0)
        assert e_sub.value.kind == "OutOfRange"

    # Stored configs canonicalize -0.0 and < 1e-30 to +0.0
    eq_cfg = ParametricEq(48_000.0, 1, [EqBand(gain_db=-0.0), EqBand(gain_db=-1.0e-31)])
    for idx in (0, 1):
        band = eq_cfg.band(idx)
        assert band is not None
        assert band.gain_db == 0.0
        assert math.copysign(1.0, band.gain_db) > 0.0

    comp_cfg = Compressor(
        48_000.0,
        1,
        CompressorConfig(
            knee_db=-0.0,
            attack_ms=1.0e-31,
            release_ms=1.0e-35,
            makeup_db=-1.0e-31,
            lookahead_ms=-0.0,
        ),
    ).config()
    for val in (
        comp_cfg.knee_db,
        comp_cfg.attack_ms,
        comp_cfg.release_ms,
        comp_cfg.makeup_db,
        comp_cfg.lookahead_ms,
    ):
        assert val == 0.0 and math.copysign(1.0, val) > 0.0

    lim_cfg = LookaheadLimiter(
        48_000.0,
        1,
        LookaheadLimiterConfig(ceiling_db=-0.0, lookahead_ms=1.0e-35, release_ms=-0.0),
    ).config()
    for val in (lim_cfg.ceiling_db, lim_cfg.lookahead_ms, lim_cfg.release_ms):
        assert val == 0.0 and math.copysign(1.0, val) > 0.0

    gate_cfg = NoiseGate(
        48_000.0,
        1,
        NoiseGateConfig(
            threshold_db=-1.0e-31,
            hysteresis_db=1.0e-31,
            attack_ms=-0.0,
            hold_ms=1.0e-35,
            release_ms=-0.0,
            floor_db=-1.0e-31,
        ),
    ).config()
    for val in (
        gate_cfg.threshold_db,
        gate_cfg.hysteresis_db,
        gate_cfg.attack_ms,
        gate_cfg.hold_ms,
        gate_cfg.release_ms,
        gate_cfg.floor_db,
    ):
        assert val == 0.0 and math.copysign(1.0, val) > 0.0

    # Dry / bypassed inputs canonicalize -0.0 and < 1e-30 to +0.0
    bypass_eq = ParametricEq(48_000.0, 1, [EqBand(enabled=False, gain_db=6.0)])
    for dry in (-0.0, 5.0e-324, -1.0e-31):
        out_s = bypass_eq.process_sample(0, dry)
        assert out_s == 0.0 and math.copysign(1.0, out_s) > 0.0

    dry_buf = [-0.0, 5.0e-324, -1.0e-31]
    bypass_eq.process_block([dry_buf])
    for s in dry_buf:
        assert s == 0.0 and math.copysign(1.0, s) > 0.0

    unity_comp = Compressor(
        48_000.0, 1, CompressorConfig(ratio=1.0, makeup_db=0.0, lookahead_ms=0.0)
    )
    dry_comp = [-0.0, 5.0e-324, -1.0e-31]
    unity_comp.process_block([dry_comp])
    for s in dry_comp:
        assert s == 0.0 and math.copysign(1.0, s) > 0.0
