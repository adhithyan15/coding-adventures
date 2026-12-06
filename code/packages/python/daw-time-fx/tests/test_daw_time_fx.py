"""Unit, parity, and edge-case coverage tests for ``daw_time_fx`` (DAW06)."""

from __future__ import annotations

import math
import sys

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_time_fx import (
    FDN_CHANNELS,
    MAX_CHANNELS,
    SUBNORMAL_THRESHOLD,
    Chorus,
    ChorusConfig,
    DelayMode,
    FdnMatrix,
    FdnReverb,
    FdnReverbConfig,
    Phaser,
    PhaserConfig,
    TapeDelay,
    TapeDelayConfig,
    ThroughZeroFlanger,
    ThroughZeroFlangerConfig,
    TimeFxError,
    flush_denormal,
    validate_feedback,
    validate_nyquist_freq,
    validate_positive_bounded,
    validate_range,
    validate_sample_rate,
)
from daw_time_fx.chorus import _average_taps
from daw_time_fx.error import (
    RingDelayLine,
    convex_mix,
    hermite_interp,
)
from daw_time_fx.reverb import _apply_unitary_matrix, _tap_channel_output

F64_MAX = sys.float_info.max


def _gcd(a: int, b: int) -> int:
    while b != 0:
        a, b = b, a % b
    return a


def test_tape_delay_stereo_and_ping_pong_impulse_decay() -> None:
    sr = 1_000.0
    stereo = TapeDelay(
        sr,
        2,
        TapeDelayConfig(
            mode=DelayMode.STEREO,
            delay_seconds=0.01,
            right_delay_seconds=0.02,
            feedback=0.5,
            damping_hz=450.0,
            wow_flutter_rate_hz=0.0,
            wow_flutter_depth_ms=0.0,
            saturation_drive=0.0,
            mix=1.0,
        ),
    )
    left = [0.0] * 64
    right = [0.0] * 64
    left[0] = 1.0
    stereo.process_block([left, right])
    assert abs(left[10] - 1.0) < 1.0e-12
    assert right == [0.0] * 64

    ping = TapeDelay(
        sr,
        2,
        TapeDelayConfig(
            mode=DelayMode.PingPong,
            delay_seconds=0.01,
            right_delay_seconds=None,
            feedback=0.5,
            damping_hz=450.0,
            wow_flutter_rate_hz=0.0,
            wow_flutter_depth_ms=0.0,
            saturation_drive=0.0,
            mix=1.0,
        ),
    )
    pl = [0.0] * 64
    pr = [0.0] * 64
    pl[0] = 1.0
    ping.process_block([pl, pr])
    assert abs(pl[10] - 1.0) < 1.0e-12
    assert abs(pr[20]) > 0.1


def test_tape_delay_ringdown_energy_decays_monotonically() -> None:
    delay = TapeDelay(
        48_000.0,
        2,
        TapeDelayConfig(
            mode=DelayMode.PING_PONG,
            delay_seconds=0.01,
            feedback=0.995,
            wow_flutter_depth_ms=0.0,
            saturation_drive=1.0,
            mix=1.0,
        ),
    )
    left = [0.9] + [0.0] * 511
    right = [-0.7] + [0.0] * 511
    delay.process_block([left, right])
    prev_energy = delay.total_energy_sq()
    assert prev_energy > 0.0

    for _ in range(8):
        zl = [0.0] * 512
        zr = [0.0] * 512
        delay.process_block([zl, zr])
        next_energy = delay.total_energy_sq()
        assert next_energy <= prev_energy
        prev_energy = next_energy


def test_through_zero_flanger_crosses_zero_and_cancels() -> None:
    sr = 48_000.0
    flanger = ThroughZeroFlanger(
        sr,
        2,
        ThroughZeroFlangerConfig(
            center_delay_ms=2.0,
            depth_ms=1.5,
            rate_hz=10.0,
            feedback=0.0,
            phase_spread=0.0,
            invert=True,
            mix=1.0,
        ),
    )
    saw_neg = False
    saw_pos = False
    for _ in range(30):
        buf_l = [0.5] * 256
        buf_r = [0.5] * 256
        flanger.process_block([buf_l, buf_r])
        rel = flanger.current_relative_delay_samples(0)
        if rel < -1.0:
            saw_neg = True
        if rel > 1.0:
            saw_pos = True
    assert saw_neg and saw_pos

    cancel = ThroughZeroFlanger(
        sr,
        1,
        ThroughZeroFlangerConfig(
            center_delay_ms=2.0,
            depth_ms=0.0,
            rate_hz=0.0,
            feedback=0.0,
            phase_spread=0.0,
            invert=True,
            mix=1.0,
        ),
    )
    sig = [math.sin(2.0 * math.pi * 440.0 * float(n) / sr) for n in range(512)]
    cancel.process_block([sig])
    assert all(s == 0.0 for s in sig)


