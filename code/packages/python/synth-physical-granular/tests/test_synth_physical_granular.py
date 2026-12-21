"""Unit tests for ``synth_physical_granular`` (``SYN03``)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from synth_physical_granular import (
    F64_MAX,
    MAX_BRIDGE_GAIN,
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
    SplitMix64,
    SynthError,
    flush_denormal,
    ms_to_samples_checked,
    validate_bridge_gain,
    validate_finite,
    validate_nyquist_freq,
    validate_positive_bounded,
    validate_range,
    validate_sample_rate,
)
from synth_physical_granular.error import (
    ScaledSqAccum,
    convex_mix,
    hermite_interp,
    lagrange_cubic_interp,
)


def _dft_mag(sig: list[float], freq: float, sr: float) -> float:
    re = 0.0
    im = 0.0
    for n, x in enumerate(sig):
        ang = 2.0 * math.pi * freq * float(n) / sr
        re += x * math.cos(ang)
        im -= x * math.sin(ang)
    return math.hypot(re, im)


def test_karplus_strong_thiran_passive_energy_decay_and_tuning() -> None:
    sr = 48_000.0
    ks = KarplusStrongString(
        sr,
        KarplusStrongConfig(
            frequency_hz=440.0,
            damping_gain=0.996,
            brightness=0.5,
            pick_position=0.25,
            fractional_mode=FractionalDelayMode.THIRAN_ALLPASS,
        ),
    )
    assert ks.sample_rate_hz == sr
    assert ks.frequency_hz == 440.0
    assert ks.target_frequency_hz == 440.0
    assert ks.min_frequency_hz > 0.0
    assert abs(ks.thiran_coeff) < 1.0
    assert abs(ks.bridge_gain) < 1.0
    assert 0.0 <= ks.lowpass_pole < 1.0

    ks.pluck(1.0, 0xCAFE_BABE)
    prev_e = ks.total_energy_sq()
    assert prev_e > 0.0
    for _ in range(32):
        out = [0.0]
        ks.process_block(None, out)
        next_e = ks.total_energy_sq()
        assert next_e <= prev_e + 1e-12
        prev_e = next_e

    tail = [0.0] * 4_000
    ks.process_block(None, tail)
    assert ks.total_energy_sq() < prev_e


def test_karplus_strong_pick_position_comb_attenuates_even_harmonics() -> None:
    sr = 48_000.0
    f0 = 240.0
    ks = KarplusStrongString(
        sr,
        KarplusStrongConfig(
            frequency_hz=f0,
            damping_gain=0.999,
            brightness=1.0,
            pick_position=0.5,
        ),
    )
    assert ks.lowpass_pole == 0.0
    ks.pluck(1.0, 42)
    buf = [0.0] * 2_000
    ks.process_block(None, buf)

    fund = _dft_mag(buf, f0, sr)
    h2 = _dft_mag(buf, 2.0 * f0, sr)
    assert fund > 1.0
    assert h2 < fund * 0.25


def test_karplus_strong_controls_glides_and_lagrange_low_delay() -> None:
    sr = 48_000.0
    ks = KarplusStrongString(
        sr,
        KarplusStrongConfig(
            frequency_hz=20_000.0,
            min_frequency_hz=100.0,
            bridge_cutoff_hz=4_000.0,
            fractional_mode=FractionalDelayMode.LAGRANGE_CUBIC,
            glide_ms=10.0,
        ),
    )
    ks.set_pick_position(0.0)
    ks.set_damping_gain(0.99)
    ks.pluck_with_excitation([1.0, -0.5, 0.25, 0.0])
    out = [0.0] * 64
    ks.process_block(None, out)
    assert ks.total_energy_sq() > 0.0

    # Immediate frequency change & pitch bend glide
    ks.set_frequency(440.0, 0.0)
    assert ks.frequency_hz == 440.0
    ks.set_pitch_bend_semitones(440.0, 12.0, 10.0)
    glide_out = [0.0] * 480
    ks.process_block(None, glide_out)
    assert abs(ks.frequency_hz - 880.0) < 1e-6

    # Zero-frame calls are clean no-ops
    ks.process_block(None, [])
    ks.process_block_with_freq([], None, [])

    # External excitation with zero pick_position and per-sample freq curve
    curve = [440.0 + float(i) for i in range(16)]
    exc = [0.5 if i == 0 else 0.0 for i in range(16)]
    curve_out = [0.0] * 16
    ks.process_block_with_freq(curve, exc, curve_out)
    assert any(abs(x) > 0.0 for x in curve_out)

    cloned = ks.clone()
    assert cloned.total_energy_sq() == ks.total_energy_sq()
    ks.reset()
    assert ks.total_energy_sq() == 0.0


def test_bidirectional_waveguide_passive_decay_and_meend_glide() -> None:
    sr = 48_000.0
    wg = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=220.0,
            bridge_damping_gain=0.995,
            nut_reflection_gain=-1.0,
            fractional_mode=FractionalDelayMode.THIRAN_ALLPASS,
        ),
    )
    assert wg.sample_rate_hz == sr
    assert wg.frequency_hz == 220.0
    assert wg.target_frequency_hz == 220.0
    assert wg.bridge_gain == 0.995
    assert wg.nut_reflection_gain == -1.0
    assert 0.0 <= wg.lowpass_pole < 1.0
    assert abs(wg.thiran_coeff) < 1.0

    wg.pluck(1.0, 0x1234_5678)
    prev_e = wg.total_energy_sq()
    assert prev_e > 0.0
    for _ in range(48):
        out = [0.0]
        wg.process_block(None, out)
        next_e = wg.total_energy_sq()
        assert next_e <= prev_e + 1e-12
        prev_e = next_e

    wg.set_pitch_bend_semitones(220.0, 7.0, 25.0)
    glide_buf = [0.0] * 1_200
    wg.process_block(None, glide_buf)
    assert abs(wg.frequency_hz - 220.0 * (2.0 ** (7.0 / 12.0))) < 1e-6
    assert all(math.isfinite(s) for s in glide_buf)

    # Zero-glide frequency set, clone, reset, zero-frame no-ops
    wg.set_frequency(330.0, 0.0)
    assert wg.frequency_hz == 330.0
    wg.process_block(None, [])
    wg.process_block_with_freq([], None, [])
    wg_copy = wg.clone()
    assert wg_copy.total_energy_sq() == wg.total_energy_sq()
    wg.reset()
    assert wg.total_energy_sq() == 0.0


def test_bidirectional_waveguide_brightness_one_and_cutoff() -> None:
    sr = 48_000.0
    wg = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=240.0,
            min_frequency_hz=60.0,
            brightness=1.0,
            bridge_cutoff_hz=None,
            pick_position=0.0,
            fractional_mode=FractionalDelayMode.LAGRANGE_CUBIC,
        ),
    )
    assert wg.lowpass_pole == 0.0
    exc = [1.0, 0.0, 0.0, 0.0]
    out = [0.0] * 4
    wg.process_block(exc, out)
    assert wg.total_energy_sq() > 0.0

    wg_lp = BidirectionalWaveguide(
        sr,
        BidirectionalWaveguideConfig(
            frequency_hz=20_000.0,
            bridge_cutoff_hz=8_000.0,
            fractional_mode=FractionalDelayMode.THIRAN_ALLPASS,
        ),
    )
    assert 0.0 < wg_lp.lowpass_pole <= MAX_BRIDGE_GAIN


def test_modal_resonator_strict_per_sample_energy_decay() -> None:
    sr = 48_000.0
    modes = [
        ModalMode(freq_hz=220.0, decay_seconds=0.8, amplitude=0.8),
        ModalMode(freq_hz=587.0, decay_seconds=0.4, amplitude=0.5),
        ModalMode(freq_hz=1_240.0, decay_seconds=0.2, amplitude=0.3),
    ]
    modal = ModalResonator(sr, modes)
    assert modal.sample_rate_hz == sr
    assert modal.mode_count == 3
    assert all(r < 1.0 for r in modal.pole_radii())

    modal.strike(1.0)
    prev_e = modal.total_energy_sq()
    assert prev_e > 0.0
    for _ in range(200):
        out = [0.0]
        modal.process_block([0.0], out)
        next_e = modal.total_energy_sq()
        assert next_e < prev_e
        prev_e = next_e

    modal.process_block([], [])
    cloned = modal.clone()
    assert cloned.total_energy_sq() == modal.total_energy_sq()
    modal.reset()
    assert modal.total_energy_sq() == 0.0


def test_granular_synth_deterministic_windows_and_overlap_normalization() -> None:
    sr = 48_000.0
    src = [math.sin(2.0 * math.pi * 330.0 * float(n) / sr) for n in range(4_800)]

    for window in (
        GrainWindow.Hann(),
        GrainWindow.Tukey(alpha=0.5),
        GrainWindow.Gaussian(sigma=0.25),
    ):
        cfg = GranularConfig(
            window=window,
            interpolation=GrainInterpolation.CUBIC_HERMITE,
            density_hz=200.0,
            grain_duration_ms=40.0,
            position_spray=0.15,
            pitch_spray_semitones=3.0,
            pan_spray=0.5,
            gain=1.0,
            seed=0xDEAD_BEEF,
        )
        g1 = GranularSynth(sr, src, cfg)
        g2 = GranularSynth(sr, src, cfg)
        assert g1.sample_rate_hz == sr
        assert g1.source_len == len(src)
        assert g1.config == cfg

        l1 = [0.0] * 2_048
        r1 = [0.0] * 2_048
        l2 = [0.0] * 2_048
        r2 = [0.0] * 2_048
        g1.render_block(l1, r1)
        g2.render_block(l2, r2)
        assert l1 == l2
        assert r1 == r2
        assert any(abs(s) > 0.05 for s in l1)
        assert all(abs(s) <= 1.05 for s in l1 + r1)


def test_granular_synth_setters_edge_branches_and_stereo_wrapper() -> None:
    sr = 48_000.0
    gs = GranularSynth(
        sr,
        [0.75],
        GranularConfig(
            window=GrainWindow.Tukey(alpha=1.0),
            interpolation=GrainInterpolation.LINEAR,
            grain_duration_ms=0.1,
            density_hz=0.0,
            max_grains=4,
        ),
    )
    assert gs.config.window.eval(0.0) == 0.0
    assert gs.config.window.eval(0.5) == 1.0
    assert gs.config.window.eval(1.0) == 0.0

    # Duration=1 sample edge branch (u = 0.5) and single-sample source
    gs.set_config(
        GranularConfig(
            window=GrainWindow.HANN,
            grain_duration_ms=0.01 * 10.0,  # 0.1 ms -> ~5 samples
            density_hz=0.0,
            max_grains=4,
        )
    )
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0)
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0)
    gs.trigger_grain(0.5, 1.0, 0.0, 1.0)
    assert gs.active_grain_count == 3

    # Truncating max_grains via set_config
    gs.set_config(GranularConfig(density_hz=0.0, max_grains=2))
    assert gs.active_grain_count == 2

    l_buf = [0.0] * 8
    r_buf = [0.0] * 8
    gs.render_stereo([l_buf, r_buf])
    assert any(abs(x) > 0.0 for x in l_buf)

    # Zero-frame render and clone/reset/set_source
    gs.render_block([], [])
    gs_copy = gs.clone()
    assert gs_copy.active_grain_count == gs.active_grain_count
    gs.reset()
    assert gs.active_grain_count == 0
    gs.set_source([0.1, 0.2, 0.3, 0.4])
    assert gs.source_len == 4


def test_error_helpers_and_math_primitives() -> None:
    assert flush_denormal(-0.0) == 0.0
    assert math.copysign(1.0, flush_denormal(-0.0)) > 0.0
    assert flush_denormal(5e-324) == 0.0
    assert validate_finite("x", 1e-31) == 0.0
    assert validate_range("u", -0.0, 0.0, 1.0) == 0.0
    assert validate_sample_rate(48_000.0) == 48_000.0
    assert validate_positive_bounded("p", 0.5, 0.1, 1.0) == 0.5
    assert validate_nyquist_freq("f", 440.0, 48_000.0, 1.0) == 440.0
    assert validate_bridge_gain("g", 0.5) == 0.5
    assert ms_to_samples_checked("d", 10.0, 48_000.0, 1_000) == 480

    # Extreme interpolation checks
    assert convex_mix(F64_MAX, F64_MAX, 0.5) == F64_MAX
    assert convex_mix(-F64_MAX, -F64_MAX, 0.5) == -F64_MAX
    assert convex_mix(1.0, 2.0, -0.5) == 1.0
    assert convex_mix(1.0, 2.0, 1.5) == 2.0
    assert hermite_interp(1.0, 1.0, 1.0, 1.0, 0.5) == 1.0
    assert math.isclose(
        lagrange_cubic_interp(F64_MAX, F64_MAX, F64_MAX, F64_MAX, 0.5),
        F64_MAX,
        rel_tol=1e-15,
    )
    assert (
        lagrange_cubic_interp(-F64_MAX, F64_MAX, F64_MAX, -F64_MAX, 0.5) == F64_MAX
    )
    assert (
        lagrange_cubic_interp(F64_MAX, -F64_MAX, -F64_MAX, F64_MAX, 0.5) == -F64_MAX
    )

    # Extra coverage for modal extreme rotation scaling and stereo validation
    modal_ext = ModalResonator(
        48_000.0, [ModalMode(freq_hz=440.0, decay_seconds=1.0, amplitude=1.0)]
    )
    ext_out = [0.0, 0.0]
    modal_ext.process_block([F64_MAX, 0.0], ext_out)
    assert all(math.isfinite(x) for x in ext_out)

    acc = ScaledSqAccum()
    assert acc.finish() == 0.0
    acc.add_weighted_sq(1.0, 0.0)
    acc.add_weighted_sq(1.0, 1e-20)
    assert acc.finish() == 0.0
    acc.add_weighted_sq(1.0, 1e200)
    assert acc.finish() == F64_MAX

    rng = SplitMix64(123)
    assert 0.0 <= rng.next_unit() < 1.0
    assert -1.0 <= rng.next_bipolar() < 1.0

    with raises(SynthError) as exc:
        convex_mix(math.nan, 1.0, 0.5)
    assert exc.value.kind == "NonFiniteOutput"


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(
        suite,
        "synth-physical-granular/test_synth_physical_granular",
        globals(),
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
