"""Hostile-input tests for audio-mastering-fx (AUD05)."""

from __future__ import annotations

import math
from collections.abc import MutableSequence

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_mastering_fx import (
    MAX_CHANNELS,
    MAX_INPUT_FRAMES,
    MAX_IR_SAMPLES,
    MAX_PARTITIONS,
    MAX_SAMPLE_AMPLITUDE,
    MAX_SAMPLE_RATE_HZ,
    MIN_SAMPLE_RATE_HZ,
    NUM_GRAPHIC_BANDS,
    SUBNORMAL_THRESHOLD,
    AutoDuck,
    AutoDuckConfig,
    AutoDuckTelemetry,
    BandCompressorConfig,
    BiquadCoeffs,
    BiquadState,
    ConvolutionConfig,
    ConvolutionReverb,
    DitherConfig,
    DitherProcessor,
    EqBand,
    EqBandType,
    EqTopology,
    GraphicEq,
    LimiterTelemetry,
    LinearPhaseEq,
    LookaheadLimiter,
    LookaheadLimiterConfig,
    MasteringError,
    MatchEq,
    MidSideImager,
    MidSideImagerConfig,
    MultibandCompressor,
    MultibandConfig,
    MultibandTelemetry,
    ParametricEq,
    SpectralProfile,
    WorkBudget,
    canonicalize_sample,
    db_to_linear,
    decode_mid_side,
    encode_mid_side,
    flush_denormal_unchecked,
    linear_to_db_floored,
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
    verify_biquad_poles,
)
from audio_mastering_fx._fft import irfft_scalar, rfft_scalar
from audio_mastering_fx.error import (
    begin_block_budget,
    validate_readonly_block_shape,
    validate_sequence_bounds,
)

NON_FINITES: tuple[float, ...] = (float("nan"), float("inf"), float("-inf"))


class _ReadOnlyRejectSeq(MutableSequence[float]):
    """MutableSequence stub whose __setitem__ raises TypeError for rollback tests."""

    def __init__(self, data: list[float], fail_at: int = 0) -> None:
        self._data = data
        self._fail_at = fail_at

    def __getitem__(self, index: int | slice) -> float | list[float]:  # type: ignore[override]
        return self._data[index]

    def __setitem__(self, index: int | slice, value: object) -> None:
        if isinstance(index, int) and index < self._fail_at:
            self._data[index] = float(value)  # type: ignore[arg-type]
            return
        raise TypeError("read-only sequence")

    def __delitem__(self, index: int | slice) -> None:
        raise TypeError("read-only sequence")

    def __len__(self) -> int:
        return len(self._data)

    def insert(self, index: int, value: float) -> None:
        raise TypeError("read-only sequence")


def test_hostile_cwe20_non_finite_bool_and_unstable_filters() -> None:
    for bad in NON_FINITES:
        with raises(MasteringError) as exc:
            MultibandCompressor(bad, 2, MultibandConfig())
        assert exc.value.kind == "NonFiniteInput"

        with raises(MasteringError) as exc:
            MultibandCompressor(
                48_000.0, 2, MultibandConfig(crossover_hz=(120.0, bad, 6_000.0))
            )
        assert exc.value.kind == "NonFiniteInput"

        with raises(MasteringError) as exc:
            GraphicEq.with_gains_and_q(48_000.0, 2, [bad] * NUM_GRAPHIC_BANDS, 4.3)
        assert exc.value.kind == "NonFiniteInput"

        with raises(MasteringError) as exc:
            MidSideImager(48_000.0, MidSideImagerConfig(width=bad))
        assert exc.value.kind == "NonFiniteInput"

        with raises(MasteringError) as exc:
            AutoDuck(48_000.0, 2, AutoDuckConfig(duck_db=bad))
        assert exc.value.kind == "NonFiniteInput"

        with raises(MasteringError) as exc:
            ConvolutionReverb(48_000.0, 1, [[bad, 0.0]], ConvolutionConfig())
        assert exc.value.kind == "NonFiniteInput"

        bad_prof = [0.0] * NUM_GRAPHIC_BANDS
        bad_prof[10] = bad
        with raises(MasteringError) as exc:
            MatchEq.compute_match_curve(
                SpectralProfile(tuple(bad_prof)), SpectralProfile(), 1, 1.0
            )
        assert exc.value.kind == "NonFiniteInput"

        with raises(MasteringError):
            encode_mid_side(bad, 0.0)
        with raises(MasteringError):
            decode_mid_side(0.0, bad)

    # bool rejected wherever int/float is expected
    for b in (True, False):
        with raises(MasteringError):
            validate_channels(b)
        with raises(MasteringError):
            validate_input_frames(b)
        with raises(MasteringError):
            WorkBudget(b)  # type: ignore[arg-type]
        with raises(MasteringError):
            MultibandCompressor(b, 2)  # type: ignore[arg-type]
        with raises(MasteringError):
            GraphicEq(48_000.0, b)  # type: ignore[arg-type]
        with raises(MasteringError):
            DitherProcessor(2, DitherConfig(bit_depth=b))  # type: ignore[arg-type]

    # Jury stability triangle / unstable biquad poles
    with raises(MasteringError) as exc:
        verify_biquad_poles(0.0, 1.0)
    assert exc.value.kind == "UnstableFilter"
    with raises(MasteringError) as exc:
        verify_biquad_poles(float("nan"), 0.5)
    assert exc.value.kind == "UnstableFilter"
    with raises(MasteringError) as exc:
        verify_biquad_poles(2.1, 0.9)
    assert exc.value.kind == "UnstableFilter"


