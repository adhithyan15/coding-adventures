"""Hostile input tests covering CWE-20, CWE-190, CWE-400, CWE-674, and CWE-1333."""

from __future__ import annotations

import math

import pytest

from indian_music_theory import (
    MAX_CURVE_POINTS,
    MAX_ERROR_MESSAGE_BYTES,
    MAX_MPE_BYTES,
    MAX_MPE_EVENTS,
    MAX_SA_HZ,
    MAX_SCL_BYTES,
    MAX_SCL_CENTS,
    MAX_SCL_DEGREES,
    MAX_TALA_BEATS,
    MAX_TIHAI_BEATS,
    MIN_SA_HZ,
    AngaKind,
    BeatMarker,
    ChannelPressure,
    CurvePoint,
    Layakari,
    MeendKind,
    MelakartaSwaras,
    MpeConfiguration,
    MusicTheoryError,
    NoteOff,
    NoteOn,
    PitchBend,
    Raga,
    RagaId,
    RationalRatio,
    RpnPitchBendRange,
    ScalaScale,
    SclPitch,
    SlideCc74,
    Swara,
    SwaraStep,
    Tala,
    TalaDivision,
    TalaId,
    Tradition,
    configure_lower_zone,
    encode_midi_messages,
    export_ornament_note,
    find_raga_by_name,
    find_tihai_candidates,
    gcd_u64,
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
    parse_scl,
    shruti_frequency_hz,
    shruti_info,
    shruti_ratio,
    thaat_info,
    tihai_solve,
    validate_sa_hz,
)
from indian_music_theory.error import (
    I64_MAX,
    I64_MIN,
    U64_MAX,
    flush_denormal,
    validate_finite_range,
)


