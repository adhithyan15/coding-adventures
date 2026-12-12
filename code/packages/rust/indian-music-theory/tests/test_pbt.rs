//! Deterministic property-based tests using SplitMix64 (`IND01` / `VER15`).

use coding_adventures_test_bootstrap::prng::SplitMix64;
use indian_music_theory::{
    encode_midi_messages, export_ornament_note, generate_andolan_curve, generate_gamaka_curve,
    generate_meend_curve, melakarta_swaras, mpe_pitch_bend_14bit, parse_scl, shruti_ratio,
    tihai_solve, gcd_u64, MeendKind, RationalRatio, DEFAULT_MPE_BEND_RANGE_SEMITONES,
    MIDI_PITCH_BEND_MAX,
};

#[test]
fn pbt_rational_arithmetic_and_octave_folding() {
    let mut prng = SplitMix64::new(0x1D01_2254_5241_5449);

    for _ in 0..500 {
        let a = 1 + (prng.next_u64() % 10_000);
        let b = 1 + (prng.next_u64() % 10_000);
        let c = 1 + (prng.next_u64() % 10_000);
        let d = 1 + (prng.next_u64() % 10_000);

        let r1 = RationalRatio::new(a, b).unwrap();
        let r2 = RationalRatio::new(c, d).unwrap();
        assert_eq!(gcd_u64(r1.num, r1.den), 1);
        assert_eq!(gcd_u64(r2.num, r2.den), 1);

        let prod = r1.checked_mul(r2).unwrap();
        let back = prod.checked_div(r2).unwrap();
        assert_eq!(back, r1);

        let folded = prod.normalize_to_octave().unwrap();
        assert!(folded.num >= folded.den);
        assert!(folded.num < 2 * folded.den);
    }
}

#[test]
fn pbt_shruti_and_melakarta_invariants() {
    let mut prng = SplitMix64::new(0x1D01_4D45_4C41_4B41);
    for _ in 0..500 {
        let idx = (prng.next_u64() % 256) as u8;
        match shruti_ratio(idx) {
            Ok(r) => {
                assert!(idx < 22);
                assert_eq!(gcd_u64(r.num, r.den), 1);
                assert!(r.num >= r.den && r.num < 2 * r.den);
            }
            Err(_) => assert!(idx >= 22),
        }

        let m = (prng.next_u64() % 256) as u8;
        match melakarta_swaras(m) {
            Ok(sw) => {
                assert!((1..=72).contains(&m));
                assert!(sw.r >= 1 && sw.r <= sw.g && sw.g <= 3);
                assert!(sw.m == 1 || sw.m == 2);
                assert!(sw.d >= 1 && sw.d <= sw.n && sw.n <= 3);
            }
            Err(_) => assert!(m == 0 || m > 72),
        }
    }
}

#[test]
fn pbt_tihai_solver_always_lands_on_sam() {
    let mut prng = SplitMix64::new(0x1D01_5449_4841_4953);
    for _ in 0..500 {
        let total = 1 + (prng.next_u64() % 100);
        let phrase = 1 + (prng.next_u64() % 200);
        let gap = prng.next_u64() % 50;

        let plan = tihai_solve(total, phrase, gap).unwrap();
        assert_eq!(plan.total_span, 3 * phrase + 2 * gap);
        assert!(plan.cycles_spanned >= 1);
        assert!(plan.start_beat < total);
        assert_eq!((plan.start_beat + plan.total_span) % total, 0);
    }
}

#[test]
fn pbt_mpe_pitch_bend_monotonic_and_midi_bytes_valid() {
    let mut prng = SplitMix64::new(0x1D01_4D50_4542_454E);
    for _ in 0..300 {
        let range = 1 + (prng.next_u64() % 96) as u8;
        let max_c = (range as i64) * 100;
        let c1 = -max_c + ((prng.next_u64() as i64).abs() % (2 * max_c + 1));
        let c2 = -max_c + ((prng.next_u64() as i64).abs() % (2 * max_c + 1));

        let b1 = mpe_pitch_bend_14bit(c1, range).unwrap();
        let b2 = mpe_pitch_bend_14bit(c2, range).unwrap();
        assert!(b1 <= MIDI_PITCH_BEND_MAX);
        assert!(b2 <= MIDI_PITCH_BEND_MAX);
        if c1 <= c2 {
            assert!(b1 <= b2);
        } else {
            assert!(b1 >= b2);
        }
    }

    // Export random ornaments and verify every MIDI data byte has high bit clear.
    for _ in 0..50 {
        let start = ((prng.next_u64() % 2400) as f64) - 1200.0;
        let end = ((prng.next_u64() % 2400) as f64) - 1200.0;
        let pts = 4 + (prng.next_u64() % 64) as usize;
        let curve = generate_meend_curve(start, end, 0.5, pts, MeendKind::SmoothCosine).unwrap();
        let gamaka = generate_gamaka_curve(0.0, 100.0, 6.0, 0.5, pts).unwrap();
        let andolan = generate_andolan_curve(0.0, 40.0, 2.0, 0.5, pts).unwrap();
        for c in [&curve, &gamaka, &andolan] {
            assert!(c.iter().all(|p| p.pitch_cents.is_finite() && p.time_seconds.is_finite()));
            let events = export_ornament_note(
                1 + (prng.next_u64() % 15) as u8,
                60,
                100,
                c,
                DEFAULT_MPE_BEND_RANGE_SEMITONES,
            )
            .unwrap();
            let bytes = encode_midi_messages(&events).unwrap();
            assert!(!bytes.is_empty());
            // Check MIDI 1.0 message framing (status byte >= 0x80 followed by data bytes < 0x80).
            let mut i = 0;
            while i < bytes.len() {
                let status = bytes[i];
                assert!(status >= 0x80);
                let data_len = if (status & 0xF0) == 0xD0 { 1 } else { 2 };
                for d in 1..=data_len {
                    assert!(bytes[i + d] < 0x80);
                }
                i += 1 + data_len;
            }
        }
    }
}

#[test]
fn pbt_scl_fuzz_never_panics() {
    let mut prng = SplitMix64::new(0x1D01_5343_4C46_555A);
    let alphabet = b"0123456789/.\n! +-abcdefghijklmnopqrstuvwxyzINFTYnan\r\t";
    for _ in 0..300 {
        let len = (prng.next_u64() % 256) as usize;
        let mut s = String::with_capacity(len);
        for _ in 0..len {
            let idx = (prng.next_u64() as usize) % alphabet.len();
            s.push(alphabet[idx] as char);
        }
        let _ = parse_scl(&s);
    }
}