def test_hostile_cwe369_zero_divisors_and_zero_dimensions() -> None:
    for zero in (0.0, -0.0, SUBNORMAL_THRESHOLD * 0.5, -1.0e-31):
        with raises(MasteringError) as exc:
            MultibandCompressor(zero, 2)
        assert exc.value.kind == "ZeroDivision"

        bad_ratio = BandCompressorConfig(ratio=zero)
        with raises(MasteringError) as exc:
            MultibandCompressor(
                48_000.0,
                2,
                MultibandConfig(
                    bands=(
                        bad_ratio,
                        BandCompressorConfig(),
                        BandCompressorConfig(),
                        BandCompressorConfig(),
                    )
                ),
            )
        assert exc.value.kind == "ZeroDivision"

        with raises(MasteringError) as exc:
            GraphicEq.with_gains_and_q(48_000.0, 2, [0.0] * NUM_GRAPHIC_BANDS, zero)
        assert exc.value.kind == "ZeroDivision"

        with raises(MasteringError) as exc:
            AutoDuck(48_000.0, 2, AutoDuckConfig(attack_ms=zero))
        assert exc.value.kind == "ZeroDivision"

        with raises(MasteringError) as exc:
            AutoDuck(48_000.0, 2, AutoDuckConfig(release_ms=zero))
        assert exc.value.kind == "ZeroDivision"

    for bad_ch in (0, -1):
        with raises(MasteringError):
            MultibandCompressor(48_000.0, bad_ch)
        with raises(MasteringError):
            GraphicEq(48_000.0, bad_ch)
        with raises(MasteringError):
            AutoDuck(48_000.0, bad_ch)

    with raises(MasteringError) as exc:
        ConvolutionReverb(48_000.0, 1, [], ConvolutionConfig())
    assert exc.value.kind == "ZeroDimension"
    with raises(MasteringError) as exc:
        ConvolutionReverb(48_000.0, 1, [[]], ConvolutionConfig())
    assert exc.value.kind == "ZeroDimension"


