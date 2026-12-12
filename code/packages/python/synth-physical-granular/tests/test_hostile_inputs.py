"""Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674,
CWE-681 resilience and strict transactional error atomicity in
``synth_physical_granular`` (``SYN03``).
"""

from __future__ import annotations

import math
from collections import deque

import pytest

from synth_physical_granular import (
    F64_MAX,
    MAX_BLOCK_FRAMES,
    MAX_BRIDGE_GAIN,
    MAX_DECAY_SECONDS,
    MAX_GLIDE_MS,
    MAX_GRAIN_DENSITY_HZ,
    MAX_GRAIN_DURATION_MS,
    MAX_GRAINS,
    MAX_MODES,
    MAX_PITCH_RATIO,
    MAX_SAMPLE_RATE_HZ,
    MAX_SOURCE_SAMPLES,
    MIN_SAMPLE_RATE_HZ,
    NYQUIST_GUARD_RATIO,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    BidirectionalWaveguide,
    BidirectionalWaveguideConfig,
    FractionalDelayMode,
    GrainInterpolation,
    GrainWindow,
    GranularConfig,
    GranularSynth,
    KarplusStrongConfig,
    KarplusStrongString,
    ModalMode,
    ModalResonator,
    SynthError,
    flush_denormal,
    ms_to_samples_checked,
    validate_range,
)

NON_FINITES: tuple[float, ...] = (math.nan, math.inf, -math.inf)


def assert_hygienic(v: float) -> None:
    assert math.isfinite(v), f"non-finite output {v}"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal output {v:e}"
    assert math.copysign(1.0, v) > 0.0 if v == 0.0 else True


def _dft_mag(sig: list[float], freq: float, sr: float) -> float:
    re = 0.0
    im = 0.0
    for n, x in enumerate(sig):
        ang = 2.0 * math.pi * freq * float(n) / sr
        re += x * math.cos(ang)
        im -= x * math.sin(ang)
    return math.hypot(re, im)


