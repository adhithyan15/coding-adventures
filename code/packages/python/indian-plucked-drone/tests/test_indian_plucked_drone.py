"""Unit tests for ``indian_plucked_drone`` (``IND02``)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from indian_plucked_drone import (
    MAX_MODES,
    IndianInstrumentError,
    JawariBridge,
    JawariConfig,
    ModalBodyResonator,
    ModalSpec,
    PluckedString,
    SantoorConfig,
    SantoorSynth,
    SarodConfig,
    SarodSynth,
    SitarConfig,
    SitarSynth,
    SplitMix64,
    StringParams,
    TanpuraConfig,
    TanpuraSynth,
    TanpuraTuning,
    TarafBank,
    TarafConfig,
    VeenaConfig,
    VeenaSynth,
    VeenaVariant,
)


def _rms(xs: list[float]) -> float:
    return math.sqrt(sum(v * v for v in xs) / len(xs))


def test_unplucked_string_emits_exact_zero() -> None:
    s = PluckedString(48_000.0, StringParams.melody(220.0), 0x1234)
    buf = [0.0] * 512
    s.render_block(buf)
    assert all(x == 0.0 for x in buf)
    assert s.sample_rate_hz() == 48_000.0
    assert s.base_freq_hz() == 220.0
    assert s.current_bend_cents() == 0.0
    assert s.jawari() is not None


def test_plucked_string_decays_monotonically_in_tail() -> None:
    s = PluckedString(48_000.0, StringParams.melody(261.63), 0x5678)
    s.pluck(0.9)
    first = [0.0] * 2048
    mid = [0.0] * 2048
    tail = [0.0] * 2048
    s.render_block(first)
    for _ in range(10):
        s.render_block(mid)
    for _ in range(30):
        s.render_block(tail)
    assert _rms(first) > 0.01
    assert _rms(mid) < _rms(first)
    assert _rms(tail) < _rms(mid)


def test_plucked_string_zero_velocity_and_controls() -> None:
    s = PluckedString(48_000.0, StringParams(freq_hz=220.0, jawari=None), 1)
    s.pluck(0.0)
    assert s.energy() == 0.0
    s.inject_transient(0.0)
    assert s.energy() == 0.0
    s.inject_transient(0.5)
    assert s.energy() > 0.0
    s.set_decay_and_damping(0.995, 0.2)
    s.set_pitch_bend_cents_bounded(150.0, 0.0, 700.0)
    for _ in range(256):
        s.process_sample()
    assert s.current_bend_cents() > 0.0
    s.set_target_frequency(330.0, 0.0)
    assert s.base_freq_hz() == 330.0
    s.reset()
    assert s.energy() == 0.0


def test_continuous_meend_smoothly_changes_delay_without_steps() -> None:
    s = PluckedString(48_000.0, StringParams.melody(261.63), 0x9999)
    prev_delay = s.current_delay_samples()
    for step in range(1, 71):
        cents = float(step) * 10.0
        s.set_pitch_bend_immediate_bounded(cents, 0.0, 700.0)
        d = s.current_delay_samples()
        assert d < prev_delay
        assert (prev_delay - d) < 2.0
        prev_delay = d


def test_jawari_reflection_gain_is_strictly_passive() -> None:
    configs = (
        JawariConfig.default(),
        JawariConfig.tanpura(),
        JawariConfig.sitar(),
        JawariConfig.sarod(),
        JawariConfig.veena(),
    )
    for cfg in configs:
        bridge = JawariBridge(cfg)
        assert bridge.config() == cfg
        assert bridge.envelope() == 0.0
        assert bridge.nominal_group_delay_samples() >= 0.0
        for i in range(-200, 201):
            r = bridge.effective_reflection_gain(i * 0.01)
            assert 0.0 <= r <= 1.0
        bridge.set_config(JawariConfig.sitar())
        assert bridge.config() == JawariConfig.sitar()
        bridge.reset()


def test_jawari_zero_input_decays_to_zero_without_self_oscillation() -> None:
    bridge = JawariBridge(JawariConfig.tanpura())
    bridge.reflect(0.8)
    for _ in range(65_000):
        refl, out = bridge.reflect(0.0)
        assert math.isfinite(refl) and math.isfinite(out)
    refl, out = bridge.reflect(0.0)
    assert refl == 0.0
    assert out == 0.0


def test_jawari_energy_remains_bounded_under_unit_impulse() -> None:
    bridge = JawariBridge(JawariConfig.tanpura())
    r0, _ = bridge.reflect(1.0)
    total_out_energy = r0 * r0
    for _ in range(2000):
        r, _ = bridge.reflect(0.0)
        total_out_energy += r * r
    assert total_out_energy <= 1.0 + 1e-12


def test_taraf_resonates_selectively_at_matching_frequency() -> None:
    sr = 48_000.0
    cfg = TarafConfig(
        frequencies_hz=(220.0, 311.13, 440.0),
        bridge_admittance=0.08,
        decay=0.9985,
        damping=0.10,
        output_gain=0.5,
    )
    bank = TarafBank(sr, cfg, 0x1020)
    assert len(bank) == 3
    assert bank.len() == 3
    assert not bank.is_empty()
    assert bank.bridge_admittance() == 0.08
    bank.set_bridge_admittance(0.08)

    n_samples = int(sr * 0.4)
    for n in range(n_samples):
        t = n / sr
        drive = 0.25 * math.sin(2.0 * math.pi * 220.0 * t)
        bank.process_sample(drive)

    e_match_fund = bank.delay_line_energy(0)
    e_mismatch = bank.delay_line_energy(1)
    assert e_match_fund is not None and e_mismatch is not None
    assert e_match_fund > e_mismatch * 10.0
    assert bank.string_energy(0) is not None
    assert bank.string_energy(99) is None
    assert bank.delay_line_energy(99) is None

    bank.pluck_string(0, 0.5)
    assert (bank.delay_line_energy(0) or 0.0) > 0.0
    bank.reset()
    assert bank.delay_line_energy(0) == 0.0

    empty_bank = TarafBank(sr, TarafConfig(frequencies_hz=()), 1)
    assert empty_bank.is_empty()
    out = [1.0] * 16
    empty_bank.render_block([0.1] * 16, out)
    assert all(v == 0.0 for v in out)


def test_tanpura_4_and_5_string_cycle_advances_strings_passively() -> None:
    for tuning in (
        TanpuraTuning.PA_SA_SA_SA,
        TanpuraTuning.MA_SA_SA_SA,
        TanpuraTuning.NI_SA_SA_SA,
        TanpuraTuning.FIVE_STRING_PA_SA_SA_SA,
    ):
        expected_count = 5 if tuning == TanpuraTuning.FIVE_STRING_PA_SA_SA_SA else 4
        cfg = TanpuraConfig(
            sa_hz=130.81,
            tuning=tuning,
            pluck_interval_seconds=0.06,
        )
        tanpura = TanpuraSynth(48_000.0, cfg)
        assert tanpura.string_count() == expected_count
        assert tanpura.sample_rate_hz() == 48_000.0

        buf = [0.0] * 4096
        tanpura.render_block(buf)
        assert any(abs(v) > 1e-3 for v in buf)
        assert tanpura.next_string_index() > 0 or expected_count == 1

        tanpura.set_auto_cycle(False)
        e_before = tanpura.total_string_energy()
        for _ in range(8):
            tanpura.render_block(buf)
        e_after = tanpura.total_string_energy()
        assert e_after < e_before
        tanpura.reset()
        assert tanpura.total_string_energy() == 0.0


def test_sitar_yaman_11_and_bhairav_13_taraf_resonate_selectively() -> None:
    sa = 261.63
    sitar = SitarSynth(48_000.0, SitarConfig.yaman_11(sa))
    assert sitar.taraf().len() == 11
    assert sitar.total_strings() == 15
    assert sitar.sample_rate_hz() == 48_000.0

    sitar.pluck_baj(sa, 0.95, 0.14)
    sitar.strum_chikari(0.5)
    sitar.pluck_chikari(0, 0.4)
    buf = [0.0] * 4096
    for _ in range(4):
        sitar.render_block(buf)
    e_sa = sitar.taraf().delay_line_energy(1)
    e_tivra_ma = sitar.taraf().delay_line_energy(4)
    assert e_sa is not None and e_tivra_ma is not None
    assert e_sa > e_tivra_ma * 4.0
    sitar.reset()
    assert sitar.taraf().delay_line_energy(1) == 0.0


def test_sitar_meend_up_to_700_cents_smooth_and_transactional_error() -> None:
    sa = 261.63
    sitar = SitarSynth(48_000.0, SitarConfig.bhairav_13(sa))
    assert sitar.taraf().len() == 13
    sitar.pluck_baj(sa, 0.85, 0.14)

    curve = [float(i) / 255.0 * 700.0 for i in range(256)]
    out = [0.0] * 256
    sitar.render_block_with_meend(curve, out)
    expected = sa * math.pow(2.0, 700.0 / 1200.0)
    assert abs(sitar.baj_effective_freq_hz() - expected) < 0.5

    snapshot_freq = sitar.baj_effective_freq_hz()
    snapshot_delay = sitar.baj_delay_samples()
    bad_curve = [100.0] * 256
    bad_curve[128] = 701.0
    untouched = [99.0] * 256
    with raises(IndianInstrumentError):
        sitar.render_block_with_meend(bad_curve, untouched)
    assert sitar.baj_effective_freq_hz() == snapshot_freq
    assert sitar.baj_delay_samples() == snapshot_delay
    assert all(v == 99.0 for v in untouched)


def test_sarod_fretless_glide_and_java_transient() -> None:
    sarod = SarodSynth(48_000.0, SarodConfig.new(196.0))
    assert sarod.sample_rate_hz() == 48_000.0
    assert sarod.taraf().len() == 15
    sarod.pluck_baj(196.0, 0.85, 0.0)
    sarod.glide_to(293.66, 0.05)
    sarod.strum_chikari(0.6)
    sarod.set_meend_cents(-100.0)
    buf = [0.0] * 1024
    sarod.render_block(buf)
    assert any(abs(v) > 1e-3 for v in buf)
    assert sarod.baj_effective_freq_hz() > 210.0
    sarod.reset()


def test_veena_gamaka_modulates_melody_pitch() -> None:
    veena = VeenaSynth(48_000.0, VeenaConfig.new(VeenaVariant.RUDRA, 130.81))
    assert veena.variant() is VeenaVariant.RUDRA
    assert veena.sample_rate_hz() == 48_000.0
    veena.set_gamaka(5.0, 150.0)
    veena.set_base_deflection_cents(25.0)
    veena.pluck_melody(130.81, 0.9)
    veena.strum_tala(0.5)
    f0 = veena.effective_melody_freq_hz()
    buf = [0.0] * 2400
    veena.render_block(buf)
    f1 = veena.effective_melody_freq_hz()
    assert f1 > f0
    assert 0 < veena.body_mode_count() <= MAX_MODES
    veena.reset()


def test_santoor_dual_strike_and_course_detune_shimmer() -> None:
    santoor = SantoorSynth(48_000.0, SantoorConfig.standard_10_courses(261.63))
    assert santoor.course_count() == 10
    assert santoor.total_strings() == 30
    assert santoor.sample_rate_hz() == 48_000.0
    santoor.strike_course(0, 0.9)
    early = [0.0] * 512
    late = [0.0] * 4096
    santoor.render_block(early)
    for _ in range(8):
        santoor.render_block(late)
    assert _rms(early) > 0.005
    assert _rms(late) < _rms(early)
    santoor.reset()


def test_modal_body_resonator_and_splitmix64_basics() -> None:
    body = ModalBodyResonator.new(
        48_000.0,
        [ModalSpec(freq_hz=220.0, decay_radius=0.98, gain=0.5)],
        0.7,
        0.3,
    )
    assert body.mode_count() == 1
    assert abs(body.process_sample(1.0)) > 0.0
    body.reset()
    assert body.process_sample(0.0) == 0.0

    empty_body = ModalBodyResonator(48_000.0, (), 1.0, 0.0)
    assert empty_body.mode_count() == 0
    assert empty_body.process_sample(0.25) == 0.25

    rng1 = SplitMix64(42)
    rng2 = rng1.clone()
    assert rng1.next_u64() == rng2.next_u64()
    assert 0.0 <= rng1.next_unit() < 1.0
    assert -1.0 <= rng1.next_bipolar() < 1.0


def test_clones_and_presets_remain_bit_identical() -> None:
    tanpura = TanpuraSynth(48_000.0, TanpuraConfig.default())
    t_clone = tanpura.clone()
    b1, b2 = [0.0] * 128, [0.0] * 128
    tanpura.render_block(b1)
    t_clone.render_block(b2)
    assert b1 == b2

    sarod = SarodSynth(48_000.0, SarodConfig.new(196.0))
    sarod.pluck_baj(196.0, 0.8, 0.01)
    s_clone = sarod.clone()
    sarod.render_block(b1)
    s_clone.render_block(b2)
    assert b1 == b2
    assert sarod.taraf_mut().len() == 15

    santoor = SantoorSynth(48_000.0, SantoorConfig.standard_10_courses(261.63))
    santoor.strike_course(0, 0.8)
    san_clone = santoor.clone()
    santoor.render_block(b1)
    san_clone.render_block(b2)
    assert b1 == b2

    tb = TarafBank(48_000.0, TarafConfig(frequencies_hz=(220.0, 440.0)), 9)
    tb_clone = tb.clone()
    out1, out2 = [0.0] * 64, [0.0] * 64
    drive = [0.1 * math.sin(2.0 * math.pi * 220.0 * i / 48_000.0) for i in range(64)]
    tb.render_block(drive, out1)
    tb_clone.render_block(drive, out2)
    assert out1 == out2

    ps = PluckedString(48_000.0, StringParams.melody(220.0), 7)
    ps.set_pitch_bend_cents_bounded(50.0, 0.0, 700.0)
    ps_no_smooth = PluckedString(
        48_000.0,
        StringParams(freq_hz=220.0, bend_smoothing_seconds=0.0, jawari=None),
        7,
    )
    ps_no_smooth.set_pitch_bend_cents_bounded(50.0, 0.0, 700.0)
    assert ps_no_smooth.current_bend_cents() == 50.0

    # Cover all ModalBodyResonator presets directly
    for res in (
        ModalBodyResonator.tanpura_tumbi(48_000.0, 0.4),
        ModalBodyResonator.sitar_tumba(48_000.0, 0.4),
        ModalBodyResonator.sarod_chamra(48_000.0, 0.4),
        ModalBodyResonator.veena_tumbi(48_000.0, VeenaVariant.SARASWATI, 0.4),
        ModalBodyResonator.santoor_box(48_000.0, 0.4),
    ):
        assert res.mode_count() > 0


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(
        suite,
        "indian-plucked-drone/test_indian_plucked_drone",
        globals(),
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