def test_hostile_cwe400_limits_and_work_budget_hardening() -> None:
    with raises(MasteringError) as exc:
        MultibandCompressor(48_000.0, MAX_CHANNELS + 1)
    assert exc.value.kind == "LimitExceeded"

    with raises(MasteringError) as exc:
        MultibandCompressor(MIN_SAMPLE_RATE_HZ - 1.0, 2)
    assert exc.value.kind == "OutOfRange"

    with raises(MasteringError) as exc:
        MultibandCompressor(MAX_SAMPLE_RATE_HZ + 1.0, 2)
    assert exc.value.kind == "OutOfRange"

    mb = MultibandCompressor(48_000.0, 1)
    oversized = [0.0] * (MAX_INPUT_FRAMES + 1)
    with raises(MasteringError) as exc:
        mb.process_block([oversized])
    assert exc.value.kind == "LimitExceeded"

    hot = [MAX_SAMPLE_AMPLITUDE + 1.0] * 16
    with raises(MasteringError) as exc:
        mb.process_block([hot])
    assert exc.value.kind == "OutOfRange"

    oversized_ir = [0.0] * (MAX_IR_SAMPLES + 1)
    with raises(MasteringError) as exc:
        ConvolutionReverb(
            48_000.0, 1, [oversized_ir], ConvolutionConfig(block_size=4_096)
        )
    assert exc.value.kind == "LimitExceeded"

    too_many_parts_ir = [0.1] * ((MAX_PARTITIONS + 1) * 64)
    with raises(MasteringError) as exc:
        ConvolutionReverb(
            48_000.0, 1, [too_many_parts_ir], ConvolutionConfig(block_size=64)
        )
    assert exc.value.kind == "LimitExceeded"

    # 16ch x 1M frames x 31 bands fails in O(C) before scanning samples
    geq16 = GraphicEq(48_000.0, MAX_CHANNELS)
    chs16 = [[0.0] * MAX_INPUT_FRAMES for _ in range(MAX_CHANNELS)]
    with raises(MasteringError) as exc:
        geq16.process_block(chs16)
    assert exc.value.kind == "WorkBudgetExceeded"

    # WorkBudget.charge sets _remaining = 0 on exhaustion before raising
    wb = WorkBudget(50)
    wb.charge(10)
    assert wb.remaining() == 40
    with raises(MasteringError) as exc:
        wb.charge(41)
    assert exc.value.kind == "WorkBudgetExceeded"
    assert wb.remaining() == 0
    with raises(MasteringError):
        wb.charge(-1)
    with raises(MasteringError):
        wb.charge(True)  # type: ignore[arg-type]

    # Tight budget zeroes remaining budget before O(C) upfront reject (even with NaNs)
    nan_l = [float("nan")] * 1_024
    nan_r = [float("nan")] * 1_024
    nan_sc = [float("nan")] * 1_024
    tight = WorkBudget(100)
    with raises(MasteringError) as exc:
        mb.process_block_with_budget([nan_l], tight)
    assert exc.value.kind == "WorkBudgetExceeded"
    assert tight.remaining() == 0

    geq2 = GraphicEq(48_000.0, 2)
    with raises(MasteringError) as exc:
        geq2.process_block_with_budget([nan_l, nan_r], tight)
    assert exc.value.kind == "WorkBudgetExceeded"

    ms = MidSideImager(48_000.0)
    with raises(MasteringError) as exc:
        ms.process_block_with_budget([nan_l, nan_r], tight)
    assert exc.value.kind == "WorkBudgetExceeded"

    duck = AutoDuck(48_000.0, 2)
    with raises(MasteringError) as exc:
        duck.process_block_with_budget([nan_l, nan_r], [nan_sc], tight)
    assert exc.value.kind == "WorkBudgetExceeded"

    conv = ConvolutionReverb(48_000.0, 2, [[1.0]], ConvolutionConfig())
    with raises(MasteringError) as exc:
        conv.process_block_with_budget([nan_l, nan_r], tight)
    assert exc.value.kind == "WorkBudgetExceeded"

    with raises(MasteringError) as exc:
        MatchEq.measure_profile_with_budget(48_000.0, [nan_sc], tight)
    assert exc.value.kind == "WorkBudgetExceeded"

    # 16ch x 960k IR fails closed in O(1)
    ir_960k = [0.0] * MAX_IR_SAMPLES
    with raises(MasteringError) as exc:
        ConvolutionReverb(
            48_000.0,
            MAX_CHANNELS,
            [ir_960k] * MAX_CHANNELS,
            ConvolutionConfig(block_size=2_048),
        )
    assert exc.value.kind == "WorkBudgetExceeded"


