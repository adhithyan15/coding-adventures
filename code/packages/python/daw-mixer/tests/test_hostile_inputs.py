"""Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681,
and CWE-835 resilience plus atomic error non-mutation in ``daw_mixer`` (`DAW02`).
"""

from __future__ import annotations

import math

import pytest

from daw_mixer import (
    F32_MAX,
    F64_MAX,
    I16_MAX,
    I16_MIN,
    MAX_AUTOMATION_POINTS,
    MAX_BLOCK_FRAMES,
    MAX_BUSES,
    MAX_CHANNELS,
    MAX_GAIN_DB,
    MAX_GAIN_LINEAR,
    MAX_LOOKAHEAD_SECONDS,
    MAX_RELEASE_SECONDS,
    MAX_SAMPLE_RATE_HZ,
    MAX_SENDS,
    MAX_STRIPS,
    MIN_GAIN_DB,
    MIN_RELEASE_SECONDS,
    U64_MAX,
    AudioBlock,
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    AuxSend,
    ChannelStrip,
    MeterDetector,
    MixerError,
    SafetyLimiter,
    SafetyLimiterConfig,
    SoloMode,
    StudioMixer,
    checked_sample_count,
    constant_power_gains,
    db_to_linear,
    f64_to_f32_audio,
    f64_to_f32_finite,
    f64_to_i16_pcm,
    flush_denormal,
    linear_to_db,
    validate_i16,
    validate_i64,
    validate_u32,
    validate_u64,
)

NON_FINITES: tuple[float, ...] = (
    float("nan"),
    float("inf"),
    float("-inf"),
)


def _is_canonical_zero(x: float) -> bool:
    return x == 0.0 and math.copysign(1.0, x) == 1.0


