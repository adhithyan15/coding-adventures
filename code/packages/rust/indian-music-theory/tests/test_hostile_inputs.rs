//! Hostile input tests covering CWE-20, CWE-190, CWE-400, CWE-674, and CWE-1333 (`IND01` / `VER15`).

use indian_music_theory::{
    configure_lower_zone, encode_midi_messages, export_ornament_note, find_raga_by_name,
    find_tihai_candidates, generate_andolan_curve, generate_gamaka_curve, generate_kan_swar_curve,
    generate_meend_curve, get_tala, melakarta_info, melakarta_swaras, mpe_pitch_bend_14bit,
    mpe_pitch_bend_14bit_f64, parse_scl, shruti_frequency_hz, shruti_info, shruti_ratio,
    tihai_solve, validate_sa_hz, CurvePoint, Layakari, MeendKind, MpeEvent, MusicTheoryError,
    RationalRatio, TalaId, MAX_CURVE_POINTS, MAX_ERROR_MESSAGE_BYTES, MAX_MPE_BYTES,
    MAX_MPE_EVENTS, MAX_SA_HZ, MAX_SCL_BYTES, MAX_SCL_CENTS, MAX_SCL_DEGREES, MAX_TALA_BEATS,
    MAX_TIHAI_BEATS, MIN_SA_HZ,
};

#[test]
fn hostile_cwe20_shruti_and_tonic_bounds() {
    for idx in 22..=u8::MAX {
        assert!(matches!(shruti_ratio(idx), Err(MusicTheoryError::InvalidInput(_))));
        assert!(matches!(shruti_info(idx), Err(MusicTheoryError::InvalidInput(_))));
    }

    for bad_sa in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -240.0,
        MIN_SA_HZ - 0.001,
        MAX_SA_HZ + 0.001,
        1e12,
    ] {
        assert!(matches!(validate_sa_hz(bad_sa), Err(MusicTheoryError::InvalidInput(_))));
        assert!(matches!(
            shruti_frequency_hz(0, bad_sa, 0),
            Err(MusicTheoryError::InvalidInput(_))
        ));
    }

    assert!(shruti_frequency_hz(0, 240.0, -9).is_err());
    assert!(shruti_frequency_hz(0, 240.0, 9).is_err());
    assert!(RationalRatio::new(0, 1).is_err());
    assert!(RationalRatio::new(1, 0).is_err());
    assert!(RationalRatio::new(0, 0).is_err());

    // Direct struct-literal hostile values must never panic, loop infinitely, or violate Ord/Eq
    let zero_zero = RationalRatio { num: 0, den: 0 };
    let one_zero = RationalRatio { num: 1, den: 0 };
    let zero_one = RationalRatio { num: 0, den: 1 };
    let valid = RationalRatio::new(3, 2).unwrap();
    for bad in [zero_zero, one_zero, zero_one] {
        assert!(bad.checked_mul(valid).is_err());
        assert!(valid.checked_mul(bad).is_err());
        assert!(bad.checked_mul(bad).is_err());
        assert!(bad.checked_div(valid).is_err());
        assert!(valid.checked_div(bad).is_err());
        assert!(bad.normalize_to_octave().is_err());
        assert!(bad.to_frequency_hz(240.0, 0).is_err());
        assert!(bad.to_f64().is_nan());
        assert!(bad.to_cents().is_nan());
    }

    // Ord/Eq coherence on unreduced and zero struct literals
    let unreduced = RationalRatio { num: 2, den: 4 };
    let reduced = RationalRatio { num: 1, den: 2 };
    assert_ne!(unreduced, reduced);
    assert_ne!(unreduced.cmp(&reduced), std::cmp::Ordering::Equal);
    assert_eq!(unreduced.cmp(&reduced), reduced.cmp(&unreduced).reverse());
    let z2 = RationalRatio { num: 0, den: 2 };
    assert_ne!(zero_one, z2);
    assert_ne!(zero_one.cmp(&z2), std::cmp::Ordering::Equal);
}