def test_hostile_sequence_types_inplace_rollback_and_ftz() -> None:
    mb = MultibandCompressor(48_000.0, 2)
    geq = GraphicEq(48_000.0, 2)
    ms = MidSideImager(48_000.0, MidSideImagerConfig(width=1.5, mono_below_hz=120.0))
    duck = AutoDuck(48_000.0, 2)
    conv = ConvolutionReverb(
        48_000.0, 2, [[0.5, -0.25]], ConvolutionConfig(block_size=64)
    )
    lim = LookaheadLimiter(48_000.0, 2)
    peq = ParametricEq(
        48_000.0,
        2,
        [EqBand(True, EqBandType.PEAKING, EqTopology.ZDF_SVF, 1_000.0, 1.0, 3.0)],
    )
    lpeq = LinearPhaseEq(48_000.0, 2, block_size=64)
    dp = DitherProcessor(2)

    # Reject tuples, str, bytes, bytearray, memoryview for mutable inplace blocks
    for bad_seq in (
        (0.1, 0.2),
        "ab",
        b"ab",
        bytearray(b"ab"),
        memoryview(b"ab"),
    ):
        with raises(MasteringError) as exc:
            mb.process_block([bad_seq, [0.1, 0.2]])  # type: ignore[list-item]
        assert exc.value.kind == "ShapeMismatch"
        with raises(MasteringError) as exc:
            geq.process_block([bad_seq, [0.1, 0.2]])  # type: ignore[list-item]
        assert exc.value.kind == "ShapeMismatch"

    # Reject non-writable MutableSequence and preserve internal processor state
    snap_mb = mb.clone()
    ro = _ReadOnlyRejectSeq([0.1, 0.2, 0.3, 0.4])
    ok = [0.1, 0.2, 0.3, 0.4]
    with raises(MasteringError) as exc:
        mb.process_block([ok, ro])
    assert exc.value.kind == "ShapeMismatch"
    assert ok == [0.1, 0.2, 0.3, 0.4]
    assert mb == snap_mb

    # FTZ canonicalization (-0.0 and subnormals -> +0.0)
    tiny = SUBNORMAL_THRESHOLD * 0.1
    l_tiny = [tiny, -0.0, 1.0e-310, tiny]
    r_tiny = [-tiny, -0.0, -1.0e-310, tiny]
    mb.process_block([l_tiny, r_tiny])
    for s in l_tiny + r_tiny:
        assert s == 0.0 and math.copysign(1.0, s) == 1.0

    # Atomic rollback on mid-block NaN & output amplitude > MAX_SAMPLE_AMPLITUDE
    l_bad = [0.25] * 64
    r_bad = [0.25] * 64
    r_bad[63] = float("nan")
    for proc in (mb, geq, ms, conv, lim, peq, lpeq, dp):
        snap = proc.clone() if hasattr(proc, "clone") else None
        orig_l = list(l_bad)
        with raises(MasteringError):
            proc.process_block([l_bad, r_bad])
        assert l_bad == orig_l
        assert math.isnan(r_bad[63])
        if snap is not None and proc in (mb, geq, ms, conv, lim):
            assert proc == snap

    snap_duck = duck.clone()
    with raises(MasteringError):
        duck.process_block([l_bad, r_bad], [[0.5] * 64])
    assert duck == snap_duck

    # Output sample magnitude > MAX_SAMPLE_AMPLITUDE fails closed with atomic rollback
    geq_hot = GraphicEq.with_gains_and_q(48_000.0, 1, [18.0] * NUM_GRAPHIC_BANDS, 4.3)
    eq_buf = [500_000.0] * 128
    eq_snap = geq_hot.clone()
    with raises(MasteringError) as exc:
        geq_hot.process_block([eq_buf])
    assert exc.value.kind == "OutOfRange"
    assert geq_hot == eq_snap
    assert eq_buf == [500_000.0] * 128

    with raises(MasteringError) as exc:
        canonicalize_sample(float("nan"))
    assert exc.value.kind == "NonFiniteOutput"


