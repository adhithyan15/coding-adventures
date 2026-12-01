"""Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
CWE-681 resilience, Python bool/huge-int guards, and transactional atomicity.
"""

from __future__ import annotations

import math
import sys
from collections import deque

import pytest

from daw_time_fx import (
    MAX_BLOCK_FRAMES,
    MAX_CHANNELS,
    MAX_DELAY_SECONDS,
    MAX_FEEDBACK,
    MAX_PRE_DELAY_MS,
    MAX_ROOM_SIZE,
    MAX_RT60_SECONDS,
    MAX_SAMPLE_RATE_HZ,
    MAX_STAGES,
    MAX_VOICES,
    NYQUIST_GUARD_RATIO,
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
    seconds_to_samples_checked,
    validate_channels,
    validate_feedback,
    validate_finite,
    validate_positive_bounded,
    validate_range,
)

F64_MAX = sys.float_info.max
NON_FINITES = (math.nan, math.inf, -math.inf)


def test_hostile_cwe_20_non_finite_rejected_across_all_processors() -> None:
    for bad in NON_FINITES:
        with pytest.raises(TimeFxError) as exc_info:
            flush_denormal(bad)
        assert exc_info.value.kind == "NonFiniteOutput"

        with pytest.raises(TimeFxError) as exc_info:
            seconds_to_samples_checked("delay", bad, 48_000.0)
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "delay"

        with pytest.raises(TimeFxError) as exc_info:
            TapeDelay(bad, 2, TapeDelayConfig())
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "sample_rate_hz"

        with pytest.raises(TimeFxError) as exc_info:
            TapeDelay(48_000.0, 2, TapeDelayConfig(delay_seconds=bad))
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "delay_seconds"

        with pytest.raises(TimeFxError) as exc_info:
            TapeDelay(48_000.0, 2, TapeDelayConfig(feedback=bad))
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "feedback"

        with pytest.raises(TimeFxError) as exc_info:
            Chorus(48_000.0, 2, ChorusConfig(depth_ms=bad))
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "depth_ms"

        with pytest.raises(TimeFxError) as exc_info:
            ThroughZeroFlanger(
                48_000.0, 2, ThroughZeroFlangerConfig(center_delay_ms=bad)
            )
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "center_delay_ms"

        with pytest.raises(TimeFxError) as exc_info:
            Phaser(48_000.0, 2, PhaserConfig(min_freq_hz=bad))
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "min_freq_hz"

        with pytest.raises(TimeFxError) as exc_info:
            FdnReverb(48_000.0, 2, FdnReverbConfig(rt60_seconds=bad))
        assert exc_info.value.kind == "NonFiniteInput"
        assert exc_info.value.field == "rt60_seconds"


def test_hostile_python_bool_and_huge_int_rejected() -> None:
    huge = 10**400
    neg_huge = -(10**400)

    for b in (True, False):
        with pytest.raises(TimeFxError):
            validate_finite("x", b)
        with pytest.raises(TimeFxError):
            flush_denormal(b)
        with pytest.raises(TimeFxError):
            validate_channels(b)
        with pytest.raises(TimeFxError):
            TapeDelay(b, 2)  # type: ignore[arg-type]
        with pytest.raises(TimeFxError):
            TapeDelay(48_000.0, b)  # type: ignore[arg-type]
        with pytest.raises(TimeFxError):
            Chorus(48_000.0, 2, ChorusConfig(voices=b))  # type: ignore[arg-type]
        with pytest.raises(TimeFxError):
            Phaser(48_000.0, 2, PhaserConfig(stages=b))  # type: ignore[arg-type]

        delay = TapeDelay(48_000.0, 1)
        buf = [0.0, b]  # type: ignore[list-item]
        with pytest.raises(TimeFxError):
            delay.process_block([buf])

    for big in (huge, neg_huge):
        with pytest.raises(TimeFxError) as exc_info:
            validate_finite("huge_float", big)
        assert exc_info.value.kind == "NonFiniteInput"
        assert str(exc_info.value)

        with pytest.raises(TimeFxError) as exc_info:
            flush_denormal(big)
        assert exc_info.value.kind == "NonFiniteOutput"

        with pytest.raises(TimeFxError) as exc_info:
            validate_channels(big)
        assert str(exc_info.value)

        with pytest.raises(TimeFxError) as exc_info:
            Chorus(48_000.0, 2, ChorusConfig(voices=big))
        assert str(exc_info.value)

        with pytest.raises(TimeFxError) as exc_info:
            Phaser(48_000.0, 2, PhaserConfig(stages=big))
        assert str(exc_info.value)

        delay = TapeDelay(48_000.0, 1)
        with pytest.raises(TimeFxError) as exc_info:
            delay.process_block([[0.0, big]])  # type: ignore[list-item]
        assert exc_info.value.kind == "NonFiniteInput"