#[test]
fn hostile_cwe20_cwe400_cwe1333_scl_parser() {
    // Oversized input (CWE-400)
    let too_big = "!".repeat(MAX_SCL_BYTES + 1);
    assert!(matches!(
        parse_scl(&too_big),
        Err(MusicTheoryError::CapacityExceeded(_))
    ));

    // Oversized degree count (CWE-400)
    let too_many_degrees = format!("Too many\n{}\n", MAX_SCL_DEGREES + 1);
    assert!(matches!(
        parse_scl(&too_many_degrees),
        Err(MusicTheoryError::CapacityExceeded(_))
    ));

    // Pathological comment flood within budget (CWE-1333 / CWE-674: must finish linearly, no regex)
    let mut flood = "! comment\n".repeat(4000);
    flood.push_str("Safe\n1\n2/1\n");
    assert!(flood.len() <= MAX_SCL_BYTES);
    let parsed = parse_scl(&flood).unwrap();
    assert_eq!(parsed.degrees.len(), 1);

    // Malformed pitch lines and mismatches
    let bad_docs = [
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
        "NaN cents\n1\nNaN.\n",
        "Inf cents\n1\ninf.\n",
        "Negative cents\n1\n-100.0\n",
        "Zero cents\n1\n0.0\n",
        &format!("Over max cents\n1\n{:.1}\n", MAX_SCL_CENTS + 1.0),
        "U64 overflow\n1\n18446744073709551616/1\n",
        "Too few lines\n2\n100.0\n",
        "Extra pitch lines\n1\n100.0\n200.0\n",
        "Empty pitch line\n1\n! inline only\n",
    ];
    for doc in bad_docs {
        assert!(
            parse_scl(doc).is_err(),
            "expected malformed .scl rejection for: {doc:?}"
        );
    }

    // 0-degree scale edge cases
    let zero_deg = parse_scl("Empty scale\n0\n").unwrap();
    assert!(zero_deg.frequency_for_degree(240.0, 0).is_ok());
    assert!(zero_deg.frequency_for_degree(240.0, 1).is_err());

    // Mutated public ScalaScale degrees: underflow/subnormals/NaN must be rejected
    let mut mutated = parse_scl("Valid\n1\n2/1\n").unwrap();
    mutated.degrees[0] = indian_music_theory::SclPitch::Ratio(RationalRatio { num: 1, den: 4 });
    assert!(mutated.frequency_for_degree(20.0, 512).is_err());
    mutated.degrees[0] = indian_music_theory::SclPitch::Cents(f64::NAN);
    assert!(mutated.frequency_for_degree(240.0, 1).is_err());
    mutated.degrees[0] = indian_music_theory::SclPitch::Ratio(RationalRatio { num: 0, den: 1 });
    assert!(mutated.frequency_for_degree(240.0, 1).is_err());
}

#[test]
fn hostile_cwe190_rational_and_tihai_overflow() {
    let huge = RationalRatio::new(u64::MAX, 2).unwrap();
    assert!(matches!(
        huge.checked_mul(huge),
        Err(MusicTheoryError::Overflow(_))
    ));
    let tiny = RationalRatio::new(1, u64::MAX).unwrap();
    assert!(matches!(
        huge.checked_div(tiny),
        Err(MusicTheoryError::Overflow(_))
    ));

    // Tihai boundary rejections
    assert!(tihai_solve(0, 4, 0).is_err());
    assert!(tihai_solve(MAX_TALA_BEATS + 1, 4, 0).is_err());
    assert!(tihai_solve(16, 0, 0).is_err());
    assert!(tihai_solve(16, MAX_TIHAI_BEATS + 1, 0).is_err());
    assert!(tihai_solve(16, 4, MAX_TIHAI_BEATS + 1).is_err());
    assert!(tihai_solve(u64::MAX, u64::MAX, u64::MAX).is_err());

    assert!(find_tihai_candidates(0, 2, 2, true).is_err());
    assert!(find_tihai_candidates(16, 0, 2, true).is_err());
    assert!(find_tihai_candidates(16, 65, 2, true).is_err());
    assert!(find_tihai_candidates(16, 2, 200, true).is_err());
}

