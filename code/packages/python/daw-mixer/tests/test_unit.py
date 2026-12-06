"""Unit and Rust-parity tests for ``daw_mixer`` (`DAW02`)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_mixer import (
    F32_MAX,
    MAX_AUTOMATION_SECONDS,
    MAX_GAIN_DB,
    MAX_GAIN_LINEAR,
    MAX_RELEASE_SECONDS,
    MAX_SAMPLE_RATE_HZ,
    MIN_GAIN_DB,
    MIN_RELEASE_SECONDS,
    MIN_SAMPLE_RATE_HZ,
    SUBNORMAL_THRESHOLD_F32,
    AudioBlock,
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    AuxSend,
    Bus,
    ChannelStrip,
    MeterDetector,
    MixerError,
    SafetyLimiter,
    SafetyLimiterConfig,
    SoloMode,
    StudioMixer,
    channel_pan_gain,
    constant_power_gains,
    db_to_linear,
    f64_to_f32_audio,
    f64_to_f32_finite,
    f64_to_i16_pcm,
    flush_denormal,
    linear_to_db,
    validate_gain_db,
    validate_gain_linear,
    validate_i16,
    validate_i64,
    validate_pan,
    validate_sample_rate,
    validate_u32,
    validate_u64,
)


def _is_canonical_zero(x: float) -> bool:
    return x == 0.0 and math.copysign(1.0, x) == 1.0


def test_block_roundtrip_and_pan_energy_conservation() -> None:
    blk = AudioBlock.from_channels(48_000.0, [[0.5, -0.5], [0.25, -0.25]])
    assert blk.channels() == 2
    assert blk.frames() == 2
    assert blk.sample_rate_hz() == 48_000.0
    assert blk.sample_count() == 4
    assert blk.samples() == [0.5, -0.5, 0.25, -0.25]

    interleaved = [0.0] * 4
    blk.to_interleaved_f32(interleaved)
    assert interleaved == [0.5, 0.25, -0.5, -0.25]

    recovered = AudioBlock.from_interleaved_f32(2, 2, 48_000.0, interleaved)
    assert recovered == blk

    interleaved_f64 = [0.0] * 4
    blk.to_interleaved_f64(interleaved_f64)
    assert interleaved_f64 == [0.5, 0.25, -0.5, -0.25]
    recovered_f64 = AudioBlock.from_interleaved_f64(2, 2, 48_000.0, interleaved_f64)
    assert recovered_f64 == blk

    interleaved_f32_fin = [0.0] * 4
    blk.to_interleaved_f32_finite(interleaved_f32_fin)
    assert interleaved_f32_fin == [0.5, 0.25, -0.5, -0.25]

    for p in [-1.0, -0.5, 0.0, 0.35, 1.0]:
        left, right = constant_power_gains(p)
        energy = left * left + right * right
        assert abs(energy - 1.0) < 1e-12


def test_block_channel_ops_sanitize_and_equality() -> None:
    blk = AudioBlock.new(3, 2, 48_000.0)
    assert "AudioBlock(" in repr(blk)
    assert blk != "not a block"
    blk.set_channel(0, [0.5, -0.25])
    blk.set_channel(1, [0.125, -0.5])
    assert blk.channel(0) == [0.5, -0.25]
    assert blk.channel(2) == [0.0, 0.0]
    blk.sanitize()

    cloned = blk.clone()
    assert cloned == blk
    cloned.clear()
    assert cloned.samples() == [0.0] * 6

    pcm = [0] * 6
    blk.to_interleaved_i16(pcm)
    assert pcm[0] == f64_to_i16_pcm(0.5)

    # channel_pan_gain mono and odd-channel center handling
    assert channel_pan_gain((1.0, 0.0), 0, 1) == 1.0
    assert abs(channel_pan_gain((1.0, 0.0), 2, 3) - math.sqrt(0.5)) < 1e-12
    assert channel_pan_gain((0.8, 0.6), 0, 3) == 0.8
    assert channel_pan_gain((0.8, 0.6), 1, 3) == 0.6


def test_strip_solo_exclusive_and_multi_with_pre_post_sends() -> None:
    mixer = StudioMixer.new(2, 4, 48_000.0, 3)
    assert mixer.channels() == 2
    assert mixer.frames() == 4
    assert mixer.sample_rate_hz() == 48_000.0

    s0 = ChannelStrip.new(2)
    s0.set_gain_linear(0.5)
    s0.set_pan(-1.0)
    s0.add_send(AuxSend.new(1, 0.25, True))

    s1 = ChannelStrip(2)
    s1.set_gain_linear(1.0)
    s1.set_pan(1.0)
    s1.add_send(AuxSend.new_db(1, -6.020599913279624, False))

    idx0 = mixer.add_strip(s0)
    idx1 = mixer.add_strip(s1)
    assert (idx0, idx1) == (0, 1)

    in0 = AudioBlock.from_channels(48_000.0, [[1.0] * 4, [1.0] * 4])
    in1 = AudioBlock.from_channels(48_000.0, [[0.8] * 4, [0.8] * 4])

    mixer.set_strip_solo(0, True, SoloMode.EXCLUSIVE)
    out = AudioBlock(2, 4, 48_000.0)
    buses = mixer.process_with_bus_outputs([in0, in1])
    mixer.process([in0, in1], out)
    assert buses[0] == out

    assert abs(buses[2].channel(0)[0] - 0.5) < 1e-12
    assert buses[2].channel(1)[0] == 0.0
    assert abs(buses[1].channel(0)[0] - 0.25) < 1e-12
    assert abs(buses[1].channel(1)[0] - 0.25) < 1e-12

    mixer.set_strip_solo(1, True, SoloMode.EXCLUSIVE)
    assert not mixer.strips()[0].is_soloed()
    assert mixer.strips()[1].is_soloed()

    mixer.set_strip_solo(0, True, SoloMode.MULTI)
    assert mixer.strips()[0].is_soloed()
    assert mixer.strips()[1].is_soloed()


def test_strip_polarity_invert_mute_and_db_gain_roundtrip() -> None:
    lin = db_to_linear(-6.0)
    db = linear_to_db(lin)
    assert abs(db - (-6.0)) < 1e-12
    assert validate_gain_db(0.0) == 0.0
    assert validate_gain_linear(1.0) == 1.0
    assert validate_pan(0.0) == 0.0
    assert validate_sample_rate(48_000.0) == 48_000.0

    strip = ChannelStrip(0)
    strip.set_polarity_invert(True)
    strip.set_pan(-1.0)
    assert strip.is_polarity_inverted()
    assert strip.pan() == -1.0
    assert strip.gain_linear() == 1.0
    assert not strip.is_muted()
    assert not strip.is_soloed()
    assert strip.sends() == []

    inp = AudioBlock.from_channels(48_000.0, [[0.5, -0.25]])
    out = AudioBlock(1, 2, 48_000.0)
    strip.process_into(inp, False, out)
    assert out.channel(0) == [-0.5, 0.25]

    # Muted strip clears output
    strip.set_mute(True)
    strip.process_into(inp, False, out)
    assert out.channel(0) == [0.0, 0.0]

    # Zero gain clears output
    strip.set_mute(False)
    strip.set_gain_linear(0.0)
    strip.process_into(inp, False, out)
    assert out.channel(0) == [0.0, 0.0]


def test_bus_config_methods_and_diamond_dag() -> None:
    mixer = StudioMixer(2, 4, 48_000.0, 4)
    mixer.set_bus_parent(3, 1)
    mixer.add_bus_send(3, AuxSend.new(2, 0.5, False))
    mixer.add_bus_send(3, AuxSend.new(2, 0.25, True))
    assert len(mixer.topo_order()) == 4

    mixer.set_bus_gain_linear(1, 0.5)
    mixer.set_bus_gain_db(2, -6.0)
    mixer.set_bus_pan(1, -0.5)
    mixer.set_bus_pan(2, 0.5)
    mixer.set_bus_polarity_invert(1, True)
    mixer.set_bus_mute(2, False)
    mixer.set_bus_limiter(0, SafetyLimiterConfig())

    bus1 = mixer.buses()[1]
    assert isinstance(bus1, Bus)
    assert bus1.gain_linear() == 0.5
    assert bus1.pan() == -0.5
    assert bus1.is_polarity_inverted()
    assert not bus1.is_muted()
    assert bus1.parent_bus() == 0
    assert bus1.limiter() is None
    assert mixer.buses()[0].limiter() is not None
    assert mixer.buses()[3].sends()[0].bus_index == 2
    assert bus1 != "not a bus"

    s = ChannelStrip(3)
    mixer.add_strip(s)
    mixer.set_strip_gain_linear(0, 0.8)
    mixer.set_strip_target_bus(0, 3)

    inp = AudioBlock.from_channels(48_000.0, [[0.5] * 4, [0.5] * 4])
    out = AudioBlock(2, 4, 48_000.0)
    mixer.process([inp], out)
    assert all(math.isfinite(x) for x in out.samples())

    # Mute bus 1 silences its path cleanly, and removing limiter works
    mixer.set_bus_mute(1, True)
    mixer.set_bus_limiter(0, None)
    assert mixer.buses()[0].limiter() is None
    mixer.process([inp], out)
    assert all(math.isfinite(x) for x in out.samples())

    # Cycle rejected atomically
    prev_buses = mixer.buses()
    prev_order = mixer.topo_order()
    with raises(MixerError) as exc_info:
        mixer.set_bus_parent(0, 3)
    assert exc_info.value.kind == "CycleDetected"
    assert mixer.buses() == prev_buses
    assert mixer.topo_order() == prev_order


def test_automation_lane_step_linear_and_exponential_curves() -> None:
    empty_lane = AutomationLane.new(0.25)
    assert empty_lane.default_value() == 0.25
    assert empty_lane.points() == []
    assert empty_lane.value_at_time(1.0) == 0.25

    lane = AutomationLane(0.0)
    lane.add_point(AutomationPoint(0.0, 0.0, AutomationCurve.LINEAR))
    lane.add_point(AutomationPoint(0.5, 1.0, AutomationCurve.STEP))
    lane.add_point(AutomationPoint(1.0, 2.0, AutomationCurve.EXPONENTIAL))
    lane.add_point(AutomationPoint(2.0, 4.0, AutomationCurve.LINEAR))
    lane.add_point(AutomationPoint(3.0, 4.0, AutomationCurve.LINEAR))

    assert len(lane.points()) == 5
    assert abs(lane.value_at_time(0.25) - 0.5) < 1e-12
    assert abs(lane.value_at_time(0.75) - 1.0) < 1e-12
    exp_mid = lane.value_at_time(1.5)
    assert 2.0 < exp_mid < 3.0
    assert lane.value_at_time(2.5) == 4.0
    assert lane.value_at_time(MAX_AUTOMATION_SECONDS) == 4.0

    # Before first point clamps to first point value
    lane_late = AutomationLane.from_points(
        0.0, [AutomationPoint(1.0, 0.75, AutomationCurve.LINEAR)]
    )
    assert lane_late.value_at_time(0.0) == 0.75
    assert lane_late == AutomationLane.from_points(
        0.0, [AutomationPoint(1.0, 0.75, AutomationCurve.LINEAR)]
    )
    assert lane_late != "not a lane"

    block = [0.0] * 4
    lane.render_block(0.0, 4.0, block)
    assert abs(block[0] - 0.0) < 1e-12
    assert abs(block[1] - 0.5) < 1e-12
    assert abs(block[2] - 1.0) < 1e-12
    assert abs(block[3] - 1.0) < 1e-12


def test_meter_and_safety_limiter_behavior_and_reset() -> None:
    silent = AudioBlock(2, 4, 48_000.0)
    snap_silent = MeterDetector.measure_block(silent)
    assert snap_silent.sample_peak == 0.0
    assert snap_silent.rms == 0.0
    assert snap_silent.true_peak == 0.0
    assert snap_silent.sample_peak_dbfs == MIN_GAIN_DB
    assert snap_silent.true_peak_dbfs == MIN_GAIN_DB

    blk = AudioBlock.from_channels(
        48_000.0, [[0.0, 0.95, 0.95, 0.0], [0.0, 0.95, 0.95, 0.0]]
    )
    snap = MeterDetector.measure_block(blk)
    assert abs(snap.sample_peak - 0.95) < 1e-12
    assert snap.true_peak > 1.0
    assert snap.true_peak >= snap.sample_peak

    ceiling = db_to_linear(-1.0)
    limiter = SafetyLimiter.new(
        2,
        48_000.0,
        SafetyLimiterConfig(
            ceiling_linear=ceiling,
            lookahead_seconds=0.0,
            release_seconds=0.05,
        ),
    )
    assert limiter.channels() == 2
    assert limiter.sample_rate_hz() == 48_000.0
    assert limiter.ceiling_linear() == ceiling
    assert limiter.lookahead_frames() == 0

    tel = limiter.process_block(blk)
    assert tel.output_peak <= ceiling + 1e-12
    assert tel.min_gain_applied <= 1.0
    for s in blk.samples():
        assert abs(s) <= ceiling + 1e-12

    post = MeterDetector.measure_block(blk)
    assert post.true_peak <= ceiling + 1e-9

    # Lookahead limiter clone, equality, and reset
    la_limiter = SafetyLimiter(
        2,
        48_000.0,
        SafetyLimiterConfig(
            ceiling_linear=ceiling,
            lookahead_seconds=0.002,
            release_seconds=0.05,
        ),
    )
    assert la_limiter.lookahead_frames() > 0
    la_clone = la_limiter.clone()
    assert la_clone == la_limiter
    assert la_clone != "not a limiter"
    hot = AudioBlock.from_channels(
        48_000.0, [[0.0, 1.5, -1.5, 0.2], [0.0, 1.5, -1.5, 0.2]]
    )
    la_limiter.process_block(hot)
    la_limiter.reset()
    assert la_limiter == la_clone


def test_integer_bounds_and_f32_narrowing_boundaries() -> None:
    assert validate_u64("x", 0) == 0
    assert validate_u32("x", 42) == 42
    assert validate_i64("x", -1) == -1
    assert validate_i16("x", -32768) == -32768
    assert _is_canonical_zero(flush_denormal(-0.0))
    assert _is_canonical_zero(f64_to_f32_audio(1e-25))
    assert f64_to_f32_audio(SUBNORMAL_THRESHOLD_F32) > 0.0
    assert f64_to_f32_finite(F32_MAX) == F32_MAX
    assert MIN_SAMPLE_RATE_HZ == 1.0
    assert MAX_SAMPLE_RATE_HZ == 384_000.0
    assert MAX_GAIN_DB == 24.0
    assert MAX_GAIN_LINEAR == 16.0
    assert MIN_RELEASE_SECONDS == 0.001
    assert MAX_RELEASE_SECONDS == 5.0

def register_tests(suite: Suite) -> None:
    """Register all unit tests into ``suite``."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