def test_hostile_cwe_369_zero_division_and_zero_dimension() -> None:
    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(0.0, 2, TapeDelayConfig())
    assert exc_info.value.kind == "ZeroDivision"
    assert exc_info.value.field == "sample_rate_hz"

    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(48_000.0, 0, TapeDelayConfig())
    assert exc_info.value.kind == "ZeroDimension"
    assert exc_info.value.field == "channels"

    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(48_000.0, 2, TapeDelayConfig(damping_hz=0.0))
    assert exc_info.value.kind == "ZeroDivision"
    assert exc_info.value.field == "damping_hz"

    with pytest.raises(TimeFxError) as exc_info:
        Chorus(48_000.0, 2, ChorusConfig(voices=0))
    assert exc_info.value.kind == "ZeroDimension"
    assert exc_info.value.field == "voices"

    with pytest.raises(TimeFxError) as exc_info:
        Phaser(48_000.0, 2, PhaserConfig(stages=0))
    assert exc_info.value.kind == "ZeroDimension"
    assert exc_info.value.field == "stages"

    with pytest.raises(TimeFxError) as exc_info:
        Phaser(48_000.0, 2, PhaserConfig(min_freq_hz=0.0))
    assert exc_info.value.kind == "ZeroDivision"
    assert exc_info.value.field == "min_freq_hz"

    with pytest.raises(TimeFxError) as exc_info:
        Phaser(48_000.0, 2, PhaserConfig(min_freq_hz=1.0e-309, max_freq_hz=1_000.0))
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "min_freq_hz"

    with pytest.raises(TimeFxError) as exc_info:
        FdnReverb(48_000.0, 2, FdnReverbConfig(rt60_seconds=0.0))
    assert exc_info.value.kind == "ZeroDivision"
    assert exc_info.value.field == "rt60_seconds"


def test_hostile_cwe_400_bounds_and_limits_enforced() -> None:
    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(MAX_SAMPLE_RATE_HZ + 1.0, 2, TapeDelayConfig())
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "sample_rate_hz"

    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(48_000.0, MAX_CHANNELS + 1, TapeDelayConfig())
    assert exc_info.value.kind == "LimitExceeded"
    assert exc_info.value.limit == "MAX_CHANNELS"

    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(48_000.0, 1, TapeDelayConfig(mode=DelayMode.PING_PONG))
    assert exc_info.value.kind == "ShapeMismatch"

    with pytest.raises(TimeFxError) as exc_info:
        TapeDelay(48_000.0, 2, TapeDelayConfig(delay_seconds=MAX_DELAY_SECONDS + 0.01))
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "delay_seconds"

    for bad_fb in (MAX_FEEDBACK + 0.001, -MAX_FEEDBACK - 0.001):
        with pytest.raises(TimeFxError) as exc_info:
            TapeDelay(48_000.0, 2, TapeDelayConfig(feedback=bad_fb))
        assert exc_info.value.kind == "OutOfRange"
        assert exc_info.value.field == "feedback"

    with pytest.raises(TimeFxError) as exc_info:
        Chorus(48_000.0, 2, ChorusConfig(voices=MAX_VOICES + 1))
    assert exc_info.value.kind == "LimitExceeded"
    assert exc_info.value.limit == "MAX_VOICES"

    with pytest.raises(TimeFxError) as exc_info:
        ThroughZeroFlanger(
            48_000.0, 2, ThroughZeroFlangerConfig(center_delay_ms=2.0, depth_ms=2.5)
        )
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "depth_ms"

    with pytest.raises(TimeFxError) as exc_info:
        Phaser(48_000.0, 2, PhaserConfig(stages=MAX_STAGES + 1))
    assert exc_info.value.kind == "LimitExceeded"
    assert exc_info.value.limit == "MAX_STAGES"

    with pytest.raises(TimeFxError) as exc_info:
        Phaser(
            48_000.0, 2, PhaserConfig(max_freq_hz=48_000.0 * NYQUIST_GUARD_RATIO)
        )
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "max_freq_hz"

    with pytest.raises(TimeFxError) as exc_info:
        Phaser(48_000.0, 2, PhaserConfig(min_freq_hz=3_000.0, max_freq_hz=1_000.0))
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "min_freq_hz"

    with pytest.raises(TimeFxError) as exc_info:
        FdnReverb(48_000.0, 2, FdnReverbConfig(rt60_seconds=MAX_RT60_SECONDS + 1.0))
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "rt60_seconds"

    with pytest.raises(TimeFxError) as exc_info:
        FdnReverb(48_000.0, 2, FdnReverbConfig(room_size=MAX_ROOM_SIZE + 0.1))
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "room_size"

    with pytest.raises(TimeFxError) as exc_info:
        FdnReverb(48_000.0, 2, FdnReverbConfig(pre_delay_ms=MAX_PRE_DELAY_MS + 1.0))
    assert exc_info.value.kind == "OutOfRange"
    assert exc_info.value.field == "pre_delay_ms"

    phaser = Phaser(48_000.0, 1, PhaserConfig())
    huge = [0.0] * (MAX_BLOCK_FRAMES + 1)
    with pytest.raises(TimeFxError) as exc_info:
        phaser.process_block([huge])
    assert exc_info.value.kind == "LimitExceeded"
    assert exc_info.value.limit == "MAX_BLOCK_FRAMES"


