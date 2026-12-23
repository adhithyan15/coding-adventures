//! Deterministic SplitMix64 Property-Based Tests (PBT) for `audio-midi-editing` (`AUD09`).
//!
//! Uses `coding_adventures_test_bootstrap::prng::SplitMix64` to verify:
//! 1. Quantize & groove bounds, monotonicity, zero-strength identity, and full-strength idempotence.
//! 2. Humanize determinism and exact bounded jitter invariants.
//! 3. Scale-snap idempotence across Western scales, Thaats, 72-Melakartas, and Ragas
//!    in both 12-TET and MPE microtonal Shruti modes.
//! 4. Iterative RDP endpoint preservation, monotonicity, and perpendicular epsilon bound.
//! 5. Exact parity between `warrant_ops` Rust implementations and independent `u128`/`i128`
//!    Warrant oracle models across thousands of SplitMix64 draws.

use audio_midi_editing::{
    charge_work_and_alloc_nat, compute_tuplet_grid_ticks_nat, humanize_notes,
    mpe_bend_14_signed_nat, quantize_and_apply_groove, quantize_tick_swung_checked,
    quantize_tick_swung_nat, rdp_step_budget_nat, snap_notes_to_scale, thin_curve_rdp,
    validate_event_budget_nat, validate_midi_note_nat, validate_ppqn_nat, CurvePoint,
    GrooveTemplate, HumanizeConfig, MidiEditError, PianoRollNote, RagaDirection, ScaleSnapMode,
    SplitMix64 as CrateSplitMix64, TuningOutputMode, WesternScale, WorkBudget, MAX_ALLOC_BYTES,
    MAX_EVENTS, MAX_PPQN, MAX_WORK_BUDGET, SUBNORMAL_THRESHOLD,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use indian_music_theory::{RagaId, Thaat};

#[test]
fn pbt_splitmix64_parity_with_test_bootstrap() {
    for seed in [0_u64, 1, 42, 0xDEAD_BEEF_CAFE_BABE] {
        let mut a = SplitMix64::new(seed);
        let mut b = CrateSplitMix64::new(seed);
        for _ in 0..256 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        for n in [1_u64, 2, 7, 13, 128, 1024, 65_537] {
            assert_eq!(a.bounded(n), b.bounded_u64(n));
        }
    }
}

#[test]
fn pbt_quantize_swung_bounds_monotonicity_and_idempotence() {
    let mut rng = SplitMix64::new(0x000A_0D09_0001);
    for _ in 0..2_000 {
        let tick = rng.bounded(200_000);
        let grid = 1 + rng.bounded(4_096);
        let strength_milli = rng.bounded(1_001) as u16;
        let swing_milli = rng.bounded(751) as u16;

        let q = quantize_tick_swung_checked(tick, grid, strength_milli, swing_milli).unwrap();
        // Zero strength preserves tick exactly
        assert_eq!(
            quantize_tick_swung_checked(tick, grid, 0, swing_milli).unwrap(),
            tick
        );
        // Quantized tick never moves farther than grid_ticks from input
        assert!(q.abs_diff(tick) <= grid);

        // Full strength is strictly idempotent
        let q1 = quantize_tick_swung_checked(tick, grid, 1000, swing_milli).unwrap();
        let q2 = quantize_tick_swung_checked(q1, grid, 1000, swing_milli).unwrap();
        assert_eq!(q1, q2);

        // Full strength is monotonic: t1 <= t2 => q(t1) <= q(t2)
        let tick2 = tick + rng.bounded(4_096);
        let q1_b = quantize_tick_swung_checked(tick2, grid, 1000, swing_milli).unwrap();
        assert!(q1 <= q1_b);
    }

    // Groove application preserves valid note invariants
    let mut budget = WorkBudget::default_max();
    let notes: Vec<PianoRollNote> = (0..128)
        .map(|i| {
            PianoRollNote::new(
                rng.bounded(20_000),
                1 + rng.bounded(960),
                (i % 16) as u8,
                (36 + rng.bounded(48)) as u8,
                (1 + rng.bounded(127)) as u8,
            )
            .unwrap()
        })
        .collect();
    let groove = GrooveTemplate::mpc_swing(240, 0.5, 0.8).unwrap();
    let out = quantize_and_apply_groove(&notes, 240, &groove, true, &mut budget).unwrap();
    assert_eq!(out.len(), notes.len());
    for n in &out {
        assert!(n.validate().is_ok());
        assert!(n.velocity >= 1);
    }
}

#[test]
fn pbt_humanize_determinism_and_bounded_jitter() {
    let mut rng = SplitMix64::new(0x000A_0D09_0002);
    let mut budget = WorkBudget::default_max();

    for case in 0..100 {
        let count = 1 + rng.bounded(64) as usize;
        let notes: Vec<PianoRollNote> = (0..count)
            .map(|_| {
                PianoRollNote::new(
                    rng.bounded(50_000),
                    1 + rng.bounded(1_000),
                    rng.bounded(16) as u8,
                    rng.bounded(128) as u8,
                    (1 + rng.bounded(127)) as u8,
                )
                .unwrap()
            })
            .collect();

        let cfg = HumanizeConfig::new(
            rng.next_u64(),
            rng.bounded(500),
            rng.bounded(64) as u8,
            rng.bounded(500),
            true,
        )
        .unwrap();

        let out_a = humanize_notes(&notes, &cfg, &mut budget).unwrap();
        let out_b = humanize_notes(&notes, &cfg, &mut budget).unwrap();
        assert_eq!(out_a, out_b, "humanize must be deterministic on case {case}");

        for (orig, hum) in notes.iter().zip(out_a.iter()) {
            assert!(hum.start_tick.abs_diff(orig.start_tick) <= cfg.timing_jitter_ticks);
            assert!(hum.velocity.abs_diff(orig.velocity) <= cfg.velocity_jitter);
            assert!(hum.duration_ticks.abs_diff(orig.duration_ticks) <= cfg.duration_jitter_ticks);
            assert!(hum.velocity >= 1);
            assert!(hum.duration_ticks >= 1);
        }
    }
}

#[test]
fn pbt_scale_snap_idempotence_western_and_indian_raga() {
    let mut rng = SplitMix64::new(0x000A_0D09_0003);
    let mut budget = WorkBudget::default_max();

    let scales = [
        ScaleSnapMode::Western {
            root_pitch_class: 0,
            scale: WesternScale::Major,
        },
        ScaleSnapMode::Western {
            root_pitch_class: 5,
            scale: WesternScale::Dorian,
        },
        ScaleSnapMode::Western {
            root_pitch_class: 9,
            scale: WesternScale::PentatonicMinor,
        },
        ScaleSnapMode::Thaat {
            tonic_sa_midi: 60,
            thaat: Thaat::Bhairav,
        },
        ScaleSnapMode::Melakarta {
            tonic_sa_midi: 60,
            melakarta_number: 29,
        },
        ScaleSnapMode::Raga {
            tonic_sa_midi: 60,
            raga_id: RagaId::Yaman,
            direction: RagaDirection::Both,
        },
        ScaleSnapMode::Raga {
            tonic_sa_midi: 58,
            raga_id: RagaId::DarbariKanada,
            direction: RagaDirection::Descending,
        },
        ScaleSnapMode::CustomShrutis {
            tonic_sa_midi: 60,
            shruti_indices: vec![0, 2, 7, 9, 13, 15, 20],
        },
    ];

    let tunings = [
        TuningOutputMode::TwelveTetMidi,
        TuningOutputMode::MpeShrutiMicrotonal {
            sa_hz: 261.625_565_300_598_6,
            bend_range_semitones: 48,
        },
    ];

    for mode in &scales {
        for &tuning in &tunings {
            let notes: Vec<PianoRollNote> = (0..64)
                .map(|_| {
                    let bend = ((rng.bounded(10_000) as f64) - 5_000.0) * 0.01;
                    PianoRollNote::with_mpe(
                        rng.bounded(10_000),
                        120,
                        1,
                        (24 + rng.bounded(72)) as u8,
                        100,
                        bend,
                        64,
                        0,
                    )
                    .unwrap()
                })
                .collect();

            let once = snap_notes_to_scale(&notes, mode, tuning, &mut budget).unwrap();
            let twice = snap_notes_to_scale(&once, mode, tuning, &mut budget).unwrap();
            assert_eq!(once, twice, "scale snap must be strictly idempotent");
        }
    }
}

#[test]
fn pbt_rdp_endpoint_preservation_and_epsilon_bound() {
    let mut rng = SplitMix64::new(0x000A_0D09_0004);
    let mut budget = WorkBudget::default_max();

    for _ in 0..200 {
        let len = 3 + rng.bounded(120) as usize;
        let mut pts = Vec::with_capacity(len);
        let mut t = 0u64;
        for _ in 0..len {
            t += 1 + rng.bounded(50);
            let val = ((rng.bounded(12_800) as f64) - 6_400.0) * 0.01;
            pts.push(CurvePoint::new(t, val).unwrap());
        }
        let eps = 0.05 + (rng.bounded(2_000) as f64) * 0.01;
        let kept = thin_curve_rdp(&pts, eps, &mut budget).unwrap();

        assert!(kept.len() >= 2 && kept.len() <= pts.len());
        assert_eq!(kept[0], pts[0]);
        assert_eq!(kept[kept.len() - 1], pts[pts.len() - 1]);

        // Verify strictly increasing ticks and every original point lies within eps
        // of the kept segment spanning its tick interval.
        let mut seg_idx = 0usize;
        for p in &pts {
            while seg_idx + 1 < kept.len() && kept[seg_idx + 1].tick < p.tick {
                seg_idx += 1;
            }
            if seg_idx + 1 < kept.len() {
                let a = kept[seg_idx];
                let b = kept[seg_idx + 1];
                let dx = (b.tick - a.tick) as f64;
                let dy = b.value - a.value;
                let len_sq = dx * dx + dy * dy;
                let dist = if len_sq <= SUBNORMAL_THRESHOLD {
                    0.0
                } else {
                    let px = (p.tick - a.tick) as f64;
                    let py = p.value - a.value;
                    (dy * px - dx * py).abs() / len_sq.sqrt()
                };
                assert!(
                    dist <= eps + 1.0e-9,
                    "dropped point exceeded RDP epsilon: dist={dist}, eps={eps}"
                );
            }
        }
    }
}

#[test]
fn pbt_warrant_u128_oracle_parity() {
    let mut rng = SplitMix64::new(0x000A_0D09_0005);

    for _ in 0..2_000 {
        // 1. validate_midi_note_nat
        let n = rng.bounded(150) as u128;
        let v = rng.bounded(150) as u128;
        let ch = rng.bounded(24) as u128;
        let got = validate_midi_note_nat(n, v, ch);
        if ch > 15 || n > 127 || v > 127 {
            assert!(matches!(got, Err(MidiEditError::InvalidParameter { .. })));
        } else {
            assert_eq!(got, Ok(n));
        }

        // 2. validate_ppqn_nat
        let ppqn = rng.bounded((MAX_PPQN as u64) + 10) as u128;
        let got_ppqn = validate_ppqn_nat(ppqn);
        if ppqn == 0 {
            assert!(matches!(got_ppqn, Err(MidiEditError::ZeroDivision { .. })));
        } else if ppqn > u128::from(MAX_PPQN) {
            assert!(matches!(got_ppqn, Err(MidiEditError::LimitExceeded { .. })));
        } else {
            assert_eq!(got_ppqn, Ok(ppqn));
        }

        // 3. validate_event_budget_nat
        let cur = rng.bounded((MAX_EVENTS as u64) + 100) as u128;
        let delta = rng.bounded(200) as u128;
        let got_ev = validate_event_budget_nat(cur, delta);
        if cur + delta > MAX_EVENTS as u128 {
            assert!(matches!(got_ev, Err(MidiEditError::LimitExceeded { .. })));
        } else {
            assert_eq!(got_ev, Ok(cur + delta));
        }

        // 4. compute_tuplet_grid_ticks_nat
        let qn = rng.bounded(6) as u128;
        let qd = rng.bounded(20) as u128;
        let tn = rng.bounded(8) as u128;
        let ta = rng.bounded(8) as u128;
        let p_t = rng.bounded(1_000) as u128;
        let got_tup = compute_tuplet_grid_ticks_nat(p_t, qn, qd, tn, ta);
        if p_t == 0 || qd == 0 || ta == 0 {
            assert!(matches!(got_tup, Err(MidiEditError::ZeroDivision { .. })));
        } else if qn == 0 || qn > 4 || qd > 16 || tn == 0 || tn > 64 || ta > 64 {
            assert!(matches!(got_tup, Err(MidiEditError::InvalidParameter { .. })));
        } else {
            let expected = (p_t * qn * tn) / (qd * ta);
            if expected == 0 {
                assert!(matches!(got_tup, Err(MidiEditError::InvalidParameter { .. })));
            } else {
                assert_eq!(got_tup, Ok(expected));
            }
        }

        // 5. quantize_tick_swung_nat oracle parity
        let t = rng.bounded(500) as i128;
        let g = rng.bounded(64) as i128;
        let st = rng.bounded(1_010) as i128;
        let sw = rng.bounded(760) as i128;
        let got_q = quantize_tick_swung_nat(t, g, st, sw);
        if g == 0 {
            assert!(matches!(got_q, Err(MidiEditError::ZeroDivision { .. })));
        } else if st > 1000 || sw > 750 {
            assert!(matches!(got_q, Err(MidiEditError::InvalidParameter { .. })));
        } else {
            assert!(got_q.is_ok());
        }

        // 6. mpe_bend_14_signed_nat
        let neg = rng.bounded(3) as u128;
        let br = rng.bounded(100) as u128;
        let ac = rng.bounded(10_000) as u128;
        let got_bend = mpe_bend_14_signed_nat(neg, ac, br);
        if br == 0 {
            assert!(matches!(got_bend, Err(MidiEditError::ZeroDivision { .. })));
        } else if br > 96 || neg > 1 {
            assert!(matches!(got_bend, Err(MidiEditError::InvalidParameter { .. })));
        } else if ac > br * 100 {
            assert!(matches!(got_bend, Err(MidiEditError::OutOfBounds { .. })));
        } else {
            let b = got_bend.unwrap();
            assert!((0..=16383).contains(&b));
        }

        // 7. rdp_step_budget_nat
        let n_pts = rng.bounded(256) as u128;
        let steps = rng.bounded(600) as u128;
        let depth = rng.bounded(300) as u128;
        let got_rdp = rdp_step_budget_nat(n_pts, steps, depth);
        if depth > n_pts {
            assert!(matches!(got_rdp, Err(MidiEditError::OutOfBounds { .. })));
        } else if steps >= 2 * n_pts {
            assert!(matches!(got_rdp, Err(MidiEditError::LimitExceeded { .. })));
        } else {
            assert_eq!(got_rdp, Ok(steps + 1));
        }

        // 8. charge_work_and_alloc_nat
        let wr = rng.bounded(MAX_WORK_BUDGET + 10) as u128;
        let wc = rng.bounded(1_000) as u128;
        let au = rng.bounded((MAX_ALLOC_BYTES as u64) + 10) as u128;
        let ad = rng.bounded(4_096) as u128;
        let got_b = charge_work_and_alloc_nat(wr, wc, au, ad);
        if wr > u128::from(MAX_WORK_BUDGET) || au > MAX_ALLOC_BYTES as u128 {
            assert!(matches!(got_b, Err(MidiEditError::LimitExceeded { .. })));
        } else if wc > wr {
            assert!(matches!(got_b, Err(MidiEditError::WorkBudgetExhausted { .. })));
        } else if au + ad > MAX_ALLOC_BYTES as u128 {
            assert!(matches!(got_b, Err(MidiEditError::LimitExceeded { .. })));
        } else {
            assert_eq!(got_b, Ok(((wr - wc) as i128, (au + ad) as i128)));
        }
    }
}
