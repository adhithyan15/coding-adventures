"""Unit and acoustic parity tests for ``indian_wind_bowed_reed`` (`IND03`)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from indian_wind_bowed_reed import (
    MAX_BLOCK_SAMPLES,
    MAX_FREQ_HZ,
    MAX_TARAF_STRINGS,
    MAX_VOICES,
    MIN_FREQ_HZ,
    SUBNORMAL_THRESHOLD,
    Bansuri,
    BansuriConfig,
    DcBlocker,
    DroneStop,
    FormantBank,
    FormantFilter,
    FormantSpec,
    Harmonium,
    HarmoniumConfig,
    OnePoleLoss,
    PitchExpression,
    ReedBankMode,
    Sarangi,
    SarangiConfig,
    Shehnai,
    ShehnaiConfig,
    SplitMix64,
    TarafStringConfig,
    TuningSystem,
    WaveguideDelay,
    clamp_derived_freq_hz,
)


def assert_audio_hygienic(buf: list[float]) -> None:
    """Assert samples are finite, in ``[-1, 1]``, non-subnormal, and ``+0.0``."""
    for s in buf:
        assert math.isfinite(s), f"non-finite sample {s}"
        assert -1.0 <= s <= 1.0, f"sample out of [-1, 1]: {s}"
        assert s == 0.0 or abs(s) >= SUBNORMAL_THRESHOLD, f"subnormal sample {s:e}"
        assert math.copysign(1.0, s) > 0.0 or s != 0.0, "negative zero emitted"


def dft_magnitude_at(samples: list[float], freq_hz: float, sr: float) -> float:
    """Compute normalized single-bin DFT magnitude at ``freq_hz``."""
    re = 0.0
    im = 0.0
    step = 2.0 * math.pi * freq_hz / sr
    for n, s in enumerate(samples):
        ang = step * float(n)
        re += s * math.cos(ang)
        im -= s * math.sin(ang)
    return math.hypot(re, im) / float(len(samples))


def peak_freq_in_band(
    samples: list[float], sr: float, f_min: float, f_max: float, steps: int
) -> tuple[float, float]:
    """Scan ``[f_min, f_max]`` over ``steps`` bins to find the peak DFT frequency."""
    best_f = f_min
    best_mag = -1.0
    for i in range(steps + 1):
        f = f_min + (f_max - f_min) * (float(i) / float(steps))
        mag = dft_magnitude_at(samples, f, sr)
        if mag > best_mag:
            best_mag = mag
            best_f = f
    return best_f, best_mag


def test_shared_primitives_behavior() -> None:
    rng = SplitMix64(42)
    u = rng.next_unit_f64()
    b = rng.next_bipolar_f64()
    assert 0.0 <= u < 1.0
    assert -1.0 <= b < 1.0

    delay = WaveguideDelay(16)
    assert delay.max_delay() == 16
    delay.push(0.5)
    delay.push(1.0)
    assert math.isfinite(delay.read_fractional(1.5))
    delay.reset()
    assert delay.read_fractional(1.0) == 0.0

    loss = OnePoleLoss(0.5)
    loss.set_damping(0.25)
    assert loss.process(1.0) > 0.0
    loss.reset()
    assert loss.process(0.0) == 0.0

    dc = DcBlocker(0.99)
    assert dc.process(0.5) > 0.0
    dc.reset()
    assert dc.process(0.0) == 0.0

    bank_empty = FormantBank([], 48_000.0)
    assert len(bank_empty) == 0
    assert bank_empty.is_empty()
    assert bank_empty.process(0.5) == 0.0

    filt = FormantFilter(FormantSpec(500.0, 80.0, 1.0), 48_000.0)
    assert filt.pole_radius() < 1.0
    assert filt.process(1.0) > 0.0
    filt.reset()
    assert filt.process(0.0) == 0.0

    expr = PitchExpression(48_000.0, 440.0, 0.0, 0.0, 0.0)
    assert expr.current_cents() == 0.0
    assert expr.next_freq_hz() == 440.0
    expr.set_meend_cents(100.0)
    assert expr.next_freq_hz() > 440.0
    assert expr.current_cents() == 100.0
    expr.set_glide_seconds(0.05)
    expr.reset()
    assert expr.current_cents() == 0.0


def test_bansuri_self_oscillates_and_glides_with_meend_and_murki() -> None:
    cfg = BansuriConfig.default_for(48_000.0)
    flute = Bansuri(cfg)
    assert flute.sample_rate_hz() == 48_000.0
    assert flute.breath_pressure() == cfg.breath_pressure

    block = [0.0] * 1024
    flute.render_block(block)
    assert_audio_hygienic(block)

    energy_1 = sum(s * s for s in block)
    assert energy_1 > 0.1, f"bansuri failed to sustain oscillation: {energy_1}"

    flute.set_meend_cents(200.0)
    flute.set_meend_glide_seconds(0.03)
    flute.set_gamaka(6.0, 15.0)
    flute.trigger_murki(150.0, 0.04)
    flute.render_block(block)
    assert_audio_hygienic(block)
    target = flute.target_frequency_hz()
    assert 360.0 < target < 380.0, f"unexpected target freq {target}"

    flute.set_target_frequency(440.0)
    assert abs(flute.target_frequency_hz() - 440.0) < 1e-9
    flute.set_breath_pressure(0.0)
    assert flute.breath_pressure() == 0.0
    flute.render_block(block)
    assert_audio_hygienic(block)


def test_bansuri_determinism_across_reset() -> None:
    cfg = BansuriConfig.default_for(44_100.0)
    b1 = Bansuri(cfg)
    b2 = Bansuri(cfg)
    out1 = [0.0] * 512
    out2 = [0.0] * 512
    b1.render_block(out1)
    b2.render_block(out2)
    assert out1 == out2

    b1.reset()
    out3 = [0.0] * 512
    b1.render_block(out3)
    assert out1 == out3


def test_shehnai_quad_reed_and_nasal_formants_render_cleanly() -> None:
    cfg = ShehnaiConfig.default_for(48_000.0)
    shehnai = Shehnai(cfg)
    assert shehnai.sample_rate_hz() == 48_000.0
    assert shehnai.formant_count() == 4

    block = [0.0] * 2048
    shehnai.render_block(block)
    shehnai.render_block(block)
    assert_audio_hygienic(block)

    energy = sum(s * s for s in block)
    assert energy > 0.1, f"shehnai failed to produce sustained tone: {energy}"

    shehnai.set_target_frequency(392.0)
    assert abs(shehnai.target_frequency_hz() - 392.0) < 1e-9
    shehnai.set_meend_cents(100.0)
    shehnai.set_gamaka(7.0, 25.0)
    shehnai.trigger_murki(100.0, 0.03)
    shehnai.set_breath_pressure(0.9)
    shehnai.render_block(block)
    assert_audio_hygienic(block)

    shehnai.set_breath_pressure(0.0)
    shehnai.render_block(block)
    assert_audio_hygienic(block)

    shehnai.reset()
    out_reset = [0.0] * 64
    shehnai.render_block(out_reset)
    assert_audio_hygienic(out_reset)


def test_harmonium_22_shruti_vs_12_tet_and_bellows_decay() -> None:
    cfg = HarmoniumConfig.default_for(48_000.0)
    h = Harmonium(cfg)
    assert h.sample_rate_hz() == 48_000.0

    f_shruti = h.tuning_freq_hz(7, 0)
    h.set_tuning(TuningSystem.TWELVE_TET)
    f_tet = h.tuning_freq_hz(4, 0)
    assert abs(f_shruti * 4.0 / 5.0 - 261.625_565_300_598_6) < 1e-6
    assert abs(f_tet - f_shruti) > 1.5

    h.set_tuning(TuningSystem.SHRUTI_22)
    h.pump_bellows(1.0)
    h.note_on(0, 0, 0.9)
    h.note_on(13, 0, 0.8)
    h.set_drone_stop(
        0,
        DroneStop(enabled=True, degree=0, octave_offset=-1, gain=0.5),
    )

    b1 = [0.0] * 512
    h.render_block(b1)
    assert_audio_hygienic(b1)
    p_after_1 = h.bellows_pressure()
    assert 0.5 < p_after_1 < 1.0

    b2 = [0.0] * MAX_BLOCK_SAMPLES
    for _ in range(20):
        h.render_block(b2)
        assert_audio_hygienic(b2)
    assert h.bellows_pressure() < p_after_1 * 0.4

    # Exercise Single/Triple/octave coupler/note_off/note_on(0.0)/reset
    h.set_reed_bank(ReedBankMode.TRIPLE, 8.0, True)
    h.pump_bellows(1.0)
    h.note_on(0, 0, 0.8)
    h.render_block(b1)
    assert_audio_hygienic(b1)
    h.note_off(0, 0)
    h.note_on(13, 0, 0.0)
    h.set_reed_bank(ReedBankMode.SINGLE, 0.0, False)
    h.render_block(b2)
    assert_audio_hygienic(b2)
    h.reset()
    assert h.active_voice_count() == 0
    assert h.bellows_pressure() == 0.0


def test_harmonium_polyphony_capped_at_max_voices_with_deterministic_steal() -> None:
    cfg = HarmoniumConfig.default_for(48_000.0)
    h = Harmonium(cfg)
    h.set_pump_rate(2.0)
    h.pump_bellows(1.0)

    for oct_off in (-1, 0, 1):
        for deg in range(22):
            h.note_on(deg, oct_off, 0.8)
    assert h.active_voice_count() == MAX_VOICES

    block = [0.0] * 256
    h.render_block(block)
    assert_audio_hygienic(block)


def test_sarangi_sympathetic_taraf_resonates_and_decays_passively() -> None:
    cfg = SarangiConfig.default_for(48_000.0)
    cfg.gamaka_depth_cents = 0.0
    cfg.taraf_strings = [
        TarafStringConfig(
            freq_hz=cfg.main_string_freqs_hz[0], damping=0.05, coupling=0.85
        ),
        TarafStringConfig(freq_hz=371.0, damping=0.05, coupling=0.85),
    ]
    sarangi = Sarangi(cfg)
    assert sarangi.sample_rate_hz() == 48_000.0
    assert sarangi.active_string() == 0
    assert sarangi.taraf_count() == 2
    assert sarangi.bridge_coupling() == cfg.bridge_coupling

    block = [0.0] * 2048
    match_acc = 0.0
    mismatch_acc = 0.0
    for iteration in range(16):
        for idx in range(len(block)):
            block[idx] = sarangi.process_sample()
            if iteration >= 12:
                match_acc += sarangi.taraf_wave_amplitude(0)
                mismatch_acc += sarangi.taraf_wave_amplitude(1)
        assert_audio_hygienic(block)

    assert match_acc > mismatch_acc * 4.0, (
        f"matched sympathetic string ({match_acc}) should resonate >4x "
        f"more than detuned ({mismatch_acc})"
    )

    sarangi.set_bow(0.0, 0.0)
    tail_a = [0.0] * 2048
    tail_b = [0.0] * 2048
    sarangi.render_block(tail_a)
    for _ in range(8):
        sarangi.render_block(tail_b)
    rms_a = sum(x * x for x in tail_a)
    rms_b = sum(x * x for x in tail_b)
    assert rms_b < rms_a, (
        f"unbowed sarangi energy must decay passively: rms_a={rms_a}, rms_b={rms_b}"
    )


def test_sarangi_supports_up_to_36_taraf_strings_and_meend() -> None:
    cfg = SarangiConfig.default_for(48_000.0)
    cfg.taraf_strings = [
        TarafStringConfig(
            freq_hz=180.0 + float(i) * 18.0, damping=0.10, coupling=0.70
        )
        for i in range(MAX_TARAF_STRINGS)
    ]
    sarangi = Sarangi(cfg)
    assert sarangi.taraf_count() == 36

    sarangi.select_main_string(1)
    assert sarangi.active_string() == 1
    sarangi.set_bow_position(0.25)
    sarangi.set_bridge_coupling(0.0)
    sarangi.set_target_frequency(300.0)
    sarangi.set_meend_cents(350.0)
    sarangi.set_gamaka(6.0, 20.0)
    sarangi.trigger_murki(80.0, 0.04)
    block = [0.0] * 512
    sarangi.render_block(block)
    assert_audio_hygienic(block)

    sarangi.set_taraf_strings([])
    assert sarangi.taraf_count() == 0
    sarangi.render_block(block)
    assert_audio_hygienic(block)

    sarangi.reset()
    sarangi.render_block(block)
    assert_audio_hygienic(block)


def test_derived_frequency_clamps_within_nyquist_bounds() -> None:
    assert clamp_derived_freq_hz(50_000.0, 8_000.0) == 3_600.0
    assert clamp_derived_freq_hz(2.0, 8_000.0) == MIN_FREQ_HZ
    assert clamp_derived_freq_hz(50_000.0, 192_000.0) == MAX_FREQ_HZ


def test_long_horizon_sustained_oscillation_and_pitch_accuracy() -> None:
    for sr in (8_000.0, 48_000.0, 192_000.0):
        warmup_samples = int(sr * 0.55)
        measure_blocks = 4 if sr > 96_000.0 else 1
        measure_len = MAX_BLOCK_SAMPLES * measure_blocks

        # 1. Bansuri with zero breath noise (pure deterministic jet limit cycle)
        b_cfg = BansuriConfig.default_for(sr)
        b_cfg.breath_noise_level = 0.0
        b_cfg.gamaka_depth_cents = 0.0
        b_target = b_cfg.base_freq_hz
        bansuri = Bansuri(b_cfg)
        tmp = [0.0] * MAX_BLOCK_SAMPLES
        rem = warmup_samples
        while rem > 0:
            n = min(rem, MAX_BLOCK_SAMPLES)
            if n == MAX_BLOCK_SAMPLES:
                bansuri.render_block(tmp)
            else:
                sub = [0.0] * n
                bansuri.render_block(sub)
            rem -= n

        b_meas: list[float] = []
        for _ in range(measure_blocks):
            chunk = [0.0] * MAX_BLOCK_SAMPLES
            bansuri.render_block(chunk)
            assert_audio_hygienic(chunk)
            b_meas.extend(chunk)

        b_rms = math.sqrt(sum(x * x for x in b_meas) / float(measure_len))
        assert b_rms > 0.05, f"bansuri decayed to silence at sr={sr}: rms={b_rms}"
        b_peak, _ = peak_freq_in_band(
            b_meas, sr, b_target * 0.7, b_target * 1.3, 120
        )
        b_cents = abs(1200.0 * math.log2(b_peak / b_target))
        assert b_cents <= 30.0, (
            f"bansuri sr={sr} pitch drift {b_cents}c (peak={b_peak}, target={b_target})"
        )

        # 2. Shehnai steady reed oscillation
        s_cfg = ShehnaiConfig.default_for(sr)
        s_cfg.gamaka_depth_cents = 0.0
        s_target = s_cfg.base_freq_hz
        shehnai = Shehnai(s_cfg)
        rem = warmup_samples
        while rem > 0:
            n = min(rem, MAX_BLOCK_SAMPLES)
            if n == MAX_BLOCK_SAMPLES:
                shehnai.render_block(tmp)
            else:
                sub = [0.0] * n
                shehnai.render_block(sub)
            rem -= n

        s_meas: list[float] = []
        for _ in range(measure_blocks):
            chunk = [0.0] * MAX_BLOCK_SAMPLES
            shehnai.render_block(chunk)
            assert_audio_hygienic(chunk)
            s_meas.extend(chunk)

        s_rms = math.sqrt(sum(x * x for x in s_meas) / float(measure_len))
        assert s_rms > 0.05, f"shehnai decayed to silence at sr={sr}: rms={s_rms}"
        s_peak, _ = peak_freq_in_band(
            s_meas, sr, s_target * 0.7, s_target * 1.3, 120
        )
        s_cents = abs(1200.0 * math.log2(s_peak / s_target))
        assert s_cents <= 30.0, (
            f"shehnai sr={sr} pitch drift {s_cents}c (peak={s_peak}, target={s_target})"
        )

    # 3. Sarangi f0 dominance over 2*f0 after 0.55s warmup at 48 kHz
    sr = 48_000.0
    sar_cfg = SarangiConfig.default_for(sr)
    sar_cfg.gamaka_depth_cents = 0.0
    f0 = sar_cfg.main_string_freqs_hz[0]
    sarangi = Sarangi(sar_cfg)
    tmp = [0.0] * MAX_BLOCK_SAMPLES
    for _ in range(7):
        sarangi.render_block(tmp)
    meas = [0.0] * MAX_BLOCK_SAMPLES
    sarangi.render_block(meas)
    assert_audio_hygienic(meas)
    mag_f0 = dft_magnitude_at(meas, f0, sr)
    mag_2f0 = dft_magnitude_at(meas, 2.0 * f0, sr)
    peak_f, _ = peak_freq_in_band(meas, sr, f0 * 0.7, f0 * 1.3, 120)
    sar_cents = abs(1200.0 * math.log2(peak_f / f0))
    assert mag_f0 > mag_2f0, (
        f"sarangi must not octave-lock: mag_f0={mag_f0}, mag_2f0={mag_2f0}"
    )
    assert sar_cents <= 25.0, f"sarangi pitch drift {sar_cents}c"


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(
        suite,
        "indian-wind-bowed-reed/test_indian_wind_bowed_reed",
        globals(),
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