def test_hostile_cwe_190_681_extreme_finite_samples_and_ftz() -> None:
    with pytest.raises(TimeFxError) as exc_info:
        seconds_to_samples_checked("huge", 1.0e305, 384_000.0)
    assert exc_info.value.kind == "CheckedOverflow"
    assert exc_info.value.field == "huge"

    with pytest.raises(TimeFxError) as exc_info:
        seconds_to_samples_checked("huge_int", 1.0e20, 384_000.0)
    assert exc_info.value.kind == "CheckedOverflow"

    with pytest.raises(TimeFxError) as exc_info:
        seconds_to_samples_checked("over_limit", 100.0, 384_000.0)
    assert exc_info.value.kind == "LimitExceeded"
    assert exc_info.value.limit == "MAX_DELAY_SAMPLES"

    with pytest.raises(TimeFxError) as exc_info:
        seconds_to_samples_checked("neg", -0.1, 48_000.0)
    assert exc_info.value.kind == "OutOfRange"

    # Subnormals and -0.0 flush strictly to +0.0.
    delay = TapeDelay(48_000.0, 2, TapeDelayConfig())
    dl = [-0.0, 1.0e-35, -1.0e-320, 0.0]
    dr = [1.0e-31, -1.0e-40, -0.0, 0.0]
    delay.process_block([dl, dr])
    for s in dl + dr:
        assert math.copysign(1.0, s) > 0.0
        assert s == 0.0 or abs(s) >= SUBNORMAL_THRESHOLD

    sr = 48_000.0
    delay_sat = TapeDelay(
        sr,
        2,
        TapeDelayConfig(
            mode=DelayMode.PING_PONG,
            delay_seconds=0.001,
            feedback=0.995,
            saturation_drive=1.0,
            mix=0.5,
        ),
    )
    tl = [F64_MAX, -F64_MAX, 1.0e250, -1.0e155]
    tr = [-F64_MAX, F64_MAX, -1.0e250, 1.0e155]
    delay_sat.process_block([tl, tr])
    assert all(math.isfinite(s) for s in tl)
    assert all(math.isfinite(s) for s in tr)

    chorus = Chorus(sr, 2, ChorusConfig(voices=MAX_VOICES, feedback=0.0, mix=0.5))
    cl = [F64_MAX, -F64_MAX, 1.0e250, 0.0]
    cr = [-F64_MAX, F64_MAX, -1.0e250, 0.0]
    chorus.process_block([cl, cr])
    assert all(math.isfinite(s) for s in cl)
    assert all(math.isfinite(s) for s in cr)

    flanger = ThroughZeroFlanger(
        sr, 2, ThroughZeroFlangerConfig(feedback=0.0, mix=0.7)
    )
    fl = [F64_MAX, -F64_MAX, 1.0e250, 0.0]
    fr = [-F64_MAX, F64_MAX, -1.0e250, 0.0]
    flanger.process_block([fl, fr])
    assert all(math.isfinite(s) for s in fl)
    assert all(math.isfinite(s) for s in fr)

    phaser = Phaser(sr, 2, PhaserConfig(stages=MAX_STAGES, feedback=0.995))
    pl = [1.0e155, -1.0e155, 1.0e250, -1.0e250]
    pr = [-1.0e155, 1.0e155, -1.0e250, 1.0e250]
    phaser.process_block([pl, pr])
    assert all(math.isfinite(s) for s in pl)
    assert all(math.isfinite(s) for s in pr)

    reverb = FdnReverb(sr, 2, FdnReverbConfig(matrix=FdnMatrix.HOUSEHOLDER))
    rl = [1.0e155, -1.0e155, 1.0e250, -1.0e250]
    rr = [-1.0e155, 1.0e155, -1.0e250, 1.0e250]
    reverb.process_block([rl, rr])
    assert all(math.isfinite(s) for s in rl)
    assert all(math.isfinite(s) for s in rr)