def test_hostile_cwe_20_non_finite_out_of_range_and_ftz_hygiene() -> None:
    for bad in NON_FINITES:
        with pytest.raises(MixerError) as exc:
            flush_denormal(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(MixerError) as exc:
            AudioBlock(2, 16, bad)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample_rate_hz"

        with pytest.raises(MixerError) as exc:
            AudioBlock.from_channels(48_000.0, [[0.0, bad]])
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample"

        with pytest.raises(MixerError) as exc:
            AudioBlock.from_interleaved_f64(1, 2, 48_000.0, [0.1, bad])
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample"

        with pytest.raises(MixerError) as exc:
            AudioBlock.from_interleaved_f32(1, 2, 48_000.0, [0.0, bad])
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample"

        with pytest.raises(MixerError) as exc:
            db_to_linear(bad)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "gain_db"

        with pytest.raises(MixerError) as exc:
            linear_to_db(bad)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "gain_linear"

        with pytest.raises(MixerError) as exc:
            constant_power_gains(bad)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "pan"

        with pytest.raises(MixerError) as exc:
            AutomationLane(bad)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "default_value"

        with pytest.raises(MixerError) as exc:
            SafetyLimiter(
                2,
                48_000.0,
                SafetyLimiterConfig(ceiling_linear=bad),
            )
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "ceiling_linear"

        for fn in (f64_to_f32_audio, f64_to_f32_finite, f64_to_i16_pcm):
            with pytest.raises(MixerError) as exc:
                fn(bad)
            assert exc.value.kind == "NonFiniteInput"
            assert exc.value.field == "sample"

    # Subnormals and -0.0 flush to canonical +0.0
    subnormals = [-0.0, 1.0e-310, -1.0e-310, 1.0e-35, -1.0e-35]
    for s in subnormals:
        assert _is_canonical_zero(flush_denormal(s))
    blk = AudioBlock.from_channels(48_000.0, [subnormals])
    for v in blk.samples():
        assert _is_canonical_zero(v)

    # Out-of-range domain parameters
    with pytest.raises(MixerError) as exc:
        db_to_linear(MIN_GAIN_DB - 0.1)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "gain_db"

    with pytest.raises(MixerError) as exc:
        db_to_linear(MAX_GAIN_DB + 0.1)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "gain_db"

    for bad_pan in (-1.001, 1.001):
        with pytest.raises(MixerError) as exc:
            constant_power_gains(bad_pan)
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "pan"

    with pytest.raises(MixerError) as exc:
        SafetyLimiter(2, 48_000.0, SafetyLimiterConfig(ceiling_linear=0.0))
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "ceiling_linear"

    with pytest.raises(MixerError) as exc:
        SafetyLimiter(
            2, 48_000.0, SafetyLimiterConfig(release_seconds=MIN_RELEASE_SECONDS * 0.5)
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "release_seconds"

    with pytest.raises(MixerError) as exc:
        SafetyLimiter(
            2, 48_000.0, SafetyLimiterConfig(release_seconds=MAX_RELEASE_SECONDS + 0.5)
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "release_seconds"

    # Non-monotonic automation timestamps rejected
    bad_pts = [
        AutomationPoint(1.0, 0.0, AutomationCurve.LINEAR),
        AutomationPoint(0.999, 1.0, AutomationCurve.LINEAR),
    ]
    with pytest.raises(MixerError) as exc:
        AutomationLane.from_points(0.0, bad_pts)
    assert exc.value.kind == "NonMonotonicTime"
    assert exc.value.index == 1

    lane = AutomationLane(0.0)
    lane.add_point(AutomationPoint(1.0, 0.5, AutomationCurve.LINEAR))
    with pytest.raises(MixerError) as exc:
        lane.add_point(AutomationPoint(0.5, 1.0, AutomationCurve.LINEAR))
    assert exc.value.kind == "NonMonotonicTime"
    assert exc.value.index == 1


def test_hostile_python_bool_and_huge_int_guards() -> None:
    # Reject bools everywhere (Python bool is subclass of int)
    for b in (True, False):
        with pytest.raises(MixerError):
            AudioBlock(b, 4, 48_000.0)  # type: ignore[arg-type]
        with pytest.raises(MixerError):
            AudioBlock(2, b, 48_000.0)  # type: ignore[arg-type]
        with pytest.raises(MixerError):
            AudioBlock(2, 4, b)  # type: ignore[arg-type]
        with pytest.raises(MixerError):
            flush_denormal(b)  # type: ignore[arg-type]
        with pytest.raises(MixerError):
            db_to_linear(b)  # type: ignore[arg-type]
        with pytest.raises(MixerError):
            validate_u64("v", b)
        with pytest.raises(MixerError):
            StudioMixer(2, 4, 48_000.0, b)  # type: ignore[arg-type]

    # Huge ints that raise OverflowError in float(x) fail closed cleanly
    huge = 10**400
    for fn in (
        flush_denormal,
        db_to_linear,
        linear_to_db,
        constant_power_gains,
        f64_to_f32_audio,
        f64_to_f32_finite,
        f64_to_i16_pcm,
    ):
        with pytest.raises(MixerError):
            fn(huge)  # type: ignore[arg-type]
        with pytest.raises(MixerError):
            fn(-huge)  # type: ignore[arg-type]

    with pytest.raises(MixerError) as exc:
        AudioBlock(2, 4, huge)  # type: ignore[arg-type]
    assert exc.value.kind == "NonFiniteInput"

    # Explicit u64/i64/u32/i16 bounds
    for fn, bad_vals in (
        (validate_u64, (-1, U64_MAX + 1)),
        (validate_u32, (-1, 1 << 32)),
        (validate_i64, (-(1 << 63) - 1, 1 << 63)),
        (validate_i16, (I16_MIN - 1, I16_MAX + 1)),
    ):
        for v in bad_vals:
            with pytest.raises(MixerError) as exc:
                fn("v", v)
            assert exc.value.kind == "OutOfRange"


def test_hostile_cwe_369_zero_divisors_and_zero_dimensions_rejected() -> None:
    with pytest.raises(MixerError) as exc:
        AudioBlock(2, 16, 0.0)
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(MixerError) as exc:
        AudioBlock(0, 16, 48_000.0)
    assert exc.value.kind == "ZeroDimension"
    assert exc.value.field == "channels"

    with pytest.raises(MixerError) as exc:
        AudioBlock(2, 0, 48_000.0)
    assert exc.value.kind == "ZeroDimension"
    assert exc.value.field == "frames"

    with pytest.raises(MixerError) as exc:
        linear_to_db(0.0)
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "gain_linear"

    # Equal timestamps in AutomationLane (dt == 0.0) must not divide by zero or emit NaN
    lane = AutomationLane.from_points(
        0.0,
        [
            AutomationPoint(0.5, 0.2, AutomationCurve.LINEAR),
            AutomationPoint(0.5, 0.8, AutomationCurve.EXPONENTIAL),
            AutomationPoint(1.0, 1.0, AutomationCurve.LINEAR),
        ],
    )
    v = lane.value_at_time(0.5)
    assert abs(v - 0.8) < 1e-12


def test_hostile_cwe_190_overflow_safe_sizing_automation_and_rms() -> None:
    assert checked_sample_count(MAX_CHANNELS, MAX_BLOCK_FRAMES) == (
        MAX_CHANNELS * MAX_BLOCK_FRAMES
    )
    with pytest.raises(MixerError) as exc:
        checked_sample_count(U64_MAX, 2)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_CHANNELS"

    with pytest.raises(MixerError) as exc:
        checked_sample_count(U64_MAX + 1, 2)
    assert exc.value.kind == "CheckedOverflow"

    with pytest.raises(MixerError) as exc:
        checked_sample_count(2, U64_MAX + 1)
    assert exc.value.kind == "CheckedOverflow"

    # Opposite extreme finite automation endpoints must not overflow (v1 - v0)
    lane = AutomationLane.from_points(
        0.0,
        [
            AutomationPoint(0.0, -F64_MAX, AutomationCurve.LINEAR),
            AutomationPoint(1.0, F64_MAX, AutomationCurve.LINEAR),
        ],
    )
    mid = lane.value_at_time(0.5)
    assert math.isfinite(mid)

    # Overflow-safe RMS and true-peak on large finite samples
    big = AudioBlock.from_channels(48_000.0, [[1.0e200, -1.0e200]])
    snap = MeterDetector.measure_block(big)
    assert math.isfinite(snap.rms)
    assert abs(snap.rms - 1.0e200) / 1.0e200 < 1e-12


def test_hostile_cwe_400_resource_limits_enforced() -> None:
    with pytest.raises(MixerError) as exc:
        AudioBlock(MAX_CHANNELS + 1, 16, 48_000.0)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_CHANNELS"

    with pytest.raises(MixerError) as exc:
        AudioBlock(2, MAX_BLOCK_FRAMES + 1, 48_000.0)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BLOCK_FRAMES"

    with pytest.raises(MixerError) as exc:
        AudioBlock(2, 16, MAX_SAMPLE_RATE_HZ + 1.0)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(MixerError) as exc:
        StudioMixer(2, 16, 48_000.0, MAX_BUSES + 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BUSES"

    with pytest.raises(MixerError) as exc:
        StudioMixer(2, 16, 48_000.0, 0)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "bus_count"

    with pytest.raises(MixerError) as exc:
        SafetyLimiter(
            2,
            48_000.0,
            SafetyLimiterConfig(lookahead_seconds=MAX_LOOKAHEAD_SECONDS + 0.001),
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "lookahead_seconds"

    mixer = StudioMixer(1, 4, 48_000.0, 2)
    for _ in range(MAX_STRIPS):
        mixer.add_strip(ChannelStrip(0))
    with pytest.raises(MixerError) as exc:
        mixer.add_strip(ChannelStrip(0))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_STRIPS"

    mixer2 = StudioMixer(1, 4, 48_000.0, 2)
    mixer2.add_strip(ChannelStrip(0))
    for _ in range(MAX_SENDS):
        mixer2.add_strip_send(0, AuxSend.new(1, 0.1, False))
    with pytest.raises(MixerError) as exc:
        mixer2.add_strip_send(0, AuxSend.new(1, 0.1, False))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SENDS"

    pts = [
        AutomationPoint(i * 0.001, 0.5, AutomationCurve.LINEAR)
        for i in range(MAX_AUTOMATION_POINTS)
    ]
    lane = AutomationLane.from_points(0.0, pts)
    with pytest.raises(MixerError) as exc:
        lane.add_point(AutomationPoint(100.0, 1.0, AutomationCurve.LINEAR))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_AUTOMATION_POINTS"

    with pytest.raises(MixerError) as exc:
        AutomationLane.from_points(
            0.0,
            [
                AutomationPoint(i * 0.001, 0.5, AutomationCurve.LINEAR)
                for i in range(MAX_AUTOMATION_POINTS + 1)
            ],
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_AUTOMATION_POINTS"


def test_hostile_cwe_674_835_routing_cycles_rejected_and_deep_chain_iterative() -> None:
    mixer = StudioMixer(2, 4, 48_000.0, MAX_BUSES)
    for b in range(1, MAX_BUSES):
        mixer.set_bus_parent(b, b - 1)
    assert len(mixer.topo_order()) == MAX_BUSES

    with pytest.raises(MixerError) as exc:
        mixer.set_bus_parent(5, 5)
    assert exc.value.kind == "CycleDetected"

    with pytest.raises(MixerError) as exc:
        mixer.add_bus_send(5, AuxSend.new(5, 0.5, False))
    assert exc.value.kind == "CycleDetected"

    prev_buses = mixer.buses()
    prev_order = mixer.topo_order()
    with pytest.raises(MixerError) as exc:
        mixer.set_bus_parent(0, MAX_BUSES - 1)
    assert exc.value.kind == "CycleDetected"
    assert mixer.buses() == prev_buses
    assert mixer.topo_order() == prev_order

    with pytest.raises(MixerError) as exc:
        mixer.add_bus_send(1, AuxSend.new(10, 0.5, True))
    assert exc.value.kind == "CycleDetected"
    assert mixer.buses() == prev_buses

    strip = ChannelStrip(MAX_BUSES - 1)
    strip.set_gain_linear(1.0)
    strip.set_pan(-1.0)
    mixer.add_strip(strip)
    inp = AudioBlock.from_channels(48_000.0, [[0.5] * 4, [0.5] * 4])
    out = AudioBlock(2, 4, 48_000.0)
    mixer.process([inp], out)
    assert out.channel(0)[0] > 0.0
    assert math.isfinite(out.channel(0)[0])


def test_hostile_cwe_681_safe_narrowing_clamps_and_rejects_non_finite() -> None:
    f_pos = f64_to_f32_finite(1.0e300)
    assert math.isfinite(f_pos)
    assert f_pos == F32_MAX
    f_neg = f64_to_f32_finite(-1.0e300)
    assert math.isfinite(f_neg)
    assert f_neg == -F32_MAX

    assert f64_to_f32_audio(10.0) == 1.0
    assert f64_to_f32_audio(-10.0) == -1.0
    assert _is_canonical_zero(f64_to_f32_audio(-0.0))

    assert f64_to_i16_pcm(100.0) == I16_MAX
    assert f64_to_i16_pcm(-100.0) == I16_MIN
    assert f64_to_i16_pcm(1.0) == 32_767
    assert f64_to_i16_pcm(-1.0) == -32_768
    assert f64_to_i16_pcm(-0.0) == 0


def test_hostile_atomic_error_paths_never_partially_mutate_outputs() -> None:
    # 1. AudioBlock.accumulate_from preserves dst on overflow / non-finite error
    dst = AudioBlock.from_channels(48_000.0, [[1.0, 2.0]])
    overflow_src = AudioBlock.from_channels(48_000.0, [[1.0, F64_MAX]])
    with pytest.raises(MixerError) as exc:
        dst.accumulate_from(overflow_src, 2.0)
    assert exc.value.kind == "NonFiniteOutput"
    assert dst.channel(0) == [1.0, 2.0]

    # 2. to_interleaved_* preserve out on length mismatch
    blk = AudioBlock.from_channels(48_000.0, [[0.5, -0.5]])
    f32_out = [0.77] * 3
    with pytest.raises(MixerError):
        blk.to_interleaved_f32(f32_out)
    assert f32_out == [0.77] * 3

    i16_out = [1234] * 3
    with pytest.raises(MixerError):
        blk.to_interleaved_i16(i16_out)
    assert i16_out == [1234] * 3

    # 3. AutomationLane.render_block preserves out on error
    lane = AutomationLane(0.5)
    auto_out = [99.0] * 4
    with pytest.raises(MixerError):
        lane.render_block(float("nan"), 48_000.0, auto_out)
    assert auto_out == [99.0] * 4

    # 4. StudioMixer.process preserves out_master when a strip input overflows
    mixer = StudioMixer(2, 4, 48_000.0, 2)
    s0 = ChannelStrip(0)
    s0.set_gain_linear(MAX_GAIN_LINEAR)
    mixer.add_strip(s0)
    bad_input = AudioBlock.from_channels(48_000.0, [[F64_MAX] * 4, [0.0] * 4])
    master_out = AudioBlock.from_channels(48_000.0, [[0.42] * 4, [-0.42] * 4])
    snapshot = master_out.clone()
    with pytest.raises(MixerError):
        mixer.process([bad_input], master_out)
    assert master_out == snapshot


def test_hostile_mixer_global_send_cap_bus_bounds_and_exclusive_solo() -> None:
    mixer = StudioMixer(2, 4, 48_000.0, 2)
    for _ in range(MAX_STRIPS):
        s = ChannelStrip(0)
        s.add_send(AuxSend.new(1, 0.25, False))
        s.add_send(AuxSend.new(1, 0.25, True))
        mixer.add_strip(s)
    assert mixer.total_sends() == MAX_SENDS

    with pytest.raises(MixerError) as exc:
        mixer.add_strip_send(0, AuxSend.new(1, 0.1, False))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SENDS"

    with pytest.raises(MixerError) as exc:
        mixer.add_bus_send(1, AuxSend.new(0, 0.1, False))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SENDS"

    m2 = StudioMixer(2, 4, 48_000.0, 2)
    m2.add_strip(ChannelStrip(0))
    m2.add_strip(ChannelStrip(1))
    with pytest.raises(MixerError) as exc:
        m2.set_strip_target_bus(0, 2)
    assert exc.value.kind == "InvalidRouting"

    with pytest.raises(MixerError) as exc:
        m2.add_strip_send(0, AuxSend.new(2, 0.5, False))
    assert exc.value.kind == "InvalidRouting"

    m2.set_strip_gain_db(0, -6.0)
    m2.set_strip_pan(0, -0.5)
    m2.set_strip_mute(0, False)
    m2.set_strip_polarity_invert(0, False)

    m2.set_strip_solo(0, True, SoloMode.EXCLUSIVE)
    m2.set_strip_solo(1, True, SoloMode.EXCLUSIVE)
    assert not m2.strip(0).is_soloed()
    assert m2.strip(1).is_soloed()


def test_hostile_limiter_enforces_true_peak_ceiling_across_lookahead_modes() -> None:
    patterns = ([0.0, 0.95, 0.95, 0.0], [0.0, 0.0, 0.95, 0.95])
    lookaheads = (0.0, 1.0 / 48_000.0, 0.002)
    ceilings = (1.0, db_to_linear(-1.0))

    for ceiling in ceilings:
        for lookahead_seconds in lookaheads:
            for pattern in patterns:
                blk = AudioBlock.from_channels(48_000.0, [pattern, pattern])
                limiter = SafetyLimiter(
                    2,
                    48_000.0,
                    SafetyLimiterConfig(
                        ceiling_linear=ceiling,
                        lookahead_seconds=lookahead_seconds,
                        release_seconds=0.05,
                    ),
                )
                tel = limiter.process_block(blk)
                assert tel.input_true_peak > 1.0
                assert tel.output_peak <= ceiling + 1e-12

                post = MeterDetector.measure_block(blk)
                assert post.true_peak <= ceiling + 1e-9


def test_hostile_additional_dimension_and_type_validation() -> None:
    # Block dimension mismatches and invalid types
    with pytest.raises(MixerError) as exc:
        AudioBlock.from_channels(48_000.0, [[0.0, 0.0], [0.0]])
    assert exc.value.kind == "DimensionMismatch"

    with pytest.raises(MixerError) as exc:
        AudioBlock.from_interleaved_f64(2, 2, 48_000.0, [0.0, 0.0])
    assert exc.value.kind == "DimensionMismatch"

    with pytest.raises(MixerError) as exc:
        AudioBlock.from_interleaved_f32(2, 2, 48_000.0, [0.0, 0.0])
    assert exc.value.kind == "DimensionMismatch"

    with pytest.raises(MixerError) as exc:
        AudioBlock.from_interleaved_f32(1, 2, 48_000.0, [0.0, 1.0e300])
    assert exc.value.kind == "NonFiniteInput"

    b1 = AudioBlock(2, 4, 48_000.0)
    b2 = AudioBlock(1, 4, 48_000.0)
    b3 = AudioBlock(2, 4, 44_100.0)
    with pytest.raises(MixerError) as exc:
        b1.check_compatible(b2)
    assert exc.value.kind == "DimensionMismatch"
    with pytest.raises(MixerError) as exc:
        b1.check_compatible(b3)
    assert exc.value.kind == "DimensionMismatch"
    with pytest.raises(MixerError) as exc:
        b1.channel(5)
    assert exc.value.kind == "OutOfRange"
    with pytest.raises(MixerError) as exc:
        b1.set_channel(0, [1.0, 2.0])
    assert exc.value.kind == "DimensionMismatch"

    # Strip/Limiter mismatches
    lim = SafetyLimiter(2, 48_000.0)
    with pytest.raises(MixerError) as exc:
        lim.process_block(b2)
    assert exc.value.kind == "DimensionMismatch"
    with pytest.raises(MixerError) as exc:
        lim.process_block(b3)
    assert exc.value.kind == "DimensionMismatch"

    # Mixer wrong strip count / invalid strip index / invalid AuxSend
    m = StudioMixer(2, 4, 48_000.0, 2)
    m.add_strip(ChannelStrip(0))
    with pytest.raises(MixerError) as exc:
        m.process_with_bus_outputs([])
    assert exc.value.kind == "DimensionMismatch"
    with pytest.raises(MixerError) as exc:
        m.strip(9)
    assert exc.value.kind == "OutOfRange"
    with pytest.raises(MixerError) as exc:
        AuxSend.new(MAX_BUSES, 0.5, False)
    assert exc.value.kind == "InvalidRouting"
    with pytest.raises(MixerError) as exc:
        ChannelStrip(MAX_BUSES)
    assert exc.value.kind == "InvalidRouting"

    # Non-sequence / wrong-type guards across constructors and methods
    with pytest.raises(MixerError):
        AudioBlock.from_channels(48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AudioBlock.from_channels(48_000.0, ["bad"])  # type: ignore[list-item]
    with pytest.raises(MixerError):
        AudioBlock.from_interleaved_f64(1, 2, 48_000.0, "ab")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AudioBlock.from_interleaved_f32(1, 2, 48_000.0, "ab")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        b1.set_channel(0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        b1.check_compatible("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        b1.to_interleaved_f64("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        b1.to_interleaved_f32("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        b1.to_interleaved_f32_finite("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        b1.to_interleaved_i16("bad")  # type: ignore[arg-type]

    # Strip / AuxSend / Automation / Limiter / Mixer type and cap checks
    with pytest.raises(MixerError):
        AuxSend.new(0, 0.5, "no")  # type: ignore[arg-type]
    strip = ChannelStrip(0)
    with pytest.raises(MixerError):
        strip.set_mute("no")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        strip.set_solo("no")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        strip.set_polarity_invert("no")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        strip.add_send("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        strip.is_audible("no")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        strip.process_into("bad", False, b1)  # type: ignore[arg-type]
    for _ in range(256):
        strip.add_send(AuxSend.new(0, 0.1, False))
    with pytest.raises(MixerError) as exc:
        strip.add_send(AuxSend.new(0, 0.1, False))
    assert exc.value.kind == "LimitExceeded"

    with pytest.raises(MixerError):
        AutomationLane.from_points(0.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AutomationLane.from_points(0.0, ["bad"])  # type: ignore[list-item]
    with pytest.raises(MixerError):
        AutomationLane.from_points(0.0, [AutomationPoint(0.0, 0.0, "bad")])  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AutomationLane(0.0).render_block(0.0, 48_000.0, "bad")  # type: ignore[arg-type]

    with pytest.raises(MixerError):
        MeterDetector.measure_block("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        SafetyLimiter(2, 48_000.0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        lim.process_block("bad")  # type: ignore[arg-type]

    with pytest.raises(MixerError):
        m.add_strip("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.add_strip_send(0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.set_strip_solo(0, "bad", SoloMode.MULTI)  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.set_strip_solo(0, True, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.set_bus_mute(0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.set_bus_polarity_invert(0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.add_bus_send(0, "bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m.process_with_bus_outputs("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m._validate_block_geometry("bad")  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        m._validate_bus_index(True)
    with pytest.raises(MixerError):
        m._validate_strip_index(True)
    # Strip with > MAX_SENDS rejected by add_strip when mixer already has sends
    m3 = StudioMixer(1, 4, 48_000.0, 2)
    s_full = ChannelStrip(0)
    for _ in range(256):
        s_full.add_send(AuxSend.new(1, 0.1, False))
    m3.add_strip(s_full)
    s_one = ChannelStrip(0)
    s_one.add_send(AuxSend.new(1, 0.1, False))
    with pytest.raises(MixerError) as exc:
        m3.add_strip(s_one)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SENDS"


def test_hostile_bytearray_sequences_rejected() -> None:
    raw = bytearray(b"\x01\x02")
    with pytest.raises(MixerError):
        AudioBlock.from_interleaved_f64(1, 2, 48_000.0, raw)  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AudioBlock.from_interleaved_f32(1, 2, 48_000.0, raw)  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AudioBlock.from_channels(48_000.0, [raw])  # type: ignore[list-item]
    with pytest.raises(MixerError):
        AudioBlock.from_channels(48_000.0, raw)  # type: ignore[arg-type]
    blk = AudioBlock(1, 2, 48_000.0)
    with pytest.raises(MixerError):
        blk.set_channel(0, raw)  # type: ignore[arg-type]
    with pytest.raises(MixerError):
        AutomationLane.from_points(0.0, raw)  # type: ignore[arg-type]
    m = StudioMixer(1, 2, 48_000.0, 1)
    with pytest.raises(MixerError):
        m.process_with_bus_outputs(raw)  # type: ignore[arg-type]


def test_hostile_channel_elements_and_negative_subnormals_rejected() -> None:
    for bad_ch in ([None], [123]):
        with pytest.raises(MixerError):
            AudioBlock.from_channels(48_000.0, bad_ch)  # type: ignore[arg-type]

    strip = ChannelStrip(0)
    with pytest.raises(MixerError):
        strip.set_gain_linear(-5e-324)
    with pytest.raises(MixerError):
        AuxSend.new(0, -5e-324, False)
    with pytest.raises(MixerError):
        SafetyLimiter(2, 48_000.0, SafetyLimiterConfig(lookahead_seconds=-5e-324))
