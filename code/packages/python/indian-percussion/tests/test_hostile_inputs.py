"""Hostile input tests proving CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-835,
and CWE-1333 resilience + transactional atomicity + Python Zero-CVE hygiene (`IND04`).
"""

from __future__ import annotations

import math
from collections import deque

import pytest

from indian_percussion import (
    MAX_BLOCK_SAMPLES,
    MAX_BOL_BYTES,
    MAX_BOL_TOKENS,
    MAX_GROUP_DEPTH,
    MAX_MODES,
    MAX_SUBDIV,
    MAX_TEMPO_BPM,
    MIN_FREQ_HZ,
    MIN_SAMPLE_RATE_HZ,
    MIN_TEMPO_BPM,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    Bayan,
    BayanConfig,
    BayanStroke,
    Bol,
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
    PercussionError,
    PercussionInstrument,
    SplitMix64,
    StrikeExcitation,
    Tabla,
    TablaConfig,
    TablaStroke,
    TalaRenderer,
    cents_to_ratio,
    clamp_derived_freq_hz,
    flush_denormal,
    parse_bols,
    safe_soft_clip,
    validate_block_len,
    validate_coupling,
    validate_mode_count,
    validate_pole_radius,
    validate_u64,
)

NON_FINITES: tuple[float, ...] = (math.nan, math.inf, -math.inf)
HUGE_INTS: tuple[int, ...] = (1 << 1021, -(1 << 1021), 1 << 5000)


def _is_positive_zero(x: float) -> bool:
    return x == 0.0 and not math.copysign(1.0, x) < 0.0