def test_hostile_transactional_atomicity_across_all_processors() -> None:
    sr = 48_000.0

    # 1. Mid-block NaN leaves buffers and processor state untouched.
    delay = TapeDelay(sr, 2, TapeDelayConfig())
    delay_orig = delay.clone()
    l_buf = [0.25, 0.5, 0.75, 1.0]
    r_buf = [0.25, 0.5, 0.75, math.nan]
    with pytest.raises(TimeFxError) as exc_info:
        delay.process_block([l_buf, r_buf])
    assert exc_info.value.kind == "NonFiniteInput"
    assert exc_info.value.field == "sample"
    assert l_buf == [0.25, 0.5, 0.75, 1.0]
    assert r_buf[:3] == [0.25, 0.5, 0.75]
    assert math.isnan(r_buf[3])
    assert delay == delay_orig

    chorus = Chorus(sr, 2, ChorusConfig())
    chorus_orig = chorus.clone()
    with pytest.raises(TimeFxError):
        chorus.process_block([l_buf, r_buf])
    assert l_buf == [0.25, 0.5, 0.75, 1.0]
    assert chorus == chorus_orig

    flanger = ThroughZeroFlanger(sr, 2, ThroughZeroFlangerConfig())
    flanger_orig = flanger.clone()
    with pytest.raises(TimeFxError):
        flanger.process_block([l_buf, r_buf])
    assert l_buf == [0.25, 0.5, 0.75, 1.0]
    assert flanger == flanger_orig

    phaser = Phaser(sr, 2, PhaserConfig())
    phaser_orig = phaser.clone()
    with pytest.raises(TimeFxError):
        phaser.process_block([l_buf, r_buf])
    assert l_buf == [0.25, 0.5, 0.75, 1.0]
    assert phaser == phaser_orig

    reverb = FdnReverb(sr, 2, FdnReverbConfig())
    reverb_orig = reverb.clone()
    with pytest.raises(TimeFxError):
        reverb.process_block([l_buf, r_buf])
    assert l_buf == [0.25, 0.5, 0.75, 1.0]
    assert reverb == reverb_orig

    # 2. Shape mismatch (channel count, uneven slices, aliasing, immutable)
    short_r = [0.25, 0.5]
    with pytest.raises(TimeFxError) as exc_info:
        reverb.process_block([l_buf, short_r])
    assert exc_info.value.kind == "ShapeMismatch"
    assert l_buf == [0.25, 0.5, 0.75, 1.0]
    assert short_r == [0.25, 0.5]
    assert reverb == reverb_orig

    with pytest.raises(TimeFxError) as exc_info:
        reverb.process_block([l_buf])
    assert exc_info.value.kind == "ShapeMismatch"

    with pytest.raises(TimeFxError) as exc_info:
        reverb.process_block([l_buf, l_buf])
    assert exc_info.value.kind == "ShapeMismatch"

    with pytest.raises(TimeFxError) as exc_info:
        reverb.process_block("not-channels")  # type: ignore[arg-type]
    assert exc_info.value.kind == "ShapeMismatch"

    with pytest.raises(TimeFxError) as exc_info:
        reverb.process_block([(0.0, 0.1), (0.0, 0.1)])  # type: ignore[list-item]
    assert exc_info.value.kind == "ShapeMismatch"

    # 3. Mid-block NonFiniteOutput rolls back completely.
    lin_delay = TapeDelay(
        1_000.0,
        1,
        TapeDelayConfig(
            delay_seconds=0.002,
            feedback=0.995,
            damping_hz=450.0,
            wow_flutter_depth_ms=0.0,
            saturation_drive=0.0,
            mix=1.0,
        ),
    )
    seed = [0.1, 0.2, 0.3, 0.4]
    lin_delay.process_block([seed])
    snap = lin_delay.clone()

    overflow_block = [0.25, F64_MAX, F64_MAX, F64_MAX, F64_MAX, F64_MAX]
    orig_overflow = overflow_block.copy()
    try:
        lin_delay.process_block([overflow_block])
    except TimeFxError as err:
        assert err.kind == "NonFiniteOutput"
        assert overflow_block == orig_overflow
        assert lin_delay == snap

    a = [0.1, -0.2, 0.3, -0.4]
    b = a.copy()
    lin_delay.process_block([a])
    snap.process_block([b])
    assert a == b

    # 4. Full MAX_DELAY_SECONDS allocation succeeds and zero-frame block is a no-op.
    full_delay = TapeDelay.with_max_delay(
        48_000.0, 2, MAX_DELAY_SECONDS, TapeDelayConfig()
    )
    empty_l: list[float] = []
    empty_r: list[float] = []
    full_delay.process_block([empty_l, empty_r])

    # 5. Phaser & FdnReverb mid-block NonFiniteOutput transactional rollback.
    phaser_ov = Phaser(
        48_000.0, 1, PhaserConfig(stages=MAX_STAGES, feedback=0.995)
    )
    phaser_snap = phaser_ov.clone()
    p_ov = [0.5, F64_MAX, F64_MAX, F64_MAX]
    try:
        phaser_ov.process_block([p_ov])
    except TimeFxError as err:
        assert err == TimeFxError.non_finite_output()
        assert p_ov[0] == 0.5
        assert phaser_ov == phaser_snap

    rev_ov = FdnReverb(48_000.0, 1, FdnReverbConfig())
    rev_snap = rev_ov.clone()
    r_ov = [0.25, F64_MAX, F64_MAX, F64_MAX]
    try:
        rev_ov.process_block([r_ov])
    except TimeFxError as err:
        assert err == TimeFxError.non_finite_output()
        assert r_ov[0] == 0.25
        assert rev_ov == rev_snap