def test_hostile_warrant_validators() -> None:
    with raises(MasteringError) as exc:
        validate_work_budget(16, 1_048_576, 31)
    assert exc.value.kind == "WorkBudgetExceeded"
    assert validate_work_budget(2, 1_048_576, 31) == 65_011_712

    assert validate_convolver_bounds(960_000, 2_048) is True
    with raises(MasteringError) as exc:
        validate_convolver_bounds(960_000, 64)
    assert exc.value.kind == "LimitExceeded"
    with raises(MasteringError) as exc:
        validate_convolver_bounds(1_024, 100)
    assert exc.value.kind == "OutOfRange"

    assert validate_crossovers_hz(120, 1_200, 6_000, 21_600) is True
    with raises(MasteringError) as exc:
        validate_crossovers_hz(1_200, 1_200, 6_000, 21_600)
    assert exc.value.kind == "OutOfRange"

    assert validate_graphic_gain_cdb(1_800) == 1_800
    with raises(MasteringError):
        validate_graphic_gain_cdb(1_801)

    with raises(MasteringError) as exc:
        validate_multiband_ratio_centi(0)
    assert exc.value.kind == "ZeroDivision"
    assert validate_multiband_ratio_centi(2_000) == 2_000
    with raises(MasteringError):
        validate_multiband_ratio_centi(2_001)

    assert validate_duck_db_centi(4_800) == 4_800
    with raises(MasteringError):
        validate_duck_db_centi(4_801)

    assert validate_ms_width_milli(2_000) == 2_000
    with raises(MasteringError):
        validate_ms_width_milli(2_001)

    assert validate_wet_dry_milli(1_000) == 1_000
    with raises(MasteringError):
        validate_wet_dry_milli(1_001)

    # Negative bounds on Warrant exact-domain helpers & error.py edge cases
    for neg_fn in (
        lambda: validate_input_frames(-1),
        lambda: validate_work_budget(-1, 1, 1),
        lambda: validate_convolver_bounds(-1, 64),
        lambda: validate_crossovers_hz(-1, 100, 1_000, 20_000),
        lambda: validate_multiband_ratio_centi(-1),
        lambda: validate_duck_db_centi(-1),
        lambda: validate_ms_width_milli(-1),
        lambda: validate_wet_dry_milli(-1),
        lambda: begin_block_budget(-1, 1, 0),
        lambda: begin_block_budget(16, 1_048_576, 268_435_456),
    ):
        with raises(MasteringError):
            neg_fn()

    assert verify_biquad_poles(0.5, 0.0) == 0.5
    with raises(MasteringError):
        db_to_linear(10_000.0)
    with raises(MasteringError):
        linear_to_db_floored(float("nan"))
    with raises(MasteringError):
        canonicalize_sample(True)
    with raises(MasteringError):
        canonicalize_sample("bad")
    with raises(MasteringError):
        canonicalize_sample(10**400)
    with raises(MasteringError):
        validate_sequence_bounds("bad", "x")
    with raises(MasteringError):
        validate_sequence_bounds([0.0] * (MAX_INPUT_FRAMES + 1), "x")
    with raises(MasteringError):
        validate_readonly_block_shape(2, None, "bad")
    with raises(MasteringError):
        validate_readonly_block_shape(2, None, [[0.1]])
    with raises(MasteringError):
        validate_readonly_block_shape(None, None, [[0.1], [0.1, 0.2]])


