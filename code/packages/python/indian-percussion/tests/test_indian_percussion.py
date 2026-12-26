"""Unit and integration tests for ``indian_percussion`` (`IND04`)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    raises,
    register_namespace,
    run_main,
)

from indian_percussion import (
    Bayan,
    BayanConfig,
    BayanStroke,
    Bol,
    BolEvent,
    BolSequence,
    Dayan,
    DayanConfig,
    DayanStroke,
    Dholak,
    DholakConfig,
    DholakStroke,
    Ghatam,
    GhatamConfig,
    GhatamStroke,
    HelmholtzCavity,
    Kanjira,
    KanjiraConfig,
    KanjiraStroke,
    ModalBank,
    ModalResonator,
    ModeSpec,
    Mridangam,
    MridangamConfig,
    MridangamStroke,
    Pakhawaj,
    PakhawajConfig,
    PakhawajStroke,
    PercussionInstrument,
    SplitMix64,
    StrikeExcitation,
    Tabla,
    TablaConfig,
    TablaStroke,
    TalaRenderer,
    cents_to_ratio,
    flush_denormal,
    parse_bols,
    safe_soft_clip,
)


def _energy(samples: list[float]) -> float:
    return sum(s * s for s in samples)


def test_tabla_dayan_strokes_produce_distinct_finite_responses() -> None:
    sr = 48_000.0
    na_drum = Dayan(sr, DayanConfig())
    te_drum = Dayan(sr, DayanConfig())
    tun_drum = Dayan(sr, DayanConfig())

    na_drum.trigger(DayanStroke.NA, 0.9)
    te_drum.trigger(DayanStroke.TE, 0.9)
    tun_drum.trigger(DayanStroke.TUN, 0.9)

    na_buf = [0.0] * 2_400
    te_buf = [0.0] * 2_400
    tun_buf = [0.0] * 2_400
    na_drum.render_block(na_buf)
    te_drum.render_block(te_buf)
    tun_drum.render_block(tun_buf)

    assert all(math.isfinite(s) for s in na_buf)
    assert all(math.isfinite(s) for s in te_buf)
    assert all(math.isfinite(s) for s in tun_buf)

    tail_te = _energy(te_buf[1_200:])
    tail_tun = _energy(tun_buf[1_200:])
    assert tail_tun > tail_te * 4.0
    assert _energy(na_buf) > 1.0
    assert na_drum.max_pole_radius() < 1.0
    assert na_drum.sample_rate_hz() == sr

    # Cover Tin, Re, reset, equality
    for ds in (DayanStroke.TA, DayanStroke.TIN, DayanStroke.TI, DayanStroke.RE):
        na_drum.trigger(ds, 0.7)
        na_drum.render_block(na_buf[:256])
    na_drum.reset()
    silence = [1.0] * 64
    na_drum.render_block(silence)
    assert all(s == 0.0 for s in silence)
    assert na_drum == na_drum.clone()


def test_tabla_bayan_heel_pressure_and_compound_strokes() -> None:
    sr = 48_000.0
    bayan_lo = Bayan(sr, BayanConfig(heel_pressure=0.0))
    bayan_hi = Bayan(sr, BayanConfig(heel_pressure=0.95))

    bayan_lo.trigger(BayanStroke.GE, 0.9)
    bayan_hi.trigger(BayanStroke.GE, 0.9)

    lo_buf = [0.0] * 2_048
    hi_buf = [0.0] * 2_048
    bayan_lo.render_block(lo_buf)
    bayan_hi.render_block(hi_buf)

    assert all(math.isfinite(s) for s in lo_buf)
    assert all(math.isfinite(s) for s in hi_buf)
    diff = sum(abs(a - b) for a, b in zip(lo_buf, hi_buf, strict=True))
    assert diff > 5.0
    assert bayan_lo.sample_rate_hz() == sr

    for bs in (BayanStroke.GHE, BayanStroke.KE, BayanStroke.KA, BayanStroke.KAT):
        bayan_lo.trigger(bs, 0.8)
        bayan_lo.render_block(lo_buf[:256])
    bayan_lo.reset()
    assert bayan_lo == bayan_lo.clone()

    tabla = Tabla(sr, TablaConfig())
    for stroke in (
        TablaStroke.DHA,
        TablaStroke.DHIN,
        TablaStroke.TIT,
        TablaStroke.TIRAKIT,
        TablaStroke.dayan(DayanStroke.TIN),
        TablaStroke.bayan(BayanStroke.KAT),
        DayanStroke.TUN,
        BayanStroke.GE,
    ):
        tabla.trigger(stroke, 0.85)
        block = [0.0] * 2_048
        tabla.render_block(block)
        assert _energy(block) > 0.1
        assert all(math.isfinite(s) and abs(s) <= 1.0 for s in block)
    assert tabla.max_pole_radius() < 1.0
    assert tabla.sample_rate_hz() == sr
    tabla.set_heel_pressure(0.5)
    tabla.reset()
    assert tabla == tabla.clone()


def test_all_barrel_pot_frame_drums_synthesize_cleanly() -> None:
    sr = 44_100.0

    mridangam = Mridangam(sr, MridangamConfig())
    for ms in MridangamStroke:
        mridangam.trigger(ms, 0.85)
        buf = [0.0] * 1_024
        mridangam.render_block(buf)
        assert _energy(buf) > 0.05
    assert mridangam.max_pole_radius() < 1.0
    assert mridangam.sample_rate_hz() == sr
    mridangam.set_gumki_pressure(0.6)
    mridangam.reset()
    assert mridangam == mridangam.clone()

    pakhawaj = Pakhawaj(sr, PakhawajConfig())
    for ps in PakhawajStroke:
        pakhawaj.trigger(ps, 0.85)
        buf = [0.0] * 1_024
        pakhawaj.render_block(buf)
        assert _energy(buf) > 0.05
    assert pakhawaj.max_pole_radius() < 1.0
    assert pakhawaj.sample_rate_hz() == sr
    pakhawaj.set_gumki_pressure(0.7)
    pakhawaj.reset()
    assert pakhawaj == pakhawaj.clone()

    ghatam = Ghatam(sr, GhatamConfig())
    for gs in GhatamStroke:
        ghatam.trigger(gs, 0.85)
        buf = [0.0] * 1_024
        ghatam.render_block(buf)
        assert _energy(buf) > 0.05
    assert ghatam.max_pole_radius() < 1.0
    assert ghatam.sample_rate_hz() == sr
    ghatam.set_gumki_pressure(0.8)
    ghatam.reset()
    assert ghatam == ghatam.clone()

    kanjira = Kanjira(sr, KanjiraConfig())
    for ks in KanjiraStroke:
        kanjira.trigger(ks, 0.85)
        buf = [0.0] * 1_024
        kanjira.render_block(buf)
        assert _energy(buf) > 0.05
    assert kanjira.max_pole_radius() < 1.0
    assert kanjira.sample_rate_hz() == sr
    kanjira.set_pitch_bend(0.65)
    kanjira.reset()
    assert kanjira == kanjira.clone()

    dholak = Dholak(sr, DholakConfig())
    for ds in DholakStroke:
        dholak.trigger(ds, 0.85)
        buf = [0.0] * 1_024
        dholak.render_block(buf)
        assert _energy(buf) > 0.05
    assert dholak.max_pole_radius() < 1.0
    assert dholak.sample_rate_hz() == sr
    dholak.set_bass_bend(0.75)
    dholak.reset()
    assert dholak == dholak.clone()


def test_bol_parser_and_tala_renderer_teental_and_subdivisions() -> None:
    seq = parse_bols(
        "Dha Dhin Dhin Dha | Dha Tin Tin Ta | [Ti Ra Ki Ta] - Ta Ki Ta"
    )
    assert seq.total_beats == 13.0
    assert len(seq.events) == 16
    assert seq.events[4].vibhag_start
    assert abs(seq.events[8].beat_duration - 0.25) < 1e-12
    assert abs(seq.events[9].beat_offset - 8.25) < 1e-12
    assert seq.events[12].bol is Bol.REST

    # Nested subdivision and comma/dot rest
    nested = parse_bols("Dha, [Ta [Ki Ta]], .")
    assert nested.total_beats == 3.0
    assert len(nested.events) == 5
    assert abs(nested.events[2].beat_duration - 0.25) < 1e-12
    assert nested.events[4].bol is Bol.REST

    sr = 48_000.0
    inst1 = PercussionInstrument.tabla_default(sr)
    inst2 = PercussionInstrument.tabla_default(sr)
    r1 = TalaRenderer(
        sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", True, inst1
    )
    r2 = TalaRenderer(
        sr, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", True, inst2
    )

    out1 = [0.0] * 4_096
    out2 = [0.0] * 4_096
    r1.render_block(out1)
    r2.render_block(out2)
    assert out1 == out2
    assert _energy(out1) > 1.0

    for _ in range(80):
        r1.render_block(out1)
        assert all(math.isfinite(s) and abs(s) <= 1.0 for s in out1)

    assert r1.tempo_bpm() == 120.0
    assert r1.cycle_samples() == 192_000
    assert len(r1.sequence().events) == 8
    r1.set_tempo_bpm(180.0)
    assert r1.tempo_bpm() == 180.0
    r1.load_bols("Na Tin")
    assert r1.sequence().total_beats == 2.0
    r1.reset()
    assert r1 == r1.clone()


def test_empty_bol_sequence_and_all_instruments_all_bols() -> None:
    seq = parse_bols("   |   ")
    assert seq.total_beats == 0.0
    assert seq.events == []

    inst = PercussionInstrument.ghatam_default(48_000.0)
    renderer = TalaRenderer(48_000.0, 100.0, "", True, inst)
    buf = [1.0] * 512
    renderer.render_block(buf)
    assert all(s == 0.0 for s in buf)

    sr = 48_000.0
    factories = [
        PercussionInstrument.tabla_default,
        PercussionInstrument.mridangam_default,
        PercussionInstrument.pakhawaj_default,
        PercussionInstrument.ghatam_default,
        PercussionInstrument.kanjira_default,
        PercussionInstrument.dholak_default,
    ]
    for factory in factories:
        p = factory(sr)
        for bol in Bol:
            p.trigger_bol(bol, 0.8)
            sample = p.process_sample()
            assert math.isfinite(sample) and abs(sample) <= 1.0
        p.reset()
        assert p.inner == p.inner
        assert p == p.clone()


def test_modal_primitives_and_numeric_helpers() -> None:
    sr = 48_000.0
    rng = SplitMix64(0x1234_5678)
    assert "SplitMix64" in repr(rng)
    assert rng == rng.clone()
    v1 = rng.next_bipolar()
    assert -1.0 <= v1 <= 1.0

    res = ModalResonator(sr, 220.0, 0.3, 1.0)
    res.set_weight(1.2)
    res.modulate(sr, 1.5, 0.8)
    assert abs(res.current_freq_hz() - 330.0) < 1e-9
    out = res.process(0.5)
    assert math.isfinite(out)
    res.reset()
    assert res == res.clone()

    bank = ModalBank.from_specs(
        sr,
        220.0,
        [ModeSpec(1.0, 1.0, 0.3), ModeSpec(2.0, 0.5, 0.2)],
    )
    assert len(bank) == 2
    assert not bank.is_empty()
    bank.apply_modulation(1200.0, 0.5)
    assert abs(bank.modes()[0].current_freq_hz() - 440.0) < 1e-9
    bank.configure_stroke([1.0, 0.5], 0.9)
    assert math.isfinite(bank.process_sample(0.4))
    bank.reset()
    assert bank == bank.clone()

    cav = HelmholtzCavity(sr, 120.0, 0.4, 0.5, 0.8)
    assert abs(cav.current_freq_hz() - 120.0) < 1e-9
    assert math.isfinite(cav.process_sample(0.2))
    cav.reset()
    assert cav == cav.clone()

    exc = StrikeExcitation(sr, 42)
    exc.trigger(0.8, 2.0, 0.2, 5.0, 100.0, 0.0, 40.0)
    d, c = exc.next_step()
    assert math.isfinite(d) and math.isfinite(c)
    exc.reset()
    assert exc == exc.clone()

    assert abs(cents_to_ratio(1200.0) - 2.0) < 1e-12
    assert flush_denormal(0.5) == 0.5
    assert safe_soft_clip(0.0) == 0.0

    ev = BolEvent(Bol.DHA, 0.0, 1.0, 0.94, False)
    bseq = BolSequence(events=[ev], total_beats=1.0)
    assert len(bseq.events) == 1
    with raises(ValueError):
        BolSequence(events="bad", total_beats=1.0)  # type: ignore[arg-type]


def _goertzel_power(
    samples: list[float], sample_rate_hz: float, freq_hz: float
) -> float:
    omega = math.tau * freq_hz / sample_rate_hz
    coeff = 2.0 * math.cos(omega)
    s_prev = 0.0
    s_prev2 = 0.0
    for x in samples:
        s = x + coeff * s_prev - s_prev2
        s_prev2 = s_prev
        s_prev = s
    return s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2


def _band_energy(
    samples: list[float], sr: float, lo_hz: float, hi_hz: float
) -> float:
    n = float(len(samples))
    k_start = max(math.ceil(lo_hz * n / sr), 1)
    k_end = max(math.floor(hi_hz * n / sr), k_start)
    return sum(
        _goertzel_power(samples, sr, float(k) * sr / n)
        for k in range(k_start, k_end + 1)
    )


def test_acoustic_spectral_warmth_and_cross_language_parity() -> None:
    sr = 48_000.0

    # 1. Bayan Ge: low bass (60..250 Hz) strongly dominates metallic > 1200 Hz.
    bayan = Bayan(sr, BayanConfig())
    bayan.trigger(BayanStroke.GE, 0.9)
    ge_buf = [0.0] * 4_096
    bayan.render_block(ge_buf)
    ge_low = _band_energy(ge_buf, sr, 60.0, 250.0)
    ge_high = _band_energy(ge_buf, sr, 1_200.0, 6_000.0)
    assert ge_low > ge_high * 20.0, (
        f"Bayan Ge bass ({ge_low}) must strongly dominate metallic high ({ge_high})"
    )

    # 2. Tabla Dha: low-frequency Bayan anchor (60..250 Hz) dominates > 1200 Hz.
    tabla = Tabla(sr, TablaConfig())
    tabla.trigger(TablaStroke.DHA, 0.9)
    dha_buf = [0.0] * 4_096
    tabla.render_block(dha_buf)
    dha_low = _band_energy(dha_buf, sr, 60.0, 250.0)
    dha_high = _band_energy(dha_buf, sr, 1_200.0, 6_000.0)
    assert dha_low > dha_high * 8.0, (
        f"Tabla Dha low-band ({dha_low}) must strongly dominate >1200 Hz ({dha_high})"
    )

    # 3. Dayan Na: concentrated in 1st/2nd/3rd harmonics rather than harsh 4th/5th ring.
    dayan = Dayan(sr, DayanConfig())
    dayan.trigger(DayanStroke.NA, 0.9)
    na_buf = [0.0] * 4_096
    dayan.render_block(na_buf)
    na_warm = _band_energy(na_buf, sr, 240.0, 960.0)
    na_harsh = _band_energy(na_buf, sr, 1_100.0, 3_000.0)
    assert na_warm > na_harsh * 8.0, (
        f"Dayan Na warm harmonics ({na_warm}) must dominate harsh ({na_harsh})"
    )

    # 4. StrikeExcitation noise LP reduces high-frequency energy vs near-Nyquist bypass.
    lp_exc = StrikeExcitation(sr, 77)
    lp_exc.set_noise_cutoff_hz(700.0)
    lp_exc.trigger(0.9, 2.0, 0.5, 15.0, 0.0, 0.0, 20.0)
    raw_exc = StrikeExcitation(sr, 77)
    raw_exc.set_noise_cutoff_hz(20_000.0)
    raw_exc.trigger(0.9, 2.0, 0.5, 15.0, 0.0, 0.0, 20.0)
    lp_noise = [lp_exc.next_step()[0] for _ in range(1_024)]
    raw_noise = [raw_exc.next_step()[0] for _ in range(1_024)]
    lp_hi = _band_energy(lp_noise, sr, 2_000.0, 10_000.0)
    raw_hi = _band_energy(raw_noise, sr, 2_000.0, 10_000.0)
    assert lp_hi * 10.0 < raw_hi, (
        f"LP cutoff did not attenuate high noise: lp={lp_hi}, raw={raw_hi}"
    )

    # Cover LP tail ring-out branch when noise_env reaches 0 while noise_lp_state != 0.
    tail_exc = StrikeExcitation(sr, 77)
    tail_exc.set_noise_cutoff_hz(200.0)
    tail_exc.trigger(0.9, 0.1, 0.5, 0.1, 0.0, 0.0, 20.0)
    for _ in range(400):
        tail_exc.next_step()

    # 5. Deterministic parity reference checks for Dha, Dhin, Ge, Na (< 1e-6).
    tabla_dhin = Tabla(sr, TablaConfig())
    tabla_dhin.trigger(TablaStroke.DHIN, 0.9)
    dhin_buf = [0.0] * 4_096
    tabla_dhin.render_block(dhin_buf)

    expected: list[tuple[str, list[float], list[float], float]] = [
        (
            "Dha",
            dha_buf,
            [
                8.42265147826e-4,
                1.11517328042e-2,
                6.16264054248e-2,
                2.97923653890e-1,
                -3.48598165161e-1,
                1.40028392395e-1,
            ],
            1.10520335705e3,
        ),
        (
            "Dhin",
            dhin_buf,
            [
                6.22721929450e-4,
                8.79619981251e-3,
                7.91818320490e-2,
                3.47418242156e-1,
                -3.49614969785e-1,
                1.22395131176e-1,
            ],
            1.11125135368e3,
        ),
        (
            "Ge",
            ge_buf,
            [
                -1.81581345982e-4,
                -5.31387090662e-3,
                2.64061852016e-2,
                2.37253443998e-1,
                -3.39975516584e-1,
                1.13925292100e-1,
            ],
            9.27921334920e2,
        ),
        (
            "Na",
            na_buf,
            [
                1.48505837427e-3,
                2.47146302121e-2,
                3.98567602557e-2,
                1.48231347344e-2,
                8.48920592435e-2,
                -2.01677628675e-3,
            ],
            1.90646835049e2,
        ),
    ]
    indices = (0, 15, 63, 255, 1023, 4095)
    for label, buf, pts, exp_sum in expected:
        for idx, exp_val in zip(indices, pts, strict=True):
            assert abs(buf[idx] - exp_val) < 1.0e-6, (
                f"{label}[{idx}] parity mismatch: got {buf[idx]}, expected {exp_val}"
            )
        sum_abs = sum(abs(x) for x in buf)
        assert abs(sum_abs - exp_sum) < 1.0e-6, (
            f"{label} sum_abs parity mismatch: got {sum_abs}, expected {exp_sum}"
        )


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-percussion/test_indian_percussion", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