def test_regression_energy_decay_overflow_ftz_and_reverb_line_gains_ftz() -> None:
    d_lp = TapeDelay(
        1_000.0,
        2,
        TapeDelayConfig(
            delay_seconds=0.01,
            feedback=0.995,
            damping_hz=490.0,
            wow_flutter_depth_ms=0.0,
            saturation_drive=0.0,
            mix=1.0,
        ),
    )
    imp_l = [1.0] + [0.0] * 9
    imp_r = [0.0] * 10
    d_lp.process_block([imp_l, imp_r])
    prev_e = d_lp.total_energy_sq()
    for _ in range(32):
        zl = [0.0]
        zr = [0.0]
        d_lp.process_block([zl, zr])
        next_e = d_lp.total_energy_sq()
        assert next_e <= prev_e + 1.0e-12
        prev_e = next_e

    d_ping = TapeDelay.with_max_delay(
        48_000.0,
        2,
        MAX_DELAY_SECONDS,
        TapeDelayConfig(
            mode=DelayMode.PING_PONG,
            delay_seconds=0.005,
            feedback=0.995,
            wow_flutter_depth_ms=0.0,
            saturation_drive=0.0,
            mix=1.0,
        ),
    )
    d_ping.process_block([[1.0], [0.0]])
    initial_ping_e = d_ping.total_energy_sq()
    z_l = [0.0] * 48_000
    z_r = [0.0] * 48_000
    d_ping.process_block([z_l, z_r])
    final_ping_e = d_ping.total_energy_sq()
    assert final_ping_e < initial_ping_e

    d_huge = TapeDelay(48_000.0, 1, TapeDelayConfig())
    d_huge.process_block([[1.0e200]])
    e_huge = d_huge.total_energy_sq()
    assert math.isfinite(e_huge) and e_huge <= F64_MAX

    d_tiny = TapeDelay(48_000.0, 1, TapeDelayConfig())
    d_tiny.process_block([[1.0e-20]])
    e_tiny = d_tiny.total_energy_sq()
    assert e_tiny == 0.0 and math.copysign(1.0, e_tiny) > 0.0

    r_huge = FdnReverb(48_000.0, 1, FdnReverbConfig(pre_delay_ms=0.0))
    r_huge.process_block([[1.0e200]])
    re_huge = r_huge.tank_energy()
    assert math.isfinite(re_huge) and re_huge <= F64_MAX

    r_tiny = FdnReverb(48_000.0, 1, FdnReverbConfig(pre_delay_ms=0.0))
    r_tiny.process_block([[1.0e-20]])
    re_tiny = r_tiny.tank_energy()
    assert re_tiny == 0.0 and math.copysign(1.0, re_tiny) > 0.0

    for rt60 in (0.05, 0.185):
        rev = FdnReverb(1.0, 2, FdnReverbConfig(rt60_seconds=rt60))
        for g in rev.line_gains():
            assert 0.0 <= g < 1.0
            assert g == 0.0 or g >= SUBNORMAL_THRESHOLD