def test_phaser_stages_and_chorus_voices_produce_clean_output() -> None:
    sr = 48_000.0
    chorus = Chorus(sr, 2, ChorusConfig())
    phaser = Phaser(sr, 2, PhaserConfig())
    left = [0.5 * math.sin(2.0 * math.pi * 330.0 * float(n) / sr) for n in range(512)]
    right = left.copy()
    chorus.process_block([left, right])
    phaser.process_block([left, right])
    assert all(math.isfinite(s) for s in left)
    assert all(math.isfinite(s) for s in right)


def test_fdn_reverb_primes_coprime_and_lyapunov_decay() -> None:
    for matrix in (FdnMatrix.Hadamard, FdnMatrix.Householder):
        rev = FdnReverb(
            48_000.0,
            2,
            FdnReverbConfig(
                matrix=matrix,
                rt60_seconds=1.5,
                room_size=1.0,
                pre_delay_ms=0.0,
                mix=1.0,
            ),
        )
        lens = rev.delay_lengths()
        for i in range(FDN_CHANNELS):
            for j in range(i + 1, FDN_CHANNELS):
                assert lens[i] != lens[j]
                assert _gcd(lens[i], lens[j]) == 1
        assert all(
            g < 1.0 and (g == 0.0 or g >= SUBNORMAL_THRESHOLD)
            for g in rev.line_gains()
        )

        left = [1.0] + [0.0] * 255
        right = [-0.5] + [0.0] * 255
        rev.process_block([left, right])
        prev_v = rev.tank_energy()
        assert prev_v > 0.0
        for _ in range(32):
            zl = [0.0] * 128
            zr = [0.0] * 128
            rev.process_block([zl, zr])
            next_v = rev.tank_energy()
            assert next_v <= prev_v + 1.0e-12
            prev_v = next_v
        assert prev_v < 1.0


def test_accessors_set_config_reset_and_equality() -> None:
    delay = TapeDelay(48_000.0, 2)
    assert delay.sample_rate_hz() == 48_000.0
    assert delay.channels() == 2
    assert delay.config() == TapeDelayConfig()
    delay.process_block([[0.5, -0.25], [0.1, 0.2]])
    # Grow buffer via set_config and preserve history, then shrink without growing.
    delay.set_config(TapeDelayConfig(delay_seconds=0.5, feedback=0.2))
    assert delay.config().delay_seconds == 0.5
    delay.set_config(TapeDelayConfig(delay_seconds=0.001, feedback=0.1))
    assert delay.config().delay_seconds == 0.001
    delay.reset()
    assert delay.total_energy_sq() == 0.0
    assert (delay == "other") is False

    chorus = Chorus(44_100.0, 1)
    assert chorus.sample_rate_hz() == 44_100.0
    assert chorus.channels() == 1
    assert chorus.config() == ChorusConfig()
    chorus.process_block([[0.5] * 8])
    chorus.process_block([[]])
    chorus.reset()
    assert (chorus == "other") is False

    flanger = ThroughZeroFlanger(44_100.0, 2)
    assert flanger.sample_rate_hz() == 44_100.0
    assert flanger.channels() == 2
    assert flanger.config() == ThroughZeroFlangerConfig()
    flanger.process_block([[], []])
    flanger.process_block([[0.5] * 8, [0.5] * 8])
    flanger.reset()
    assert (flanger == "other") is False

    phaser = Phaser(44_100.0, 1)
    assert phaser.sample_rate_hz() == 44_100.0
    assert phaser.channels() == 1
    assert phaser.config() == PhaserConfig()
    phaser.process_block([[]])
    phaser.process_block([[0.5] * 8])
    phaser.reset()
    assert (phaser == "other") is False

    reverb = FdnReverb(44_100.0, MAX_CHANNELS)
    assert reverb.sample_rate_hz() == 44_100.0
    assert reverb.channels() == MAX_CHANNELS
    assert reverb.config() == FdnReverbConfig()
    reverb.process_block([[] for _ in range(MAX_CHANNELS)])
    reverb.process_block([[0.1] * 8 for _ in range(MAX_CHANNELS)])
    reverb.reset()
    assert reverb.tank_energy() == 0.0
    assert (reverb == "other") is False