def test_hostile_bool_and_huge_int_rejections() -> None:
    for bad_bool in (True, False):
        with pytest.raises(MusicTheoryError):
            shruti_ratio(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            shruti_info(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            melakarta_swaras(bad_bool)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            tihai_solve(bad_bool, 4, 1)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            mpe_pitch_bend_14bit(bad_bool, 48)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            mpe_pitch_bend_14bit(0, bad_bool)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            mpe_pitch_bend_14bit_f64(bad_bool, 48)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            RationalRatio.new(bad_bool, 1)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            gcd_u64(bad_bool, 2)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            generate_meend_curve(bad_bool, 0.0, 1.0, 4, MeendKind.LINEAR)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            generate_meend_curve(0.0, 0.0, 1.0, bad_bool, MeendKind.LINEAR)  # type: ignore[arg-type]

    huge_int = 1 << 1021
    for bad_num in (huge_int, -huge_int):
        with pytest.raises(MusicTheoryError):
            validate_sa_hz(bad_num)
        with pytest.raises(MusicTheoryError):
            generate_meend_curve(bad_num, 0.0, 1.0, 4, MeendKind.LINEAR)
        with pytest.raises(MusicTheoryError):
            mpe_pitch_bend_14bit_f64(bad_num, 48)

    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit(I64_MAX + 1, 48)
    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit(I64_MIN - 1, 48)
    with pytest.raises(MusicTheoryError):
        RationalRatio.new(U64_MAX + 1, 1)
    with pytest.raises(MusicTheoryError):
        RationalRatio(U64_MAX + 1, 1)


def test_hostile_ftz_after_bounds_check() -> None:
    # Negative subnormal must fail range check BEFORE FTZ could turn it to +0.0.
    with pytest.raises(MusicTheoryError):
        validate_finite_range("depth", -1.0e-35, 0.0, 100.0)
    with pytest.raises(MusicTheoryError):
        generate_gamaka_curve(0.0, -1.0e-35, 5.0, 1.0, 4)
    with pytest.raises(MusicTheoryError):
        generate_andolan_curve(0.0, -1.0e-35, 2.0, 1.0, 4)
    with pytest.raises(MusicTheoryError):
        generate_meend_curve(0.0, 100.0, -1.0e-35, 4, MeendKind.LINEAR)

    # Positive subnormal inside [0.0, 100.0] passes range check and flushes to +0.0.
    flushed = validate_finite_range("depth", -1.0e-35, -10.0, 100.0)
    assert flushed == 0.0 and math.copysign(1.0, flushed) > 0.0
    assert math.copysign(1.0, flush_denormal(-0.0)) > 0.0


def test_hostile_cwe20_shruti_and_tonic_bounds() -> None:
    for idx in range(22, 256):
        with pytest.raises(MusicTheoryError) as exc_info:
            shruti_ratio(idx)
        assert exc_info.value.kind == "InvalidInput"
        with pytest.raises(MusicTheoryError):
            shruti_info(idx)

    for bad_sa in (
        math.nan,
        math.inf,
        -math.inf,
        0.0,
        -240.0,
        MIN_SA_HZ - 0.001,
        MAX_SA_HZ + 0.001,
        1e12,
    ):
        with pytest.raises(MusicTheoryError):
            validate_sa_hz(bad_sa)
        with pytest.raises(MusicTheoryError):
            shruti_frequency_hz(0, bad_sa, 0)

    with pytest.raises(MusicTheoryError):
        shruti_frequency_hz(0, 240.0, -9)
    with pytest.raises(MusicTheoryError):
        shruti_frequency_hz(0, 240.0, 9)
    with pytest.raises(MusicTheoryError):
        RationalRatio.new(0, 1)
    with pytest.raises(MusicTheoryError):
        RationalRatio.new(1, 0)
    with pytest.raises(MusicTheoryError):
        RationalRatio.new(0, 0)

    valid = RationalRatio.new(3, 2)
    for bad in (RationalRatio(0, 0), RationalRatio(1, 0), RationalRatio(0, 1)):
        with pytest.raises(MusicTheoryError):
            bad.checked_mul(valid)
        with pytest.raises(MusicTheoryError):
            valid.checked_mul(bad)
        with pytest.raises(MusicTheoryError):
            bad.checked_div(valid)
        with pytest.raises(MusicTheoryError):
            valid.checked_div(bad)
        with pytest.raises(MusicTheoryError):
            bad.normalize_to_octave()
        with pytest.raises(MusicTheoryError):
            bad.to_frequency_hz(240.0, 0)
        assert math.isnan(bad.to_f64())
        assert math.isnan(bad.to_cents())

    with pytest.raises(MusicTheoryError):
        valid.checked_mul("bad")  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        valid.checked_div("bad")  # type: ignore[arg-type]

    unreduced = RationalRatio(2, 4)
    reduced = RationalRatio(1, 2)
    assert unreduced != reduced
    assert unreduced > reduced
    assert reduced < unreduced
    assert not (unreduced <= reduced)
    assert not (reduced >= unreduced)
    with pytest.raises(TypeError):
        _ = unreduced < "other"  # type: ignore[operator]
    assert RationalRatio(0, 1) < RationalRatio(0, 2)


def test_hostile_cwe20_cwe400_cwe1333_scl_parser() -> None:
    too_big = "!" * (MAX_SCL_BYTES + 1)
    with pytest.raises(MusicTheoryError) as exc_info:
        parse_scl(too_big)
    assert exc_info.value.kind == "CapacityExceeded"

    too_big_utf8 = "स" * (MAX_SCL_BYTES // 2)
    with pytest.raises(MusicTheoryError) as exc_info:
        parse_scl(too_big_utf8)
    assert exc_info.value.kind == "CapacityExceeded"

    too_many_degrees = f"Too many\n{MAX_SCL_DEGREES + 1}\n"
    with pytest.raises(MusicTheoryError) as exc_info:
        parse_scl(too_many_degrees)
    assert exc_info.value.kind == "CapacityExceeded"

    flood = ("! comment\n" * 4000) + "Safe\n1\n2/1\n"
    assert len(flood) <= MAX_SCL_BYTES
    parsed = parse_scl(flood)
    assert len(parsed.degrees) == 1

    # 5000-digit integer must not trigger int_max_str_digits ValueError DoS.
    huge_digits = "9" * 5000
    with pytest.raises(MusicTheoryError) as exc_info:
        parse_scl(f"Huge digits\n1\n{huge_digits}/1\n")
    assert exc_info.value.kind == "MalformedScale"

    bad_docs = [
        "",
        "! only comments\n! still comment\n",
        "Only description\n",
        "Bad count\n-1\n",
        "Bad count\n+3\n100.0\n200.0\n300.0\n",
        "Zero denom\n1\n3/0\n",
        "Zero num\n1\n0/3\n",
        "Zero int\n1\n0\n",
        "Unison ratio\n1\n1/1\n",
        "Unison int\n1\n1\n",
        "Sub-unison ratio\n1\n1/2\n",
        "Sub-unison extreme\n1\n1/18446744073709551615\n",
        "Double slash\n1\n3/2/1\n",
        "Mixed dot slash\n1\n1.5/2\n",
        "Underscore cents\n1\n1_00.0\n",
        "NaN cents\n1\nNaN.\n",
        "Inf cents\n1\ninf.\n",
        "Negative cents\n1\n-100.0\n",
        "Zero cents\n1\n0.0\n",
        f"Over max cents\n1\n{MAX_SCL_CENTS + 1.0:.1f}\n",
        "U64 overflow\n1\n18446744073709551616/1\n",
        "Too few lines\n2\n100.0\n",
        "Extra pitch lines\n1\n100.0\n200.0\n",
        "Empty pitch line\n1\n! inline only\n",
        "Non-ASCII digit\n1\n²/1\n",
    ]
    for doc in bad_docs:
        with pytest.raises(MusicTheoryError):
            parse_scl(doc)

    with pytest.raises(MusicTheoryError):
        parse_scl(b"bytes not str")  # type: ignore[arg-type]

    zero_deg = parse_scl("Empty scale\n0\n")
    assert zero_deg.frequency_for_degree(240.0, 0) == 240.0
    with pytest.raises(MusicTheoryError):
        zero_deg.frequency_for_degree(240.0, 1)

    mutated = parse_scl("Valid\n1\n2/1\n")
    with pytest.raises(MusicTheoryError):
        mutated.frequency_for_degree(240.0, 1025)
    mutated.degrees[0] = SclPitch.Ratio(RationalRatio(1, 4))
    with pytest.raises(MusicTheoryError):
        mutated.frequency_for_degree(20.0, 512)
    mutated.degrees[0] = SclPitch.Cents(math.nan)
    with pytest.raises(MusicTheoryError):
        mutated.frequency_for_degree(240.0, 1)
    mutated.degrees[0] = SclPitch.Cents(1e9)
    assert math.isinf(mutated.degrees[0].to_multiplier())
    with pytest.raises(MusicTheoryError):
        mutated.frequency_for_degree(240.0, 1)
    mutated.degrees[0] = SclPitch.Ratio(RationalRatio(0, 1))
    with pytest.raises(MusicTheoryError):
        mutated.frequency_for_degree(240.0, 1)


def test_hostile_cwe190_rational_and_tihai_overflow() -> None:
    huge = RationalRatio.new(U64_MAX, 2)
    with pytest.raises(MusicTheoryError) as exc_info:
        huge.checked_mul(huge)
    assert exc_info.value.kind == "Overflow"

    tiny = RationalRatio.new(1, U64_MAX)
    with pytest.raises(MusicTheoryError) as exc_info:
        huge.checked_div(tiny)
    assert exc_info.value.kind == "Overflow"

    with pytest.raises(MusicTheoryError):
        tihai_solve(0, 4, 0)
    with pytest.raises(MusicTheoryError):
        tihai_solve(MAX_TALA_BEATS + 1, 4, 0)
    with pytest.raises(MusicTheoryError):
        tihai_solve(16, 0, 0)
    with pytest.raises(MusicTheoryError):
        tihai_solve(16, MAX_TIHAI_BEATS + 1, 0)
    with pytest.raises(MusicTheoryError):
        tihai_solve(16, 4, MAX_TIHAI_BEATS + 1)
    with pytest.raises(MusicTheoryError):
        tihai_solve(U64_MAX, U64_MAX, U64_MAX)

    with pytest.raises(MusicTheoryError):
        find_tihai_candidates(0, 2, 2, True)
    with pytest.raises(MusicTheoryError):
        find_tihai_candidates(16, 0, 2, True)
    with pytest.raises(MusicTheoryError):
        find_tihai_candidates(16, 65, 2, True)
    with pytest.raises(MusicTheoryError):
        find_tihai_candidates(16, 2, 200, True)
    with pytest.raises(MusicTheoryError):
        find_tihai_candidates(16, 2, 2, 1)  # type: ignore[arg-type]


def test_hostile_melakarta_raga_tala_bounds() -> None:
    with pytest.raises(MusicTheoryError):
        melakarta_swaras(0)
    with pytest.raises(MusicTheoryError):
        melakarta_info(0)
    for invalid in range(73, 256):
        with pytest.raises(MusicTheoryError):
            melakarta_swaras(invalid)
        with pytest.raises(MusicTheoryError):
            melakarta_info(invalid)

    with pytest.raises(MusicTheoryError):
        find_raga_by_name("")
    with pytest.raises(MusicTheoryError):
        find_raga_by_name("a" * 200)
    with pytest.raises(MusicTheoryError):
        find_raga_by_name("NotARaga")
    with pytest.raises(MusicTheoryError):
        find_raga_by_name(123)  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        thaat_info("Bilawal")  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        get_raga("Yaman")  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        get_tala("Teental")  # type: ignore[arg-type]

    teental = get_tala(TalaId.TEENTAL)
    for bad_bpm in (math.nan, math.inf, 0.0, -60.0, 9.9, 1000.1):
        with pytest.raises(MusicTheoryError):
            teental.cycle_duration_seconds(bad_bpm, Layakari.BARABAR)
    with pytest.raises(MusicTheoryError):
        teental.cycle_duration_seconds(120.0, "Barabar")  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        BeatMarker("Bad")
    with pytest.raises(MusicTheoryError):
        BeatMarker("Sam", 1)
    with pytest.raises(MusicTheoryError):
        AngaKind("Bad")
    with pytest.raises(MusicTheoryError):
        AngaKind("Vibhag", 4)
    with pytest.raises(MusicTheoryError):
        SwaraStep("Sa", 0, 0)  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        MelakartaSwaras(1, 1, 1, 1, 256)


def test_hostile_ornament_and_mpe_caps_and_sequences() -> None:
    for bad_f in (math.nan, math.inf, -math.inf):
        with pytest.raises(MusicTheoryError):
            generate_meend_curve(bad_f, 0.0, 1.0, 8, MeendKind.LINEAR)
        with pytest.raises(MusicTheoryError):
            generate_meend_curve(0.0, bad_f, 1.0, 8, MeendKind.LINEAR)
        with pytest.raises(MusicTheoryError):
            generate_meend_curve(0.0, 100.0, bad_f, 8, MeendKind.LINEAR)
        with pytest.raises(MusicTheoryError):
            generate_gamaka_curve(0.0, bad_f, 5.0, 1.0, 8)
        with pytest.raises(MusicTheoryError):
            generate_gamaka_curve(0.0, 50.0, bad_f, 1.0, 8)
        with pytest.raises(MusicTheoryError):
            generate_andolan_curve(0.0, bad_f, 2.0, 1.0, 8)
        with pytest.raises(MusicTheoryError):
            generate_kan_swar_curve(100.0, 0.0, bad_f, 1.0, 8)
        with pytest.raises(MusicTheoryError):
            mpe_pitch_bend_14bit_f64(bad_f, 48)

    with pytest.raises(MusicTheoryError):
        generate_meend_curve(0.0, 100.0, 1.0, 0, MeendKind.LINEAR)
    with pytest.raises(MusicTheoryError) as exc_info:
        generate_meend_curve(
            0.0, 100.0, 1.0, MAX_CURVE_POINTS + 1, MeendKind.LINEAR
        )
    assert exc_info.value.kind == "CapacityExceeded"
    with pytest.raises(MusicTheoryError):
        generate_meend_curve(0.0, 100.0, 1.0, 8, "Linear")  # type: ignore[arg-type]

    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit(0, 0)
    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit(0, 97)
    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit(I64_MAX, 48)
    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit(I64_MIN, 48)
    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit_f64(0.0, 0)
    with pytest.raises(MusicTheoryError):
        mpe_pitch_bend_14bit_f64(4800.1, 48)
    with pytest.raises(MusicTheoryError):
        configure_lower_zone(0, 48)
    with pytest.raises(MusicTheoryError):
        configure_lower_zone(16, 48)
    with pytest.raises(MusicTheoryError):
        configure_lower_zone(4, 0)

    valid_pt = CurvePoint(0.0, 0.0, 64, 64)
    for bad_seq in ("abc", b"abc", bytearray(b"abc"), 42):
        with pytest.raises(MusicTheoryError):
            export_ornament_note(1, 60, 100, bad_seq, 48)  # type: ignore[arg-type]
        with pytest.raises(MusicTheoryError):
            encode_midi_messages(bad_seq)  # type: ignore[arg-type]

    with pytest.raises(MusicTheoryError):
        export_ornament_note(0, 60, 100, [valid_pt], 48)
    with pytest.raises(MusicTheoryError):
        export_ornament_note(16, 60, 100, [valid_pt], 48)
    with pytest.raises(MusicTheoryError):
        export_ornament_note(1, 128, 100, [valid_pt], 48)
    with pytest.raises(MusicTheoryError):
        export_ornament_note(1, 60, 128, [valid_pt], 48)
    with pytest.raises(MusicTheoryError):
        export_ornament_note(1, 60, 100, [], 48)
    with pytest.raises(MusicTheoryError):
        export_ornament_note(1, 60, 100, ["not a point"], 48)  # type: ignore[list-item]
    with pytest.raises(MusicTheoryError) as exc_info:
        export_ornament_note(1, 60, 100, [valid_pt] * (MAX_MPE_EVENTS // 3 + 1), 48)
    assert exc_info.value.kind == "CapacityExceeded"

    oversized_events = [PitchBend(1, 8192)] * (MAX_MPE_EVENTS + 1)
    with pytest.raises(MusicTheoryError) as exc_info:
        encode_midi_messages(oversized_events)
    assert exc_info.value.kind == "CapacityExceeded"

    # Bad event fields in encode_midi_messages
    for bad_ev in (
        MpeConfiguration(1, 4),
        MpeConfiguration(0, 16),
        RpnPitchBendRange(16, 48, 0),
        NoteOn(0, 128, 100),
        NoteOff(0, 60, 128),
        PitchBend(0, 16384),
        SlideCc74(0, 128),
        ChannelPressure(0, 128),
        "not an event",
    ):
        with pytest.raises(MusicTheoryError):
            encode_midi_messages([bad_ev])  # type: ignore[list-item]

    assert MAX_MPE_BYTES >= 1_048_576

    # O(1) bounded error messages even with multibyte UTF-8
    long_utf8 = "स" * 300
    err = MusicTheoryError.invalid_input(long_utf8)
    assert err.kind == "InvalidInput"
    assert len(err.message.encode("utf-8")) <= MAX_ERROR_MESSAGE_BYTES
    assert err.message.endswith("...")

    # Mutated ScalaScale defensive copy check
    orig_list = [SclPitch.Cents(100.0)]
    scale = ScalaScale("copy test", orig_list)
    orig_list.append(SclPitch.Cents(200.0))
    assert len(scale.degrees) == 1

    # Regression #4: ScalaScale, SclPitch, TalaDivision, Tala, Raga, memoryview, pre-cap
    for bad_deg in (None, 123, memoryview(b"ab")):
        with pytest.raises(MusicTheoryError):
            ScalaScale("x", bad_deg)  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError) as exc_info:
        ScalaScale("x", [SclPitch.Cents(100.0)] * (MAX_SCL_DEGREES + 1))
    assert exc_info.value.kind == "CapacityExceeded"
    with pytest.raises(MusicTheoryError) as exc_info:
        ScalaScale("x", range(5_000_000))  # type: ignore[arg-type]
    assert exc_info.value.kind == "CapacityExceeded"
    with pytest.raises(MusicTheoryError):
        SclPitch.Cents(10**400)
    with pytest.raises(MusicTheoryError):
        SclPitch(cents=10**400)  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        TalaDivision("bad", BeatMarker.sam(), AngaKind.vibhag())  # type: ignore[arg-type]
    with pytest.raises(MusicTheoryError):
        Tala(
            TalaId.TEENTAL,
            "Bad",
            10**400,
            (TalaDivision(4, BeatMarker.sam(), AngaKind.vibhag()),),
        )
    with pytest.raises(MusicTheoryError):
        Tala(
            TalaId.TEENTAL,
            "Bad",
            2_000_000,
            (TalaDivision(2_000_000, BeatMarker.sam(), AngaKind.vibhag()),),
        )
    with pytest.raises(MusicTheoryError):
        Tala(
            TalaId.TEENTAL,
            "Mismatch",
            16,
            (TalaDivision(4, BeatMarker.sam(), AngaKind.vibhag()),),
        )
    with pytest.raises(MusicTheoryError):
        Raga(
            RagaId.YAMAN,
            "Bad",
            Tradition.HINDUSTANI,
            None,
            None,
            "bad",  # type: ignore[arg-type]
            (),
            Swara.SA,
            Swara.PA,
            (),
            "Evening",
        )
    with pytest.raises(MusicTheoryError) as exc_info:
        encode_midi_messages(range(5_000_000))  # type: ignore[arg-type]
    assert exc_info.value.kind == "CapacityExceeded"
    with pytest.raises(MusicTheoryError):
        encode_midi_messages(memoryview(b"abc"))  # type: ignore[arg-type]