#[test]
fn hostile_melakarta_raga_tala_bounds() {
    assert!(melakarta_swaras(0).is_err());
    assert!(melakarta_info(0).is_err());
    for invalid in 73..=u8::MAX {
        assert!(melakarta_swaras(invalid).is_err());
        assert!(melakarta_info(invalid).is_err());
    }
    assert!(find_raga_by_name("").is_err());
    assert!(find_raga_by_name(&"a".repeat(200)).is_err());
    assert!(find_raga_by_name("NotARaga").is_err());

    let teental = get_tala(TalaId::Teental);
    for bad_bpm in [f64::NAN, f64::INFINITY, 0.0, -60.0, 9.9, 1000.1] {
        assert!(teental.cycle_duration_seconds(bad_bpm, Layakari::Barabar).is_err());
    }
}

#[test]
fn hostile_ornament_and_mpe_caps() {
    for bad_f in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(generate_meend_curve(bad_f, 0.0, 1.0, 8, MeendKind::Linear).is_err());
        assert!(generate_meend_curve(0.0, bad_f, 1.0, 8, MeendKind::Linear).is_err());
        assert!(generate_meend_curve(0.0, 100.0, bad_f, 8, MeendKind::Linear).is_err());
        assert!(generate_gamaka_curve(0.0, bad_f, 5.0, 1.0, 8).is_err());
        assert!(generate_gamaka_curve(0.0, 50.0, bad_f, 1.0, 8).is_err());
        assert!(generate_andolan_curve(0.0, bad_f, 2.0, 1.0, 8).is_err());
        assert!(generate_kan_swar_curve(100.0, 0.0, bad_f, 1.0, 8).is_err());
        assert!(mpe_pitch_bend_14bit_f64(bad_f, 48).is_err());
    }

    assert!(generate_meend_curve(0.0, 100.0, 1.0, 0, MeendKind::Linear).is_err());
    assert!(matches!(
        generate_meend_curve(0.0, 100.0, 1.0, MAX_CURVE_POINTS + 1, MeendKind::Linear),
        Err(MusicTheoryError::CapacityExceeded(_))
    ));

    // MPE validation
    assert!(mpe_pitch_bend_14bit(0, 0).is_err());
    assert!(mpe_pitch_bend_14bit(0, 97).is_err());
    assert!(mpe_pitch_bend_14bit(i64::MAX, 48).is_err());
    assert!(mpe_pitch_bend_14bit(i64::MIN, 48).is_err());
    assert!(configure_lower_zone(0, 48).is_err());
    assert!(configure_lower_zone(16, 48).is_err());

    let valid_pt = CurvePoint {
        time_seconds: 0.0,
        pitch_cents: 0.0,
        timbre_cc74: 64,
        pressure: 64,
    };
    assert!(export_ornament_note(0, 60, 100, &[valid_pt], 48).is_err());
    assert!(export_ornament_note(16, 60, 100, &[valid_pt], 48).is_err());
    assert!(export_ornament_note(1, 128, 100, &[valid_pt], 48).is_err());
    assert!(export_ornament_note(1, 60, 128, &[valid_pt], 48).is_err());
    assert!(export_ornament_note(1, 60, 100, &[], 48).is_err());

    let oversized_events = vec![
        MpeEvent::PitchBend {
            channel: 1,
            value_14bit: 8192,
        };
        MAX_MPE_EVENTS + 1
    ];
    assert!(matches!(
        encode_midi_messages(&oversized_events),
        Err(MusicTheoryError::CapacityExceeded(_))
    ));
    const { assert!(MAX_MPE_BYTES >= 1_048_576) };

    // O(1) bounded error messages even with multibyte UTF-8
    let long_utf8 = "स".repeat(300);
    let err = MusicTheoryError::invalid_input(long_utf8);
    if let MusicTheoryError::InvalidInput(msg) = err {
        assert!(msg.len() <= MAX_ERROR_MESSAGE_BYTES);
        assert!(msg.ends_with("..."));
    } else {
        panic!("expected InvalidInput");
    }
}