def test_overflow_safe_helpers_and_error_edge_cases() -> None:
    assert convex_mix(1.0, 2.0, 0.0) == 1.0
    assert convex_mix(1.0, 2.0, 1.0) == 2.0
    assert convex_mix(F64_MAX, F64_MAX, 0.5) == F64_MAX
    assert convex_mix(-F64_MAX, -F64_MAX, 0.5) == -F64_MAX
    assert math.isfinite(convex_mix(F64_MAX, -F64_MAX, 0.25))

    assert hermite_interp(-F64_MAX, F64_MAX, F64_MAX, -F64_MAX, 0.5) == F64_MAX
    assert hermite_interp(F64_MAX, -F64_MAX, -F64_MAX, F64_MAX, 0.5) == -F64_MAX
    h_same = hermite_interp(F64_MAX, F64_MAX, F64_MAX, F64_MAX, 0.5)
    assert math.isfinite(h_same) and h_same > 1.0e308
    assert math.isfinite(hermite_interp(F64_MAX, -F64_MAX, F64_MAX, -F64_MAX, 0.3))

    # Zero-delay chorus & flanger path (d < 1.0) and low-sr prime lengths
    c_zero = Chorus(48_000.0, 1, ChorusConfig(base_delay_ms=0.0, depth_ms=0.0))
    c_zero.process_block([[0.25, -0.5, 0.75, 0.0]])
    f_zero = ThroughZeroFlanger(
        48_000.0, 1, ThroughZeroFlangerConfig(center_delay_ms=0.0, depth_ms=0.0)
    )
    f_zero.process_block([[0.25, -0.5, 0.75, 0.0]])
    rev_low = FdnReverb(1.0, 1, FdnReverbConfig(room_size=0.1))
    assert len(rev_low.delay_lengths()) == FDN_CHANNELS

    assert math.isfinite(_average_taps([1.0e295, -1.0e295], 0.5, 1.0e295))

    had = _apply_unitary_matrix(FdnMatrix.HADAMARD, [F64_MAX] * FDN_CHANNELS)
    assert all(math.isfinite(v) for v in had)
    had_neg = _apply_unitary_matrix(FdnMatrix.HADAMARD, [-F64_MAX] * FDN_CHANNELS)
    assert all(math.isfinite(v) for v in had_neg)
    hh = _apply_unitary_matrix(FdnMatrix.HOUSEHOLDER, [F64_MAX] * FDN_CHANNELS)
    assert all(math.isfinite(v) for v in hh)
    assert math.isfinite(_tap_channel_output([F64_MAX] * FDN_CHANNELS, 0))
    assert math.isfinite(_tap_channel_output([-F64_MAX] * FDN_CHANNELS, 0))
    assert math.isfinite(_tap_channel_output([F64_MAX, -F64_MAX] * 4, 15))

    # RingDelayLine commit >= cap path
    line = RingDelayLine(2)
    line.commit_staged([float(i) for i in range(20)])
    assert line.write_idx == 0
    assert (line == "x") is False

    # Validation helpers
    assert validate_sample_rate(48_000.0) == 48_000.0
    assert validate_feedback("fb", 0.5) == 0.5
    assert validate_range("r", 0.5, 0.0, 1.0) == 0.5
    assert validate_nyquist_freq("f", 1_000.0, 48_000.0) == 1_000.0
    assert validate_positive_bounded("p", 1.0, 0.05, 30.0) == 1.0
    assert flush_denormal(1.0e-35) == 0.0

    with raises(TimeFxError):
        validate_positive_bounded("p", 50.0, 0.05, 30.0)
    with raises(TimeFxError):
        RingDelayLine(-1)
    with raises(TimeFxError):
        TapeDelay(48_000.0, -1)
    with raises(TimeFxError):
        Chorus(48_000.0, 2, ChorusConfig(voices=-1))
    with raises(TimeFxError):
        Phaser(48_000.0, 2, PhaserConfig(stages=-1))
    with raises(TimeFxError):
        ThroughZeroFlanger(
            48_000.0, 2, ThroughZeroFlangerConfig(invert="yes")  # type: ignore[arg-type]
        )
    with raises(TimeFxError):
        ThroughZeroFlanger(48_000.0, 2).current_relative_delay_samples(5)
    with raises(TimeFxError):
        TapeDelay(48_000.0, 2, "bad")  # type: ignore[arg-type]
    with raises(TimeFxError):
        TapeDelay(48_000.0, 2).set_config("bad")  # type: ignore[arg-type]
    with raises(TimeFxError):
        TapeDelay(48_000.0, 2, TapeDelayConfig(mode="stereo"))  # type: ignore[arg-type]
    with raises(TimeFxError):
        Chorus(48_000.0, 2, "bad")  # type: ignore[arg-type]
    with raises(TimeFxError):
        ThroughZeroFlanger(48_000.0, 2, "bad")  # type: ignore[arg-type]
    with raises(TimeFxError):
        Phaser(48_000.0, 2, "bad")  # type: ignore[arg-type]
    with raises(TimeFxError):
        FdnReverb(48_000.0, 2, "bad")  # type: ignore[arg-type]
    with raises(TimeFxError):
        FdnReverb(48_000.0, 2, FdnReverbConfig(matrix="bad"))  # type: ignore[arg-type]

    err1 = TimeFxError.non_finite_output()
    err2 = TimeFxError.non_finite_output()
    assert err1 == err2
    assert (err1 == "x") is False

def register_tests(suite: Suite) -> None:
    """Register all daw_time_fx tests into ``suite``."""
    register_module_tests(suite, "daw_time_fx", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