def test_hostile_fft_and_processor_config_errors() -> None:
    # _fft.py hostile inputs
    for fn in (
        lambda: rfft_scalar("bad"),  # type: ignore[arg-type]
        lambda: rfft_scalar([1.0, 2.0, 3.0]),
        lambda: rfft_scalar([1.0, True]),
        lambda: rfft_scalar([1.0, float("nan")]),
        lambda: irfft_scalar("bad", 4),  # type: ignore[arg-type]
        lambda: irfft_scalar([0.0] * 6, 3),
        lambda: irfft_scalar([0.0] * 4, 4),
        lambda: irfft_scalar([0.0, 0.0, True, 0.0, 0.0, 0.0], 4),
        lambda: irfft_scalar([0.0, 0.0, float("nan"), 0.0, 0.0, 0.0], 4),
    ):
        with raises(MasteringError):
            fn()

    # Partial write-back rollback on multi-channel MutableSequence failure
    ro = _ReadOnlyRejectSeq([0.1, 0.2, 0.3, 0.4], fail_at=2)
    ch0 = [0.5, 0.6, 0.7, 0.8]
    mb = MultibandCompressor(48_000.0, 2)
    with raises(MasteringError):
        mb.process_block([ch0, ro])
    assert ch0 == [0.5, 0.6, 0.7, 0.8]
    assert ro[0] == 0.1 and ro[1] == 0.2

    # Config type/bound rejections across all processors
    for bad_call in (
        lambda: MultibandCompressor(48_000.0, 2, "bad"),  # type: ignore[arg-type]
        lambda: MultibandCompressor(
            48_000.0,
            2,
            MultibandConfig(crossover_hz="bad"),  # type: ignore[arg-type]
        ),
        lambda: MultibandCompressor(
            48_000.0,
            2,
            MultibandConfig(crossover_hz=(100.0, 500.0)),  # type: ignore[arg-type]
        ),
        lambda: MultibandCompressor(
            48_000.0,
            2,
            MultibandConfig(bands="bad"),  # type: ignore[arg-type]
        ),
        lambda: MultibandCompressor(
            48_000.0,
            2,
            MultibandConfig(bands=(BandCompressorConfig(),)),  # type: ignore[arg-type]
        ),
        lambda: MultibandCompressor(
            48_000.0,
            2,
            MultibandConfig(
                bands=(  # type: ignore[arg-type]
                    "bad",
                    BandCompressorConfig(),
                    BandCompressorConfig(),
                    BandCompressorConfig(),
                )
            ),
        ),
        lambda: LookaheadLimiter(48_000.0, 2, "bad"),  # type: ignore[arg-type]
        lambda: LookaheadLimiter(
            48_000.0,
            2,
            LookaheadLimiterConfig(link_channels="bad"),  # type: ignore[arg-type]
        ),
        lambda: GraphicEq(48_000.0, 2, gains_db="bad"),  # type: ignore[arg-type]
        lambda: GraphicEq(48_000.0, 2, gains_db=[0.0] * 5),
        lambda: GraphicEq(48_000.0, 2).set_band_gain_db(99, 0.0),
        lambda: GraphicEq(48_000.0, 2).set_gains_db("bad"),  # type: ignore[arg-type]
        lambda: GraphicEq(48_000.0, 2).set_gains_db([0.0] * 5),
        lambda: MatchEq.compute_match_curve("bad", SpectralProfile(), 1, 1.0),  # type: ignore[arg-type]
        lambda: MatchEq.compute_match_curve(
            SpectralProfile((0.0,)), SpectralProfile(), 1, 1.0
        ),
        lambda: MatchEq.compute_match_curve(
            SpectralProfile(), SpectralProfile((0.0,)), 1, 1.0
        ),
        lambda: MatchEq.compute_match_curve(
            SpectralProfile(), SpectralProfile(), 99, 1.0
        ),
        lambda: ParametricEq(48_000.0, 2, "bad"),  # type: ignore[arg-type]
        lambda: ParametricEq(48_000.0, 2, [EqBand()] * 9),
        lambda: ParametricEq(48_000.0, 2, ["bad"]),  # type: ignore[list-item]
        lambda: ParametricEq(
            48_000.0, 2, [EqBand(enabled="bad")]  # type: ignore[arg-type]
        ),
        lambda: ParametricEq(
            48_000.0, 2, [EqBand(band_type="bad")]  # type: ignore[arg-type]
        ),
        lambda: ParametricEq(
            48_000.0, 2, [EqBand(topology="bad")]  # type: ignore[arg-type]
        ),
        lambda: LinearPhaseEq(48_000.0, 2, block_size=100),
        lambda: LinearPhaseEq(48_000.0, 2, gains_db="bad"),  # type: ignore[arg-type]
        lambda: LinearPhaseEq(48_000.0, 2, gains_db=[0.0] * 5),
        lambda: MidSideImager(48_000.0, "bad"),  # type: ignore[arg-type]
        lambda: AutoDuck(48_000.0, 2, "bad"),  # type: ignore[arg-type]
        lambda: ConvolutionReverb(48_000.0, 2, [[1.0]], "bad"),  # type: ignore[arg-type]
        lambda: ConvolutionReverb(
            48_000.0,
            2,
            [[1.0]],
            ConvolutionConfig(ir_gain_norm="bad"),  # type: ignore[arg-type]
        ),
        lambda: ConvolutionReverb(48_000.0, 2, "bad"),  # type: ignore[arg-type]
        lambda: ConvolutionReverb(48_000.0, 2, ["bad"]),  # type: ignore[list-item]
        lambda: ConvolutionReverb(48_000.0, 2, [[1.0], [1.0, 2.0]]),
        lambda: ConvolutionReverb(48_000.0, 2, [[1.0], [1.0], [1.0]]),
        lambda: DitherProcessor(2, "bad"),  # type: ignore[arg-type]
        lambda: DitherProcessor(2, DitherConfig(bit_depth=12)),
        lambda: DitherProcessor(2, DitherConfig(mode="bad")),  # type: ignore[arg-type]
    ):
        with raises(MasteringError):
            bad_call()