def test_hostile_cwe_20_non_finite_rejected_across_all_processors() -> None:
    valid_src = [0.1, -0.2, 0.3, -0.4]
    for bad in NON_FINITES:
        with pytest.raises(SynthError) as exc:
            flush_denormal(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(SynthError) as exc:
            ms_to_samples_checked("dur", bad, 48_000.0, 1024)
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "dur"

        with pytest.raises(SynthError) as exc:
            KarplusStrongString(bad, KarplusStrongConfig())
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample_rate_hz"

        with pytest.raises(SynthError) as exc:
            KarplusStrongString(48_000.0, KarplusStrongConfig(frequency_hz=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "frequency_hz"

        with pytest.raises(SynthError) as exc:
            KarplusStrongString(48_000.0, KarplusStrongConfig(damping_gain=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "damping_gain"

        with pytest.raises(SynthError) as exc:
            BidirectionalWaveguide(
                48_000.0, BidirectionalWaveguideConfig(bridge_damping_gain=bad)
            )
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "bridge_damping_gain"

        with pytest.raises(SynthError) as exc:
            ModalResonator(48_000.0, [ModalMode(freq_hz=bad)])
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "freq_hz"

        with pytest.raises(SynthError) as exc:
            ModalResonator(48_000.0, [ModalMode(decay_seconds=bad)])
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "decay_seconds"

        with pytest.raises(SynthError) as exc:
            GranularSynth(48_000.0, [bad, 0.0], GranularConfig())
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "source"

        with pytest.raises(SynthError) as exc:
            GranularSynth(
                48_000.0,
                valid_src,
                GranularConfig(window=GrainWindow.Tukey(alpha=bad)),
            )
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "tukey_alpha"

        with pytest.raises(SynthError) as exc:
            GranularSynth(
                48_000.0,
                valid_src,
                GranularConfig(window=GrainWindow.Gaussian(sigma=bad)),
            )
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "gaussian_sigma"


def test_hostile_cwe_369_zero_division_and_zero_dimension() -> None:
    with pytest.raises(SynthError) as exc:
        KarplusStrongString(0.0, KarplusStrongConfig())
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(SynthError) as exc:
        KarplusStrongString(48_000.0, KarplusStrongConfig(frequency_hz=0.0))
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "frequency_hz"

    with pytest.raises(SynthError) as exc:
        BidirectionalWaveguide(
            48_000.0, BidirectionalWaveguideConfig(bridge_cutoff_hz=0.0)
        )
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "bridge_cutoff_hz"

    with pytest.raises(SynthError) as exc:
        ModalResonator(48_000.0, [])
    assert exc.value.kind == "ZeroDimension"
    assert exc.value.field == "modes"

    with pytest.raises(SynthError) as exc:
        ModalResonator(48_000.0, [ModalMode(freq_hz=0.0)])
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "freq_hz"

    with pytest.raises(SynthError) as exc:
        ModalResonator(48_000.0, [ModalMode(decay_seconds=0.0)])
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "decay_seconds"

    with pytest.raises(SynthError) as exc:
        GranularSynth(48_000.0, [], GranularConfig())
    assert exc.value.kind == "ZeroDimension"
    assert exc.value.field == "source"

    with pytest.raises(SynthError) as exc:
        GranularSynth(48_000.0, [0.5], GranularConfig(max_grains=0))
    assert exc.value.kind == "ZeroDimension"
    assert exc.value.field == "max_grains"

    with pytest.raises(SynthError) as exc:
        GranularSynth(48_000.0, [0.5], GranularConfig(grain_duration_ms=0.0))
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "grain_duration_ms"

    with pytest.raises(SynthError) as exc:
        GranularSynth(48_000.0, [0.5], GranularConfig(pitch_ratio=0.0))
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "pitch_ratio"

    with pytest.raises(SynthError) as exc:
        GranularSynth(
            48_000.0,
            [0.5],
            GranularConfig(window=GrainWindow.Gaussian(sigma=0.0)),
        )
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "gaussian_sigma"


def test_hostile_cwe_400_limits_nyquist_and_bridge_stability_enforced() -> None:
    with pytest.raises(SynthError) as exc:
        KarplusStrongString(MAX_SAMPLE_RATE_HZ + 1.0, KarplusStrongConfig())
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(SynthError) as exc:
        KarplusStrongString(
            48_000.0,
            KarplusStrongConfig(frequency_hz=48_000.0 * NYQUIST_GUARD_RATIO),
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "frequency_hz"

    for unity in (
        1.0,
        -1.0,
        MAX_BRIDGE_GAIN + 1.0e-5,
        -MAX_BRIDGE_GAIN - 1.0e-5,
    ):
        with pytest.raises(SynthError) as exc:
            KarplusStrongString(48_000.0, KarplusStrongConfig(damping_gain=unity))
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "damping_gain"

        with pytest.raises(SynthError) as exc:
            BidirectionalWaveguide(
                48_000.0, BidirectionalWaveguideConfig(bridge_damping_gain=unity)
            )
        assert exc.value.kind == "OutOfRange"
        assert exc.value.field == "bridge_damping_gain"

    with pytest.raises(SynthError) as exc:
        KarplusStrongString(48_000.0, KarplusStrongConfig(glide_ms=MAX_GLIDE_MS + 1.0))
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "glide_ms"

    too_many_modes = [ModalMode() for _ in range(MAX_MODES + 1)]
    with pytest.raises(SynthError) as exc:
        ModalResonator(48_000.0, too_many_modes)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_MODES"
    assert exc.value.actual == 65
    assert exc.value.max == 64

    with pytest.raises(SynthError) as exc:
        ModalResonator(
            48_000.0, [ModalMode(freq_hz=48_000.0 * NYQUIST_GUARD_RATIO)]
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "freq_hz"

    with pytest.raises(SynthError) as exc:
        ModalResonator(
            48_000.0, [ModalMode(decay_seconds=MAX_DECAY_SECONDS + 1.0)]
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "decay_seconds"

    with pytest.raises(SynthError) as exc:
        GranularSynth(48_000.0, [0.1], GranularConfig(max_grains=MAX_GRAINS + 1))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_GRAINS"
    assert exc.value.actual == 129
    assert exc.value.max == 128

    with pytest.raises(SynthError) as exc:
        GranularSynth(
            48_000.0,
            [0.1],
            GranularConfig(grain_duration_ms=MAX_GRAIN_DURATION_MS + 1.0),
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "grain_duration_ms"

    with pytest.raises(SynthError) as exc:
        GranularSynth(
            48_000.0,
            [0.1],
            GranularConfig(density_hz=MAX_GRAIN_DENSITY_HZ + 1.0),
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "density_hz"

    with pytest.raises(SynthError) as exc:
        GranularSynth(
            48_000.0, [0.1], GranularConfig(pitch_ratio=MAX_PITCH_RATIO + 1.0)
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "pitch_ratio"

    oversized_source = [0.0] * (MAX_SOURCE_SAMPLES + 1)
    with pytest.raises(SynthError) as exc:
        GranularSynth(48_000.0, oversized_source, GranularConfig())
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SOURCE_SAMPLES"

    gs = GranularSynth(
        48_000.0, [0.2, -0.2], GranularConfig(density_hz=0.0, max_grains=2)
    )
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0)
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0)
    with pytest.raises(SynthError) as exc:
        gs.trigger_grain(0.5, 1.0, 0.0, 1.0)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_GRAINS"

    big_out = [0.0] * (MAX_BLOCK_FRAMES + 1)
    ks = KarplusStrongString(48_000.0, KarplusStrongConfig())
    with pytest.raises(SynthError) as exc:
        ks.process_block(None, big_out)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BLOCK_FRAMES"


def test_hostile_cwe_190_681_extreme_samples_and_no_subnormal_coeffs() -> None:
    modal_min_sr = ModalResonator(
        MIN_SAMPLE_RATE_HZ,
        [
            ModalMode(freq_hz=0.2, decay_seconds=0.001, amplitude=1.0),
            ModalMode(freq_hz=0.25, decay_seconds=0.0097, amplitude=1.0e-31),
        ],
    )
    for r in modal_min_sr.pole_radii():
        assert r < 1.0
        assert r == 0.0 or r >= SUBNORMAL_THRESHOLD

    extreme_src = [F64_MAX, -F64_MAX, F64_MAX, -F64_MAX]
    for interp in (GrainInterpolation.CUBIC_HERMITE, GrainInterpolation.LINEAR):
        gs = GranularSynth(
            48_000.0,
            extreme_src,
            GranularConfig(
                interpolation=interp,
                gain=0.5,
                density_hz=500.0,
                grain_duration_ms=10.0,
            ),
        )
        l_buf = [0.0] * 128
        r_buf = [0.0] * 128
        gs.render_block(l_buf, r_buf)
        for sl, sr_s in zip(l_buf, r_buf, strict=True):
            assert_hygienic(sl)
            assert_hygienic(sr_s)

    ks = KarplusStrongString(48_000.0, KarplusStrongConfig())
    out = [0.0] * 4
    ks.process_block([1.0e200, 0.0, 0.0, 0.0], out)
    e_ks = ks.total_energy_sq()
    assert math.isfinite(e_ks)
    assert e_ks >= SUBNORMAL_THRESHOLD

    modal = ModalResonator(48_000.0, [ModalMode()])
    modal.process_block([1.0e200, 0.0, 0.0, 0.0], out)
    assert math.isfinite(modal.total_energy_sq())

    ks_tiny = KarplusStrongString(48_000.0, KarplusStrongConfig())
    ks_tiny.process_block([1.0e-20, -1.0e-310, -0.0, 1.0e-25], out)
    for s in out:
        assert_hygienic(s)
    assert_hygienic(ks_tiny.total_energy_sq())

    with pytest.raises(SynthError) as exc:
        ms_to_samples_checked("dur", 1.0e305, 48_000.0, U64_MAX)
    assert exc.value.kind == "CheckedOverflow"
    assert exc.value.field == "dur"


def test_hostile_strict_transactional_error_atomicity() -> None:
    sentinel = [42.25, -17.5, 99.125, -3.5]

    ks = KarplusStrongString(
        48_000.0,
        KarplusStrongConfig(fractional_mode=FractionalDelayMode.LAGRANGE_CUBIC),
    )
    ks.pluck(0.5, 77)
    ks_snapshot = ks.clone()

    out = sentinel.copy()
    with pytest.raises(SynthError) as exc:
        ks.process_block([0.1, 0.2, math.nan, 0.4], out)
    assert exc.value.kind == "NonFiniteInput"
    assert exc.value.field == "excitation"
    assert out == sentinel
    assert ks.total_energy_sq() == ks_snapshot.total_energy_sq()

    with pytest.raises(SynthError) as exc:
        ks.process_block_with_freq([440.0, 440.0, 24_000.0, 440.0], None, out)
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "freq_hz_curve"
    assert out == sentinel

    clean_a = [0.0] * 16
    clean_b = [0.0] * 16
    ks.process_block(None, clean_a)
    ks_snapshot.process_block(None, clean_b)
    assert clean_a == clean_b

    wg = BidirectionalWaveguide(48_000.0, BidirectionalWaveguideConfig())
    wg.pluck(0.5, 99)
    wg_snapshot = wg.clone()
    out = sentinel.copy()
    with pytest.raises(SynthError) as exc:
        wg.process_block([0.1, math.inf, 0.0, 0.0], out)
    assert exc.value.kind == "NonFiniteInput"
    assert exc.value.field == "excitation"
    assert out == sentinel
    wg.process_block(None, clean_a)
    wg_snapshot.process_block(None, clean_b)
    assert clean_a == clean_b

    modal = ModalResonator(
        48_000.0, [ModalMode(freq_hz=440.0, decay_seconds=1.0, amplitude=2.0)]
    )
    modal.strike(0.5)
    modal_snapshot = modal.clone()
    out = sentinel.copy()
    with pytest.raises(SynthError) as exc:
        modal.process_block([0.25, F64_MAX, 0.0, 0.0], out)
    assert exc.value.kind == "NonFiniteOutput"
    assert out == sentinel
    assert modal.total_energy_sq() == modal_snapshot.total_energy_sq()
    modal.process_block([0.1] * 16, clean_a)
    modal_snapshot.process_block([0.1] * 16, clean_b)
    assert clean_a == clean_b

    gs = GranularSynth(
        48_000.0,
        [F64_MAX, F64_MAX, F64_MAX, F64_MAX],
        GranularConfig(
            grain_duration_ms=0.2,
            gain=2.0,
            pan=0.0,
            pan_spray=0.0,
            density_hz=1_000.0,
        ),
    )
    gs_snapshot = gs.clone()
    sentinel8 = [42.25, -17.5, 99.125, -3.5, 11.0, -22.0, 33.0, -44.0]
    l_buf = sentinel8.copy()
    r_buf = sentinel8.copy()
    with pytest.raises(SynthError) as exc:
        gs.render_block(l_buf, r_buf)
    assert exc.value.kind == "NonFiniteOutput"
    assert l_buf == sentinel8
    assert r_buf == sentinel8
    assert gs.active_grain_count == gs_snapshot.active_grain_count

    with pytest.raises(SynthError) as exc:
        gs.render_block(l_buf, [0.0] * 3)
    assert exc.value.kind == "ShapeMismatch"
    assert l_buf == sentinel8


def test_regression_waveguide_lagrange_high_freq_and_pick_comb_harmonics() -> None:
    sr = 48_000.0
    wg_20k = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=20_000.0,
            bridge_damping_gain=0.995,
            brightness=1.0,
            fractional_mode=FractionalDelayMode.LAGRANGE_CUBIC,
        ),
    )
    exc_20k = [0.0] * 512
    exc_20k[0] = 1.0
    exc_20k[1] = -0.5
    out_20k = [0.0] * 512
    wg_20k.process_block(exc_20k, out_20k)
    energy_20k = _dft_mag(out_20k[:24], 20_000.0, sr)
    energy_dc = _dft_mag(out_20k[:24], 0.0, sr)
    assert energy_20k > energy_dc * 2.0 and energy_20k > 0.5
    assert any(x < -0.05 for x in out_20k[:16])

    wg_20k_thiran = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=20_000.0,
            bridge_damping_gain=0.995,
            brightness=1.0,
            fractional_mode=FractionalDelayMode.THIRAN_ALLPASS,
        ),
    )
    out_20k_thiran = [0.0] * 512
    wg_20k_thiran.process_block(exc_20k, out_20k_thiran)
    e20k_t = _dft_mag(out_20k_thiran[64:], 20_000.0, sr)
    dc_t = _dft_mag(out_20k_thiran[64:], 0.0, sr)
    assert e20k_t > dc_t * 2.0 and e20k_t > 1.0

    exc_pulse = [1.0] + [0.0] * 511
    wg_p1 = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=240.0, pick_position=0.13, pickup_position=0.17
        ),
    )
    wg_p5 = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=240.0, pick_position=0.5, pickup_position=0.17
        ),
    )
    out_p1 = [0.0] * 512
    out_p5 = [0.0] * 512
    wg_p1.process_block(exc_pulse, out_p1)
    wg_p5.process_block(exc_pulse, out_p5)
    assert out_p1 != out_p5

    wg_p1.reset()
    wg_p1.pluck(1.0, 42)
    pluck_p1 = [0.0] * 2_000
    wg_p1.process_block(None, pluck_p1)
    assert _dft_mag(pluck_p1, 480.0, sr) > _dft_mag(pluck_p1, 240.0, sr) * 0.25

    wg_p5.reset()
    wg_p5.pluck(1.0, 42)
    pluck_p5 = [0.0] * 2_000
    wg_p5.process_block(None, pluck_p5)
    assert _dft_mag(pluck_p5, 480.0, sr) < _dft_mag(pluck_p5, 240.0, sr) * 0.15


def test_regression_extreme_pick_comb_and_granular_unity_overlap() -> None:
    ks = KarplusStrongString(
        100.0,
        KarplusStrongConfig(
            frequency_hz=25.0, damping_gain=0.0, pick_position=0.5
        ),
    )
    extreme_exc = [-F64_MAX, 0.0, F64_MAX, 0.0]
    out = [0.0] * 4
    ks.process_block(extreme_exc, out)
    for s in out:
        assert_hygienic(s)
    ks.pluck_with_excitation(extreme_exc)

    wg = BidirectionalWaveguide(
        100.0,
        BidirectionalWaveguideConfig(
            frequency_hz=25.0, bridge_damping_gain=0.0, pick_position=0.5
        ),
    )
    wg.process_block(extreme_exc, out)
    for s in out:
        assert_hygienic(s)

    gs = GranularSynth(
        48_000.0,
        [F64_MAX] * 4,
        GranularConfig(
            window=GrainWindow.Tukey(alpha=0.0),
            density_hz=0.0,
            gain=1.0,
            pan=-1.0,
            max_grains=16,
        ),
    )
    for _ in range(11):
        gs.trigger_grain(0.5, 1.0, -1.0, 1.0)
    l_buf = [0.0] * 16
    r_buf = [0.0] * 16
    gs.render_block(l_buf, r_buf)
    for sl, sr_s in zip(l_buf, r_buf, strict=True):
        assert_hygienic(sl)
        assert_hygienic(sr_s)
        assert sl == F64_MAX


def test_hostile_python_bool_huge_int_ftz_and_buffer_hygiene() -> None:
    # 1. Reject bool on int/float fields
    for bad_bool in (True, False):
        with pytest.raises(SynthError):
            KarplusStrongString(bad_bool, KarplusStrongConfig())  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            KarplusStrongString(48_000.0, KarplusStrongConfig(frequency_hz=bad_bool))  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            GranularSynth(48_000.0, [0.1], GranularConfig(max_grains=bad_bool))  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            GranularSynth(48_000.0, [0.1], GranularConfig(seed=bad_bool))  # type: ignore[arg-type]

    # 2. Reject huge integers without OverflowError
    huge_int = 1 << 1021
    for huge in (huge_int, -huge_int, 1 << 2000):
        with pytest.raises(SynthError) as exc:
            KarplusStrongString(huge, KarplusStrongConfig())
        assert exc.value.kind == "NonFiniteInput"
        with pytest.raises(SynthError) as exc:
            flush_denormal(huge)
        assert exc.value.kind == "NonFiniteOutput"

    # 3. Bounds check BEFORE FTZ flushing: -5e-324 fails on [0.0, 1.0],
    #    while -0.0 and 5e-324 canonicalize to +0.0.
    with pytest.raises(SynthError) as exc:
        validate_range("pick_position", -5e-324, 0.0, 1.0)
    assert exc.value.kind == "OutOfRange"
    neg_zero_canon = validate_range("pick_position", -0.0, 0.0, 1.0)
    pos_sub_canon = validate_range("pick_position", 5e-324, 0.0, 1.0)
    assert neg_zero_canon == 0.0 and math.copysign(1.0, neg_zero_canon) > 0.0
    assert pos_sub_canon == 0.0 and math.copysign(1.0, pos_sub_canon) > 0.0

    with pytest.raises(SynthError):
        KarplusStrongString(48_000.0, KarplusStrongConfig(pick_position=-5e-324))
    with pytest.raises(SynthError):
        GranularSynth(48_000.0, [0.1], GranularConfig(gain=-5e-324))

    # 4. Reject u64 out-of-range seeds
    gs = GranularSynth(48_000.0, [0.1, -0.1], GranularConfig())
    with pytest.raises(SynthError):
        GranularSynth(48_000.0, [0.1], GranularConfig(seed=-1))
    with pytest.raises(SynthError):
        GranularSynth(48_000.0, [0.1], GranularConfig(seed=U64_MAX + 1))

    # 5. Reject non-list mutable output buffers (deque, tuple, None, str, bytes)
    ks = KarplusStrongString(48_000.0, KarplusStrongConfig())
    wg = BidirectionalWaveguide(48_000.0, BidirectionalWaveguideConfig())
    modal = ModalResonator(48_000.0, [ModalMode()])
    bad_bufs: tuple[object, ...] = (
        deque([0.0, 0.0]),
        (0.0, 0.0),
        None,
        "00",
        b"00",
        bytearray(b"00"),
    )
    for bad_buf in bad_bufs:
        with pytest.raises(SynthError):
            ks.process_block(None, bad_buf)  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            wg.process_block(None, bad_buf)  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            modal.process_block([0.0, 0.0], bad_buf)  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            gs.render_block(bad_buf, [0.0, 0.0])  # type: ignore[arg-type]
        with pytest.raises(SynthError):
            gs.render_block([0.0, 0.0], bad_buf)  # type: ignore[arg-type]

    # 6. Reject aliased left is right (frames > 0) BEFORE mutating self state
    gs.reset()
    gs_snap = gs.clone()
    aliased = [1.0, 2.0, 3.0, 4.0]
    with pytest.raises(SynthError) as exc:
        gs.render_block(aliased, aliased)
    assert exc.value.kind == "ShapeMismatch"
    assert aliased == [1.0, 2.0, 3.0, 4.0]
    assert gs.active_grain_count == gs_snap.active_grain_count
    l1, r1 = [0.0] * 4, [0.0] * 4
    l2, r2 = [0.0] * 4, [0.0] * 4
    gs.render_block(l1, r1)
    gs_snap.render_block(l2, r2)
    assert l1 == l2 and r1 == r2

    # 7. Defensively copy mutable list inputs (source, modes, etc.)
    src_list = [0.5, -0.5, 0.5, -0.5]
    gs_def = GranularSynth(48_000.0, src_list, GranularConfig(density_hz=0.0))
    gs_ref = GranularSynth(
        48_000.0, [0.5, -0.5, 0.5, -0.5], GranularConfig(density_hz=0.0)
    )
    src_list[:] = [math.nan, math.nan, math.nan, math.nan]
    gs_def.trigger_grain(0.5, 1.0, 0.0, 1.0)
    gs_ref.trigger_grain(0.5, 1.0, 0.0, 1.0)
    la, ra = [0.0] * 8, [0.0] * 8
    lb, rb = [0.0] * 8, [0.0] * 8
    gs_def.render_block(la, ra)
    gs_ref.render_block(lb, rb)
    assert la == lb and ra == rb

    mode_list = [ModalMode(freq_hz=440.0, decay_seconds=1.0, amplitude=1.0)]
    modal_def = ModalResonator(48_000.0, mode_list)
    mode_list.clear()
    assert modal_def.mode_count == 1

    # Regression #3: Positive subnormals < 1e-30 rejected on positive/Nyquist bounds
    from synth_physical_granular.error import (
        validate_nyquist_freq,
        validate_positive_bounded,
    )

    with pytest.raises(SynthError) as exc:
        validate_positive_bounded("x", 5e-324, 0.0, 1.0)
    assert exc.value.kind == "OutOfRange"
    with pytest.raises(SynthError) as exc:
        validate_nyquist_freq("f", 5e-324, 48_000.0, 0.0)
    assert exc.value.kind == "OutOfRange"

    # Round-2 Regression #2: validator bounds, non-str field, and GrainWindow guards
    from synth_physical_granular.error import validate_int_range

    for bad_call in (
        lambda: validate_range(None, 1.0, 0.0, 2.0),  # type: ignore[arg-type]
        lambda: validate_range("x", 1.0, math.nan, 2.0),
        lambda: validate_range("x", 1.0, 0.0, None),  # type: ignore[arg-type]
        lambda: validate_range("x", 1.0, 2.0, 1.0),
        lambda: validate_positive_bounded(None, 1.0, 0.1, 2.0),  # type: ignore[arg-type]
        lambda: validate_positive_bounded("x", 1.0, math.nan, 2.0),
        lambda: validate_positive_bounded("x", 1.0, 2.0, 1.0),
        lambda: validate_nyquist_freq(None, 440.0, 48_000.0, 20.0),  # type: ignore[arg-type]
        lambda: validate_nyquist_freq("f", 440.0, 0.0, 20.0),
        lambda: validate_nyquist_freq("f", 440.0, math.nan, 20.0),
        lambda: validate_nyquist_freq("f", 440.0, 48_000.0, math.nan),
        lambda: validate_int_range(None, 1, 0, 2),  # type: ignore[arg-type]
        lambda: validate_int_range("i", 1, True, 2),  # type: ignore[arg-type]
        lambda: GrainWindow().validate(),
        lambda: GrainWindow().eval(0.5),
        lambda: GrainWindow.Tukey(alpha=float("nan")),
        lambda: GrainWindow.Tukey(alpha=1.5),
        lambda: GrainWindow.Gaussian(sigma=0.0),
        lambda: GrainWindow.Gaussian(sigma=-0.5),
    ):
        with pytest.raises(SynthError):
            bad_call()
    # Direct eval with bypassed instance still raises SynthError
    bad_tukey = object.__new__(GrainWindow.Tukey)
    object.__setattr__(bad_tukey, "alpha", float("nan"))
    with pytest.raises(SynthError):
        bad_tukey.eval(0.5)
    bad_gauss = object.__new__(GrainWindow.Gaussian)
    object.__setattr__(bad_gauss, "sigma", 0.0)
    with pytest.raises(SynthError):
        bad_gauss.eval(0.5)