def test_hostile_cwe_20_non_finite_and_subnormal_rejected() -> None:
    for bad in NON_FINITES:
        with pytest.raises(PercussionError) as exc:
            flush_denormal(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(PercussionError) as exc:
            safe_soft_clip(bad)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(PercussionError) as exc:
            Dayan(bad, DayanConfig())
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "sample_rate_hz"

        with pytest.raises(PercussionError) as exc:
            Dayan(48_000.0, DayanConfig(fundamental_hz=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "dayan.fundamental_hz"

        with pytest.raises(PercussionError) as exc:
            Bayan(48_000.0, BayanConfig(heel_pressure=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "bayan.heel_pressure"

        with pytest.raises(PercussionError) as exc:
            Mridangam(48_000.0, MridangamConfig(gumki_pressure=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "mridangam.gumki_pressure"

        with pytest.raises(PercussionError) as exc:
            Pakhawaj(48_000.0, PakhawajConfig(cavity_coupling=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "pakhawaj.cavity_coupling"

        with pytest.raises(PercussionError) as exc:
            Ghatam(48_000.0, GhatamConfig(shell_hz=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "ghatam.shell_hz"

        with pytest.raises(PercussionError) as exc:
            Kanjira(48_000.0, KanjiraConfig(jingle_mix=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "kanjira.jingle_mix"

        with pytest.raises(PercussionError) as exc:
            Dholak(48_000.0, DholakConfig(bass_bend=bad))
        assert exc.value.kind == "NonFiniteInput"
        assert exc.value.field == "dholak.bass_bend"

    sub = 1.0e-35
    assert 0.0 < sub < SUBNORMAL_THRESHOLD

    with pytest.raises(PercussionError) as exc:
        Dayan(sub, DayanConfig())
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(PercussionError) as exc:
        Dayan(48_000.0, DayanConfig(fundamental_hz=sub))
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "dayan.fundamental_hz"

    with pytest.raises(PercussionError) as exc:
        ModalResonator(48_000.0, 220.0, sub, 1.0)
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "decay_seconds"

    with pytest.raises(PercussionError) as exc:
        TalaRenderer(
            48_000.0,
            sub,
            "Dha",
            False,
            PercussionInstrument.tabla_default(48_000.0),
        )
    assert exc.value.kind == "SubnormalInput"
    assert exc.value.field == "tempo_bpm"


def test_hostile_bool_and_huge_int_rejected_without_overflow() -> None:
    for bad_bool in (True, False):
        with pytest.raises(PercussionError):
            Dayan(bad_bool, DayanConfig())  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            Dayan(48_000.0, DayanConfig(fundamental_hz=bad_bool))  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            Dayan(48_000.0, DayanConfig(seed=bad_bool))  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            validate_block_len(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            validate_mode_count(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            validate_u64("seed", bad_bool)  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            flush_denormal(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            safe_soft_clip(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(PercussionError):
            cents_to_ratio(bad_bool)  # type: ignore[arg-type]

    for huge in HUGE_INTS:
        with pytest.raises(PercussionError) as exc:
            Dayan(huge, DayanConfig())
        assert exc.value.kind == "NonFiniteInput"

        with pytest.raises(PercussionError) as exc:
            flush_denormal(huge)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(PercussionError) as exc:
            safe_soft_clip(huge)
        assert exc.value.kind == "NonFiniteOutput"

        with pytest.raises(PercussionError):
            SplitMix64(huge)

    with pytest.raises(PercussionError):
        validate_u64("seed", -1)
    with pytest.raises(PercussionError):
        validate_u64("seed", U64_MAX + 1)
    with pytest.raises(PercussionError):
        StrikeExcitation(48_000.0, U64_MAX + 1)


def test_hostile_validate_canonicalizes_negative_zero_and_subnormals() -> None:
    neg_zero = -0.0
    tiny_neg = -1.0e-35
    tiny_pos = 1.0e-35

    d_cfg = DayanConfig(
        fundamental_hz=293.66,
        syahi_harmonics=neg_zero,
        damping=tiny_pos,
        seed=1,
    ).validate(48_000.0)
    assert _is_positive_zero(d_cfg.syahi_harmonics)
    assert _is_positive_zero(d_cfg.damping)

    b_cfg = BayanConfig(
        fundamental_hz=98.0,
        cavity_hz=132.0,
        cavity_coupling=neg_zero,
        heel_pressure=tiny_pos,
        damping=neg_zero,
        seed=2,
    ).validate(48_000.0)
    assert _is_positive_zero(b_cfg.cavity_coupling)
    assert _is_positive_zero(b_cfg.heel_pressure)
    assert _is_positive_zero(b_cfg.damping)

    mode = ModeSpec(ratio=1.0, gain=neg_zero, decay_seconds=0.25).validate()
    assert _is_positive_zero(mode.gain)

    assert _is_positive_zero(flush_denormal(neg_zero))
    assert _is_positive_zero(flush_denormal(tiny_neg))
    assert _is_positive_zero(flush_denormal(tiny_pos))

    # Bounds checked BEFORE FTZ: -1e-35 must be rejected by [0.0, 1.0] unit validator!
    with pytest.raises(PercussionError) as exc:
        Dayan(48_000.0, DayanConfig(damping=tiny_neg))
    assert exc.value.kind == "OutOfRange"


def test_hostile_cwe_369_zero_divisors_and_out_of_range_rejected() -> None:
    with pytest.raises(PercussionError) as exc:
        Dayan(0.0, DayanConfig())
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(PercussionError) as exc:
        Dayan(MIN_SAMPLE_RATE_HZ - 1.0, DayanConfig())
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(PercussionError) as exc:
        TalaRenderer(
            48_000.0,
            0.0,
            "Dha",
            False,
            PercussionInstrument.tabla_default(48_000.0),
        )
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "tempo_bpm"

    with pytest.raises(PercussionError) as exc:
        TalaRenderer(
            48_000.0,
            MIN_TEMPO_BPM - 0.5,
            "Dha",
            False,
            PercussionInstrument.tabla_default(48_000.0),
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "tempo_bpm"

    with pytest.raises(PercussionError) as exc:
        TalaRenderer(
            48_000.0,
            MAX_TEMPO_BPM + 0.5,
            "Dha",
            False,
            PercussionInstrument.tabla_default(48_000.0),
        )
    assert exc.value.kind == "OutOfRange"
    assert exc.value.field == "tempo_bpm"

    with pytest.raises(PercussionError) as exc:
        ModalResonator(48_000.0, 220.0, 0.0, 1.0)
    assert exc.value.kind == "ZeroDivision"
    assert exc.value.field == "decay_seconds"


def test_hostile_pole_stability_coupling_and_derived_frequency_clamping() -> None:
    for bad_pole in (1.0, -1.0, 0.99995, -0.99995, 2.0, math.nan):
        with pytest.raises(PercussionError):
            validate_pole_radius("p", bad_pole)
    for bad_k in (0.99, -0.99, 1.0, -1.0, math.inf):
        with pytest.raises(PercussionError):
            validate_coupling("k", bad_k)
    with pytest.raises(PercussionError):
        HelmholtzCavity(48_000.0, 120.0, 0.3, 0.99, 0.5)

    assert clamp_derived_freq_hz(5.0, 48_000.0) == MIN_FREQ_HZ
    assert clamp_derived_freq_hz(9_000.0, 8_000.0) == 3_600.0
    assert clamp_derived_freq_hz(25_000.0, 192_000.0) == 20_000.0

    bank = ModalBank.from_specs(
        8_000.0,
        1_000.0,
        [ModeSpec(ratio=50.0, gain=1.0, decay_seconds=10.0)],
    )
    assert bank.modes()[0].current_freq_hz() == 3_600.0
    assert bank.modes()[0].pole_radius() < 1.0


def test_hostile_cwe_400_674_1333_resource_caps_and_bol_syntax_rejected() -> None:
    big_block = [0.0] * (MAX_BLOCK_SAMPLES + 1)
    tabla = Tabla(48_000.0, TablaConfig())
    with pytest.raises(PercussionError) as exc:
        tabla.render_block(big_block)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BLOCK_SAMPLES"

    inst = PercussionInstrument.tabla_default(48_000.0)
    renderer = TalaRenderer(48_000.0, 120.0, "Dha Dhin", True, inst)
    with pytest.raises(PercussionError) as exc:
        renderer.render_block(big_block)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BLOCK_SAMPLES"

    too_many_modes = [ModeSpec(ratio=1.0, gain=0.5, decay_seconds=0.2)] * (
        MAX_MODES + 1
    )
    with pytest.raises(PercussionError) as exc:
        ModalBank.from_specs(48_000.0, 200.0, too_many_modes)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_MODES"

    with pytest.raises(PercussionError):
        ModalBank.from_specs(48_000.0, 200.0, [])

    huge_bol = "Dha " * (MAX_BOL_BYTES // 4 + 10)
    assert len(huge_bol) > MAX_BOL_BYTES
    with pytest.raises(PercussionError) as exc:
        parse_bols(huge_bol)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BOL_BYTES"

    too_many_tokens = "- " * (MAX_BOL_TOKENS + 1)
    assert len(too_many_tokens) <= MAX_BOL_BYTES
    with pytest.raises(PercussionError) as exc:
        parse_bols(too_many_tokens)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BOL_TOKENS"

    over_subdiv = "[" + ("Ta " * (MAX_SUBDIV + 1)) + "]"
    with pytest.raises(PercussionError) as exc:
        parse_bols(over_subdiv)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SUBDIV"

    deep = ("[" * (MAX_GROUP_DEPTH + 1)) + "Dha" + ("]" * (MAX_GROUP_DEPTH + 1))
    with pytest.raises(PercussionError) as exc:
        parse_bols(deep)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_GROUP_DEPTH"

    for bad_bol in (
        "[Dha Dhin",
        "Dha ]",
        "[]",
        "Dha | []",
        "Dha UnknownSyllable",
        "Dha \x07",
        "Dha धिन",
    ):
        with pytest.raises(PercussionError) as exc:
            parse_bols(bad_bol)
        assert exc.value.kind == "SyntaxError", f"expected SyntaxError for {bad_bol!r}"


def test_hostile_transactional_atomicity_and_output_container_validation() -> None:
    sr = 48_000.0

    tabla = Tabla(sr, TablaConfig())
    tabla.trigger(TablaStroke.DHA, 0.8)
    snap = tabla.clone()
    for bad_op in (
        lambda: tabla.trigger(TablaStroke.DHIN, math.nan),
        lambda: tabla.trigger(TablaStroke.DHIN, 1.5),
        lambda: tabla.set_heel_pressure(-0.1),
    ):
        with pytest.raises(PercussionError):
            bad_op()
    for bad_out in (deque([0.0] * 16), (0.0, 0.0), None, "0000", b"0000", bytearray(8)):
        with pytest.raises(PercussionError):
            tabla.render_block(bad_out)  # type: ignore[arg-type]
    assert tabla == snap

    bayan = Bayan(sr, BayanConfig())
    bayan.trigger(BayanStroke.GE, 0.7)
    b_snap = bayan.clone()
    with pytest.raises(PercussionError):
        bayan.set_heel_pressure(math.inf)
    with pytest.raises(PercussionError):
        bayan.trigger(BayanStroke.KAT, -0.5)
    with pytest.raises(PercussionError):
        bayan.render_block(deque([0.0] * 8))  # type: ignore[arg-type]
    assert bayan == b_snap

    dayan = Dayan(sr, DayanConfig())
    dayan.trigger(DayanStroke.NA, 0.7)
    d_snap = dayan.clone()
    with pytest.raises(PercussionError):
        dayan.trigger(DayanStroke.TIN, 2.0)
    with pytest.raises(PercussionError):
        dayan.render_block((0.0, 0.0))  # type: ignore[arg-type]
    assert dayan == d_snap

    mridangam = Mridangam(sr, MridangamConfig())
    mridangam.trigger(MridangamStroke.THOM, 0.8)
    m_snap = mridangam.clone()
    with pytest.raises(PercussionError):
        mridangam.set_gumki_pressure(1.2)
    with pytest.raises(PercussionError):
        mridangam.trigger(MridangamStroke.CHAPU, math.nan)
    with pytest.raises(PercussionError):
        mridangam.render_block(None)  # type: ignore[arg-type]
    assert mridangam == m_snap

    pakhawaj = Pakhawaj(sr, PakhawajConfig())
    pakhawaj.trigger(PakhawajStroke.DHA, 0.8)
    p_snap = pakhawaj.clone()
    with pytest.raises(PercussionError):
        pakhawaj.set_gumki_pressure(-0.01)
    with pytest.raises(PercussionError):
        pakhawaj.trigger(PakhawajStroke.KAT, -math.inf)
    with pytest.raises(PercussionError):
        pakhawaj.render_block(bytearray(16))  # type: ignore[arg-type]
    assert pakhawaj == p_snap

    ghatam = Ghatam(sr, GhatamConfig())
    ghatam.trigger(GhatamStroke.GUMKI, 0.8)
    g_snap = ghatam.clone()
    with pytest.raises(PercussionError):
        ghatam.set_gumki_pressure(math.nan)
    with pytest.raises(PercussionError):
        ghatam.trigger(GhatamStroke.KI, 1.1)
    with pytest.raises(PercussionError):
        ghatam.render_block(b"1234")  # type: ignore[arg-type]
    assert ghatam == g_snap

    kanjira = Kanjira(sr, KanjiraConfig())
    kanjira.trigger(KanjiraStroke.THA, 0.8)
    k_snap = kanjira.clone()
    with pytest.raises(PercussionError):
        kanjira.set_pitch_bend(2.0)
    with pytest.raises(PercussionError):
        kanjira.trigger(KanjiraStroke.NAM, -1.0)
    with pytest.raises(PercussionError):
        kanjira.render_block("bad")  # type: ignore[arg-type]
    assert kanjira == k_snap

    dholak = Dholak(sr, DholakConfig())
    dholak.trigger(DholakStroke.DHA, 0.8)
    dh_snap = dholak.clone()
    with pytest.raises(PercussionError):
        dholak.set_bass_bend(-0.5)
    with pytest.raises(PercussionError):
        dholak.trigger(DholakStroke.GE, math.nan)
    with pytest.raises(PercussionError):
        dholak.render_block(deque())  # type: ignore[arg-type]
    assert dholak == dh_snap

    tala = TalaRenderer(
        sr,
        120.0,
        "Dha Dhin Dhin Dha",
        True,
        PercussionInstrument.tabla_default(sr),
    )
    buf = [0.0] * 256
    tala.render_block(buf)
    t_snap = tala.clone()
    with pytest.raises(PercussionError):
        tala.load_bols("Dha [Unclosed")
    with pytest.raises(PercussionError):
        tala.set_tempo_bpm(900.0)
    with pytest.raises(PercussionError):
        tala.render_block([0.0] * (MAX_BLOCK_SAMPLES + 1))
    with pytest.raises(PercussionError):
        tala.render_block(deque([0.0] * 16))  # type: ignore[arg-type]
    assert tala == t_snap


def test_hostile_defensive_copying_isolation() -> None:
    sr = 48_000.0
    specs = [ModeSpec(ratio=1.0, gain=1.0, decay_seconds=0.25)]
    bank = ModalBank.from_specs(sr, 220.0, specs)
    specs.append(ModeSpec(ratio=2.0, gain=0.5, decay_seconds=0.15))
    assert len(bank) == 1

    modes_copy = bank.modes()
    modes_copy[0].reset()
    modes_copy[0].set_weight(0.0)
    assert bank.modes()[0] != modes_copy[0] or bank.process_sample(1.0) != 0.0

    weights = [0.5]
    bank.configure_stroke(weights, 1.0)
    with pytest.raises(PercussionError):
        bank.configure_stroke([0.5, 0.5], 1.0)
    with pytest.raises(PercussionError):
        bank.configure_stroke([math.nan], 1.0)

    inst = PercussionInstrument.tabla_default(sr)
    renderer = TalaRenderer(sr, 120.0, "Dha", True, inst)
    inst.trigger_bol(Bol.DHA, 0.9)
    seq_view = renderer.sequence()
    seq_view.events.clear()
    assert len(renderer.sequence().events) == 1


def test_hostile_explicit_modal_and_helmholtz_frequencies_rejected() -> None:
    specs = [ModeSpec(ratio=1.0, gain=1.0, decay_seconds=0.2)]
    exc48 = StrikeExcitation(48_000.0, 77)
    for bad_freq in (0.0, -500.0, 1.0e-35, 19.9, 22_000.0, math.nan, math.inf):
        with pytest.raises(PercussionError):
            ModalResonator(48_000.0, bad_freq, 0.2, 1.0)
        with pytest.raises(PercussionError):
            ModalBank.from_specs(48_000.0, bad_freq, specs)
        with pytest.raises(PercussionError):
            HelmholtzCavity(48_000.0, bad_freq, 0.2, 0.5, 0.5)
        with pytest.raises(PercussionError):
            exc48.set_noise_cutoff_hz(bad_freq)

    with pytest.raises(PercussionError):
        ModalResonator(8_000.0, 4_000.0, 0.2, 1.0)
    with pytest.raises(PercussionError):
        ModalBank.from_specs(8_000.0, 4_000.0, specs)
    with pytest.raises(PercussionError):
        HelmholtzCavity(8_000.0, 4_000.0, 0.2, 0.5, 0.5)
    exc8 = StrikeExcitation(8_000.0, 77)
    with pytest.raises(PercussionError):
        exc8.set_noise_cutoff_hz(4_000.0)
    for bad_type in (True, False, None, 10**400):
        with pytest.raises(PercussionError):
            exc48.set_noise_cutoff_hz(bad_type)  # type: ignore[arg-type]


def test_hostile_tala_late_subdivision_fires_and_sr_mismatch_rejected() -> None:
    with pytest.raises(PercussionError) as exc:
        TalaRenderer(
            384_000.0,
            120.0,
            "Dha Dhin",
            True,
            PercussionInstrument.tabla_default(8_000.0),
        )
    assert exc.value.kind == "InvalidConfiguration"

    deep_late = (
        "[- - - - - - - - - - - - - - - "
        "[- - - - - - - - - - - - - - - "
        "[- - - - - - - - - - - - - - - Dha]]]"
    )
    renderer = TalaRenderer(
        8_000.0,
        400.0,
        deep_late,
        False,
        PercussionInstrument.tabla_default(8_000.0),
    )
    cycle = [0.0] * 1_200
    renderer.render_block(cycle)
    peak = max((abs(s) for s in cycle), default=0.0)
    assert peak > 0.002, f"late-beat subdivision Dha was dropped (peak={peak})"

    bayan_a = Bayan(48_000.0, BayanConfig())
    bayan_b = Bayan(48_000.0, BayanConfig())
    bayan_a.trigger(BayanStroke.GE, 0.9)
    bayan_b.trigger(BayanStroke.GE, 0.9)
    warm = [0.0] * 256
    bayan_a.render_block(warm)
    bayan_b.render_block(warm)
    bayan_b.set_heel_pressure(0.95)
    out_a = [0.0] * 512
    out_b = [0.0] * 512
    bayan_a.render_block(out_a)
    bayan_b.render_block(out_b)
    diff = sum(abs(x - y) for x, y in zip(out_a, out_b, strict=True))
    assert diff > 0.5, "live set_heel_pressure did not modulate resonator"

    # Regression #7: ModalBank.__init__, pre-cap/memoryview checks,
    # and BolEvent / BolSequence validation.
    from indian_percussion import Bol, BolEvent, BolSequence

    mr = ModalResonator(48_000.0, 220.0, 0.2, 1.0)
    for bad_bank in (
        lambda: ModalBank(float("nan"), [mr]),
        lambda: ModalBank(48_000.0, None),  # type: ignore[arg-type]
        lambda: ModalBank(48_000.0, memoryview(b"ab")),  # type: ignore[arg-type]
        lambda: ModalBank(48_000.0, []),
        lambda: ModalBank(48_000.0, [mr] * (MAX_MODES + 1)),
        lambda: ModalBank(44_100.0, [mr]),
    ):
        with pytest.raises(PercussionError):
            bad_bank()

    src_modes = [mr]
    bank_def = ModalBank(48_000.0, src_modes)
    src_modes.clear()
    assert len(bank_def) == 1
    with pytest.raises(PercussionError):
        ModalBank.from_specs(48_000.0, 200.0, memoryview(b"abc"))  # type: ignore[arg-type]
    with pytest.raises(PercussionError):
        bank_def.configure_stroke(memoryview(b"a"), 1.0)  # type: ignore[arg-type]
    with pytest.raises(PercussionError):
        BolSequence(memoryview(b"ab"), 1.0)  # type: ignore[arg-type]
    with pytest.raises(PercussionError):
        BolSequence(range(MAX_BOL_TOKENS + 1), 1.0)  # type: ignore[arg-type]
    with pytest.raises(PercussionError):
        BolSequence([BolEvent(Bol.DHA, 0.0, 1.0, 0.8, False)], -1.0)
    with pytest.raises(PercussionError):
        BolSequence([BolEvent(Bol.DHA, 0.0, 1.0, 0.8, False)], True)  # type: ignore[arg-type]
    with pytest.raises(PercussionError):
        BolEvent("Dha", 0.0, 1.0, 0.8, False)  # type: ignore[arg-type]
    with pytest.raises(PercussionError):
        BolEvent(Bol.DHA, -1.0, 1.0, 0.8, False)

    # Round-2 Regression #6: validator bounds, non-str field, BolEvent caps,
    # Modal drive/in-place guards.
    from indian_percussion.error import (
        max_derived_freq_hz,
        validate_finite,
        validate_positive_range_finite,
        validate_range_finite,
        validate_u64,
    )

    for bad_call in (
        lambda: validate_finite(None, 1.0),  # type: ignore[arg-type]
        lambda: validate_u64(None, 1),  # type: ignore[arg-type]
        lambda: validate_range_finite(None, 1.0, 0.0, 2.0),  # type: ignore[arg-type]
        lambda: validate_range_finite("x", 1.0, math.nan, 2.0),
        lambda: validate_range_finite("x", 1.0, 2.0, 1.0),
        lambda: validate_positive_range_finite(None, 1.0, 0.1, 2.0),  # type: ignore[arg-type]
        lambda: validate_positive_range_finite("x", 1.0, math.nan, 2.0),
        lambda: validate_positive_range_finite("x", 1.0, 2.0, 1.0),
        lambda: validate_positive_range_finite("x", 1.0, 0.0, 0.0),
        lambda: max_derived_freq_hz(0.0),
        lambda: max_derived_freq_hz(math.nan),
        lambda: BolEvent(Bol.DHA, 1.0e12, 1.0, 0.8, False),
        lambda: BolEvent(Bol.DHA, 0.0, 5e-324, 0.8, False),
        lambda: BolEvent(Bol.DHA, 0.0, 1.0e12, 0.8, False),
        lambda: mr.process(None),  # type: ignore[arg-type]
        lambda: mr.process(10**400),  # type: ignore[arg-type]
        lambda: bank_def.process_sample(True),  # type: ignore[arg-type]
        lambda: bank_def.process_sample(10**400),  # type: ignore[arg-type]
        lambda: HelmholtzCavity(48_000.0, 200.0, 0.2, 0.5, 1.0).process_sample(None),  # type: ignore[arg-type]
        lambda: bank_def.modulate_in_place(0.01, 1.0),
        lambda: bank_def.set_stroke_weights_in_place(memoryview(b"a"), 1.0),  # type: ignore[arg-type]
    ):
        with pytest.raises(PercussionError):
            bad_call()
    # Transactional rollback of set_stroke_weights_in_place on multi-mode bank
    mr2 = ModalResonator(48_000.0, 440.0, 0.2, 1.0)
    two_bank = ModalBank(48_000.0, [mr.clone(), mr2])
    with pytest.raises(PercussionError):
        two_bank.set_stroke_weights_in_place([2.5, math.nan], 1.0)
    assert two_bank.modes()[0].pole_radius() == mr.pole_radius()
