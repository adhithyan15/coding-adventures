"""Unit and Warrant-parity tests for `indian_music_theory` (`IND01`)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from indian_music_theory import (
    CANONICAL_RAGAS,
    CANONICAL_TALAS,
    CHAKRA_NAMES,
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    DEFAULT_SA_HZ,
    MELAKARTA_COUNT,
    MELAKARTA_NAMES,
    SHRUTI_COUNT,
    SHRUTI_TABLE,
    THAAT_COUNT,
    THAAT_TABLE,
    AngaKind,
    BeatMarker,
    ChannelPressure,
    Laya,
    Layakari,
    MeendKind,
    MelakartaSwaras,
    MpeConfiguration,
    NoteOff,
    NoteOn,
    PitchBend,
    PitchBend14,
    RagaId,
    RationalRatio,
    RpnPitchBendRange,
    ScalaScale,
    SclPitch,
    SlideCc74,
    Swara,
    SwaraStep,
    TalaDivision,
    TalaId,
    Thaat,
    TihaiPlan,
    Tradition,
    configure_lower_zone,
    encode_midi_messages,
    export_22_shruti_scl,
    export_ornament_note,
    find_raga_by_name,
    find_tihai_candidates,
    gcd_u64,
    gcd_u128,
    generate_andolan_curve,
    generate_gamaka_curve,
    generate_kan_swar_curve,
    generate_meend_curve,
    get_raga,
    get_tala,
    melakarta_info,
    melakarta_swaras,
    mpe_pitch_bend_14bit,
    mpe_pitch_bend_14bit_f64,
    mpe_pitch_bend_14bit_record,
    parse_scl,
    shruti_frequency_hz,
    shruti_info,
    shruti_ratio,
    thaat_info,
    tihai_solve,
    validate_sa_hz,
)


def test_warrant_known_examples() -> None:
    assert shruti_ratio(0) == RationalRatio.new(1, 1)
    assert shruti_ratio(7) == RationalRatio.new(5, 4)
    assert shruti_ratio(13) == RationalRatio.new(3, 2)
    assert shruti_ratio(21) == RationalRatio.new(243, 128)

    assert melakarta_swaras(1) == MelakartaSwaras(1, 1, 1, 1, 1)
    assert melakarta_swaras(15) == MelakartaSwaras(1, 3, 1, 1, 3)
    assert melakarta_swaras(29) == MelakartaSwaras(2, 3, 1, 2, 3)
    assert melakarta_swaras(65) == MelakartaSwaras(2, 3, 2, 2, 3)
    assert melakarta_swaras(72) == MelakartaSwaras(3, 3, 2, 3, 3)

    assert tihai_solve(16, 5, 1) == TihaiPlan(17, 2, 15)
    assert tihai_solve(16, 4, 2) == TihaiPlan(16, 1, 0)

    assert mpe_pitch_bend_14bit(0, 48) == 8192
    assert mpe_pitch_bend_14bit(4800, 48) == 16383
    assert mpe_pitch_bend_14bit(-4800, 48) == 0
    assert mpe_pitch_bend_14bit_record(0, 48) == PitchBend14(8192)
    assert mpe_pitch_bend_14bit(-1, 48) == 8191
    assert mpe_pitch_bend_14bit(1, 48) == 8193


def test_shruti_table_and_rational_arithmetic() -> None:
    assert len(SHRUTI_TABLE) == SHRUTI_COUNT
    for idx, info in enumerate(SHRUTI_TABLE):
        assert info.index == idx
        assert shruti_info(idx) == info
        assert gcd_u64(info.ratio.num, info.ratio.den) == 1
        assert info.ratio.num >= info.ratio.den
        assert info.ratio.num < 2 * info.ratio.den
        if idx > 0:
            assert SHRUTI_TABLE[idx - 1].ratio < info.ratio
            assert SHRUTI_TABLE[idx - 1].ratio <= info.ratio
            assert info.ratio > SHRUTI_TABLE[idx - 1].ratio
            assert info.ratio >= SHRUTI_TABLE[idx - 1].ratio

    assert gcd_u64(54, 24) == 6
    assert gcd_u64(0, 15) == 15
    assert gcd_u128(108, 48) == 12

    g = RationalRatio.new(5, 4)
    p = RationalRatio.new(3, 2)
    assert g.checked_mul(p) == RationalRatio.new(15, 8)
    assert p.checked_div(g) == RationalRatio.new(6, 5)
    assert RationalRatio.new(9, 4).normalize_to_octave() == RationalRatio.new(9, 8)
    assert RationalRatio.new(3, 8).normalize_to_octave() == RationalRatio.new(3, 2)
    assert str(p) == "3/2"
    assert abs(p.to_cents() - 701.9550008653875) < 1e-9

    assert abs(shruti_frequency_hz(13, 240.0, 0) - 360.0) < 1e-12
    assert abs(shruti_frequency_hz(0, 240.0, 1) - 480.0) < 1e-12
    assert abs(validate_sa_hz(DEFAULT_SA_HZ) - DEFAULT_SA_HZ) < 1e-12


def test_scl_round_trip_and_degree_mapping() -> None:
    scl_text = export_22_shruti_scl()
    scale = parse_scl(scl_text)
    assert scale.description == "22-Shruti"
    assert len(scale.degrees) == 22
    assert scale.degrees[0] == SclPitch.Ratio(RationalRatio.new(256, 243))
    assert scale.degrees[21] == SclPitch.Ratio(RationalRatio.new(2, 1))
    assert abs(scale.period_multiplier() - 2.0) < 1e-12
    assert abs(scale.frequency_for_degree(240.0, 0) - 240.0) < 1e-12
    assert abs(scale.frequency_for_degree(240.0, 13) - 360.0) < 1e-10
    assert abs(scale.frequency_for_degree(240.0, -22) - 120.0) < 1e-10

    doc = "! 12-TET\n12-tone equal\n3\n100.0 ! m2\n200.0\n2\n"
    cents_scale = parse_scl(doc)
    assert len(cents_scale.degrees) == 3
    assert cents_scale.degrees[0] == SclPitch.Cents(100.0)
    assert abs(cents_scale.degrees[0].to_cents() - 100.0) < 1e-12
    assert abs(cents_scale.degrees[2].to_cents() - 1200.0) < 1e-9
    assert cents_scale.degrees[2] == SclPitch.Ratio(RationalRatio.new(2, 1))

    empty_scale = ScalaScale("empty", [])
    assert empty_scale.period_multiplier() == 2.0
    assert empty_scale.frequency_for_degree(240.0, 0) == 240.0


def test_thaats_melakartas_and_canonical_ragas() -> None:
    assert len(THAAT_TABLE) == THAAT_COUNT
    for thaat in Thaat:
        info = thaat_info(thaat)
        assert info.thaat is thaat
        assert len(info.swaras) == 7
        assert len(info.shruti_indices) == 7

    for sw in Swara:
        assert len(sw.symbol()) >= 1
        assert 0 <= sw.default_shruti_index() < 22

    assert len(CHAKRA_NAMES) == 12
    assert len(MELAKARTA_NAMES) == MELAKARTA_COUNT
    seen_names: set[str] = set()
    for num in range(1, MELAKARTA_COUNT + 1):
        m_info = melakarta_info(num)
        assert m_info.number == num
        assert 1 <= m_info.chakra_index <= 12
        assert m_info.swaras.r <= m_info.swaras.g <= 3
        assert m_info.swaras.m in (1, 2)
        assert m_info.swaras.d <= m_info.swaras.n <= 3
        assert len(m_info.shruti_indices) == 7
        for sh in m_info.shruti_indices:
            assert 0 <= sh < 22
        seen_names.add(m_info.name)
    assert len(seen_names) == 72

    assert len(CANONICAL_RAGAS) == 17
    for raga in CANONICAL_RAGAS:
        assert get_raga(raga.id) == raga
        assert raga.tradition in (Tradition.HINDUSTANI, Tradition.CARNATIC)
        assert len(raga.aroha) > 0
        assert len(raga.avaroha) > 0
        assert len(raga.pakad) > 0
        aroha_hz = raga.aroha_frequencies_hz(DEFAULT_SA_HZ)
        avaroha_hz = raga.avaroha_frequencies_hz(DEFAULT_SA_HZ)
        assert len(aroha_hz) == len(raga.aroha)
        assert len(avaroha_hz) == len(raga.avaroha)
        assert all(math.isfinite(f) and f > 0.0 for f in aroha_hz + avaroha_hz)

    darbari = find_raga_by_name("  darbari kanada ")
    assert darbari.id is RagaId.DARBARI_KANADA
    step = SwaraStep(Swara.PA, 13, 0)
    assert step.ratio() == RationalRatio.new(3, 2)


def test_tala_and_tihai_engine() -> None:
    assert len(CANONICAL_TALAS) == 12
    for tala in CANONICAL_TALAS:
        assert get_tala(tala.id) == tala
        assert sum(d.beats for d in tala.divisions) == tala.total_beats
        markers = tala.beat_markers()
        assert len(markers) == tala.total_beats
        dur = tala.cycle_duration_seconds(120.0, Layakari.BARABAR)
        assert dur > 0.0

    teental = get_tala(TalaId.TEENTAL)
    assert abs(teental.cycle_duration_seconds(60.0, Layakari.DUGUN) - 8.0) < 1e-12
    assert Laya.VILAMBIT.default_bpm() == 45.0
    assert Laya.MADHYA.default_bpm() == 100.0
    assert Laya.DRUT.default_bpm() == 200.0
    assert Layakari.AADI.ratio() == RationalRatio.new(3, 2)
    assert AngaKind.anudrutam() == AngaKind("Anudrutam")
    assert TalaDivision(1, BeatMarker.sam(), AngaKind.anudrutam()).beats == 1

    for beats in (3, 5, 6, 7, 8, 10, 12, 14, 16):
        candidates = find_tihai_candidates(beats, 2, 4, True)
        assert len(candidates) > 0
        for p, g, plan in candidates:
            assert plan.start_beat == 0
            assert (plan.start_beat + plan.total_span) % beats == 0
            assert plan.total_span == 3 * p + 2 * g

    all_candidates = find_tihai_candidates(16, 1, 2, False)
    assert len(all_candidates) > 0


def test_ornaments_and_mpe_export() -> None:
    for kind in MeendKind:
        curve = generate_meend_curve(0.0, 203.91, 0.5, 16, kind)
        assert len(curve) == 16
        assert abs(curve[0].pitch_cents - 0.0) < 1e-12
        assert abs(curve[-1].pitch_cents - 203.91) < 1e-9

    single = generate_meend_curve(100.0, 200.0, 0.5, 1, MeendKind.LINEAR)
    assert len(single) == 1
    assert single[0].time_seconds == 0.0

    gamaka = generate_gamaka_curve(386.31, 100.0, 6.0, 0.5, 32)
    assert len(gamaka) == 32
    andolan = generate_andolan_curve(315.64, 30.0, 2.0, 0.5, 32)
    assert len(andolan) == 32
    kan = generate_kan_swar_curve(386.31, 203.91, 0.2, 0.4, 32)
    assert abs(kan[0].pitch_cents - 386.31) < 1e-9
    assert abs(kan[-1].pitch_cents - 203.91) < 1e-9

    zone = configure_lower_zone(4, DEFAULT_MPE_BEND_RANGE_SEMITONES)
    assert len(zone) == 6
    assert isinstance(zone[0], MpeConfiguration)
    assert isinstance(zone[1], RpnPitchBendRange)

    events = list(zone)
    events.extend(
        export_ornament_note(
            1, 60, 100, kan, DEFAULT_MPE_BEND_RANGE_SEMITONES
        )
    )
    events.extend(
        [
            NoteOn(channel=2, note=62, velocity=90),
            PitchBend(channel=2, value_14bit=8192),
            SlideCc74(channel=2, value=64),
            ChannelPressure(channel=2, value=80),
            NoteOff(channel=2, note=62, velocity=0),
        ]
    )
    raw = encode_midi_messages(events)
    assert isinstance(raw, bytes)
    assert raw[0] == 0xB0
    assert raw[-3:] == b"\x82\x3e\x00"
    assert mpe_pitch_bend_14bit_f64(0.0, 48) == 8192
    assert mpe_pitch_bend_14bit_f64(4800.0, 48) == 16383
    assert mpe_pitch_bend_14bit_f64(-4800.0, 48) == 0


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-music-theory/test_indian_music_theory", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