def _assert_pos_zero(v: float) -> None:
    assert v == 0.0
    assert math.copysign(1.0, v) > 0.0


def test_regression_deque_rejection_transactional_atomicity() -> None:
    sr = 48_000.0
    processors: list[
        TapeDelay | FdnReverb | Chorus | ThroughZeroFlanger | Phaser
    ] = [
        TapeDelay(sr, 2, TapeDelayConfig()),
        FdnReverb(sr, 2, FdnReverbConfig()),
        Chorus(sr, 2, ChorusConfig()),
        ThroughZeroFlanger(sr, 2, ThroughZeroFlangerConfig()),
        Phaser(sr, 2, PhaserConfig()),
    ]
    for proc in processors:
        proc.process_block([[0.5, -0.25], [0.25, -0.5]])
        snap = proc.clone()
        dq_l = deque([1.0, 0.0])
        dq_r = deque([0.5, -0.5])
        with pytest.raises(TimeFxError) as exc_info:
            proc.process_block([dq_l, dq_r])  # type: ignore[list-item]
        assert exc_info.value.kind == "ShapeMismatch"
        assert list(dq_l) == [1.0, 0.0]
        assert list(dq_r) == [0.5, -0.5]
        assert proc == snap

        # Tuple and bytearray containers also fail atomically before state commit.
        with pytest.raises(TimeFxError) as exc_info:
            proc.process_block([(0.1, 0.2), (0.3, 0.4)])  # type: ignore[list-item]
        assert exc_info.value.kind == "ShapeMismatch"
        assert proc == snap

        with pytest.raises(TimeFxError) as exc_info:
            proc.process_block(
                [bytearray(b"\x01\x02"), bytearray(b"\x03\x04")]  # type: ignore[list-item]
            )
        assert exc_info.value.kind == "ShapeMismatch"
        assert proc == snap