def test_hostile_round1_budget_and_dataclass_hardening() -> None:
    """Regression coverage for Round-1 Findings 4, 5, and 6."""
    buf2 = [[0.01] * 16, [0.01] * 16]
    sc2 = [[0.0] * 16, [0.0] * 16]
    mb = MultibandCompressor(48_000.0, 2)
    lim = LookaheadLimiter(48_000.0, 2)
    geq = GraphicEq(48_000.0, 2)
    peq = ParametricEq(48_000.0, 2)
    lpeq = LinearPhaseEq(48_000.0, 2, block_size=64)
    ms = MidSideImager(48_000.0)
    duck = AutoDuck(48_000.0, 2)
    conv = ConvolutionReverb(48_000.0, 2, [[1.0], [1.0]])
    dith = DitherProcessor(2)
    meq = MatchEq(48_000.0, 2)

    # Upfront exhaustion must zero remaining budget across all *_with_budget APIs
    exhaust_calls = (
        lambda wb: mb.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: lim.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: geq.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: MatchEq.measure_profile_with_budget(
            48_000.0, [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: meq.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: peq.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: lpeq.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: ms.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: duck.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], sc2, wb
        ),
        lambda wb: conv.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: dith.process_block_with_budget(
            [list(buf2[0]), list(buf2[1])], wb
        ),
        lambda wb: meq.fit_audio_with_budget(
            [list(buf2[0]), list(buf2[1])],
            [list(buf2[0]), list(buf2[1])],
            1,
            1.0,
            wb,
        ),
    )
    for fn in exhaust_calls:
        wb = WorkBudget(limit=1)
        with raises(MasteringError) as exc:
            fn(wb)
        assert exc.value.kind == "WorkBudgetExceeded"
        assert wb.remaining() == 0

    # MultibandCompressor must account for the limiter pass too (2*16*5 = 160 < 192)
    wb_no_lim = WorkBudget(limit=191)
    with raises(MasteringError) as exc:
        mb.process_block_with_budget([list(buf2[0]), list(buf2[1])], wb_no_lim)
    assert exc.value.kind == "WorkBudgetExceeded"
    assert wb_no_lim.remaining() == 0

    # Finding 5 & 6: dataclass / scalar / biquad hardening
    with raises(MasteringError):
        SpectralProfile(123)  # type: ignore[arg-type]
    with raises(MasteringError):
        MultibandConfig(bands="evil")  # type: ignore[arg-type]
    with raises(MasteringError):
        LimiterTelemetry(True, 0.0, 1.0, 0)  # type: ignore[arg-type]
    with raises(MasteringError):
        MultibandTelemetry((0.0, 0.0, 0.0, 0.0), True, 1.0)  # type: ignore[arg-type]
    with raises(MasteringError):
        AutoDuckTelemetry(True, 0.0)  # type: ignore[arg-type]

    unit = BiquadCoeffs(1.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    st = BiquadState()
    with raises(MasteringError):
        st.process("not_coeffs", 1.0)  # type: ignore[arg-type]
    with raises(MasteringError):
        st.process(unit, True)  # type: ignore[arg-type]

    for bad_type in (True, False, "x"):
        with raises(MasteringError):
            flush_denormal_unchecked(bad_type)  # type: ignore[arg-type]
    for nf in (math.nan, math.inf, -math.inf):
        assert flush_denormal_unchecked(nf) == 0.0
    for bad in (True, False, "x", math.nan, math.inf, -math.inf):
        with raises(MasteringError):
            linear_to_db_floored(bad)  # type: ignore[arg-type]
        with raises(MasteringError):
            BiquadCoeffs(bad, 0.0, 0.0, 0.0, 0.0, 0.0)  # type: ignore[arg-type]


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests with ``Suite``."""
    register_module_tests(suite, "hostile", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