def test_regression_ftz_subnormal_and_neg_zero_canonicalization() -> None:
    sub = 5.0e-324
    neg_sub = -5.0e-324
    neg_zero = -0.0

    # Scalar validators canonicalize -0.0 and |x| < SUBNORMAL_THRESHOLD to +0.0.
    for val in (neg_zero, sub, neg_sub):
        _assert_pos_zero(validate_finite("x", val))
        _assert_pos_zero(validate_feedback("fb", val))
        _assert_pos_zero(validate_range("r", val, -1.0, 1.0))

    _assert_pos_zero(validate_range("r", neg_zero, 0.0, 1.0))
    _assert_pos_zero(validate_range("r", sub, 0.0, 1.0))
    with pytest.raises(TimeFxError) as exc_info:
        validate_range("r", neg_sub, 0.0, 1.0)
    assert exc_info.value.kind == "OutOfRange"

    # validate_positive_bounded rejects -0.0 (ZeroDivision) and subnormals (OutOfRange).
    with pytest.raises(TimeFxError) as exc_info:
        validate_positive_bounded("x", neg_zero, 0.0, 1.0)
    assert exc_info.value.kind == "ZeroDivision"

    for bad_sub in (sub, neg_sub, 0.5 * SUBNORMAL_THRESHOLD):
        with pytest.raises(TimeFxError) as exc_info:
            validate_positive_bounded("x", bad_sub, 0.0, 1.0)
        assert exc_info.value.kind == "OutOfRange"
    assert (
        validate_positive_bounded("x", SUBNORMAL_THRESHOLD, 0.0, 1.0)
        == SUBNORMAL_THRESHOLD
    )

    # Stored processor config fields canonicalize -0.0 and subnormals to +0.0.
    sr = 48_000.0
    delay = TapeDelay(
        sr,
        2,
        TapeDelayConfig(
            delay_seconds=neg_zero,
            right_delay_seconds=sub,
            feedback=neg_sub,
            wow_flutter_rate_hz=sub,
            wow_flutter_depth_ms=neg_zero,
            saturation_drive=sub,
            mix=neg_zero,
        ),
    )
    dcfg = delay.config()
    _assert_pos_zero(dcfg.delay_seconds)
    assert dcfg.right_delay_seconds is not None
    _assert_pos_zero(dcfg.right_delay_seconds)
    _assert_pos_zero(dcfg.feedback)
    _assert_pos_zero(dcfg.wow_flutter_rate_hz)
    _assert_pos_zero(dcfg.wow_flutter_depth_ms)
    _assert_pos_zero(dcfg.saturation_drive)
    _assert_pos_zero(dcfg.mix)

    reverb = FdnReverb(
        sr,
        2,
        FdnReverbConfig(pre_delay_ms=sub, mix=neg_zero),
    )
    rcfg = reverb.config()
    _assert_pos_zero(rcfg.pre_delay_ms)
    _assert_pos_zero(rcfg.mix)

    chorus = Chorus(
        sr,
        2,
        ChorusConfig(
            rate_hz=neg_zero,
            base_delay_ms=sub,
            depth_ms=neg_zero,
            phase_spread=sub,
            feedback=neg_sub,
            mix=neg_zero,
        ),
    )
    ccfg = chorus.config()
    _assert_pos_zero(ccfg.rate_hz)
    _assert_pos_zero(ccfg.base_delay_ms)
    _assert_pos_zero(ccfg.depth_ms)
    _assert_pos_zero(ccfg.phase_spread)
    _assert_pos_zero(ccfg.feedback)
    _assert_pos_zero(ccfg.mix)

    flanger = ThroughZeroFlanger(
        sr,
        2,
        ThroughZeroFlangerConfig(
            center_delay_ms=sub,
            depth_ms=neg_zero,
            rate_hz=sub,
            feedback=neg_sub,
            phase_spread=neg_zero,
            mix=neg_zero,
        ),
    )
    fcfg = flanger.config()
    _assert_pos_zero(fcfg.center_delay_ms)
    _assert_pos_zero(fcfg.depth_ms)
    _assert_pos_zero(fcfg.rate_hz)
    _assert_pos_zero(fcfg.feedback)
    _assert_pos_zero(fcfg.phase_spread)
    _assert_pos_zero(fcfg.mix)

    phaser = Phaser(
        sr,
        2,
        PhaserConfig(
            rate_hz=sub,
            feedback=neg_sub,
            phase_spread=neg_zero,
            mix=neg_zero,
        ),
    )
    pcfg = phaser.config()
    _assert_pos_zero(pcfg.rate_hz)
    _assert_pos_zero(pcfg.feedback)
    _assert_pos_zero(pcfg.phase_spread)
    _assert_pos_zero(pcfg.mix)

    # mix=0.0 dry bypass must never leak -0.0 or subnormals from input samples.
    for proc in (delay, reverb, chorus, flanger, phaser):
        ch_l = [neg_zero, sub, neg_sub, 0.25]
        ch_r = [sub, neg_zero, neg_sub, -0.25]
        proc.process_block([ch_l, ch_r])
        for s in ch_l[:3] + ch_r[:3]:
            _assert_pos_zero(s)
        assert ch_l[3] == 0.25
        assert ch_r[3] == -0.25
