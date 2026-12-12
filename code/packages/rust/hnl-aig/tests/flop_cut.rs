//! VER18 section 3.5: the flop cut. Every flip-flop kind, every combination
//! of `Q`, `R`, `S` and `D`, against the two tables of the spec (written out
//! independently below), and `q_eff` as seen by a downstream cell.

mod common;
use common::*;
use hnl_aig::import;
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};

/// Spec 3.5, `q_eff` column. `r` and `s` are the pin values (a missing pin
/// is passed as false).
fn q_eff(kind: FlopKind, q: bool, r: bool, s: bool) -> bool {
    match kind {
        FlopKind::Dff => q,
        FlopKind::DffR => !r & q,
        FlopKind::DffS => s | q,
        FlopKind::DffRs => !r & (s | q),
    }
}

/// Spec 3.5, next-state column, from the truth table of `DFF_RS`:
/// R has priority; S forces 1; otherwise the flop loads D.
fn next(kind: FlopKind, r: bool, s: bool, d: bool) -> bool {
    let r = r && kind.has_r();
    let s = s && kind.has_s();
    if r {
        false
    } else if s {
        true
    } else {
        d
    }
}

/// ids: 0 const0, 1 const1, 2 clk, 3 r, 4 s, 5 d, 6 = Q, 7 = NOT(Q).
fn one_flop(kind: FlopKind) -> FlatNetlist {
    FlatNetlist {
        top: "ff".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "r".into(),
                width: 1,
            },
            InputPort {
                name: "s".into(),
                width: 1,
            },
            InputPort {
                name: "d".into(),
                width: 1,
            },
        ],
        outputs: vec![
            OutputPort {
                name: "q".into(),
                bits: vec![6],
            },
            OutputPort {
                name: "nq".into(),
                bits: vec![7],
            },
        ],
        flops: vec![Flop {
            kind,
            d: 5,
            clk: 2,
            r: kind.has_r().then_some(3),
            s: kind.has_s().then_some(4),
        }],
        cells: vec![Cell {
            kind: CellKind::Not,
            ins: vec![6],
        }],
        symbols: vec![],
    }
}

#[test]
fn every_flop_kind_every_combination() {
    for kind in FlopKind::ALL {
        let cut = import(&one_flop(kind)).unwrap();
        assert_eq!(cut.flops.len(), 1);
        let fc = cut.flops[0];
        assert_eq!(fc.kind, kind);
        assert_eq!(fc.r.is_some(), kind.has_r());
        assert_eq!(fc.s.is_some(), kind.has_s());
        // 16 lanes: lane = q | r<<1 | s<<2 | d<<3.
        let lane_bits = |k: u32| (0..16u64).fold(0u64, |w, l| w | ((l >> k & 1) << l));
        let (qw, rw, sw, dw) = (lane_bits(0), lane_bits(1), lane_bits(2), lane_bits(3));
        // i = [r, s, d] (the clock is not an input), s = [q]
        let step = cut.step64(&[rw, sw, dw], &[qw]).unwrap();
        for l in 0..16u64 {
            let (q, r, s, d) = (
                l & 1 == 1,
                l >> 1 & 1 == 1,
                l >> 2 & 1 == 1,
                l >> 3 & 1 == 1,
            );
            let (er, es) = (r && kind.has_r(), s && kind.has_s());
            let qe = q_eff(kind, q, er, es);
            let bit = |w: u64| w >> l & 1 == 1;
            assert_eq!(bit(step.q_eff[0]), qe, "{kind:?} q_eff lane {l}");
            assert_eq!(
                bit(step.o[0]),
                qe,
                "{kind:?} output q reads q_eff, lane {l}"
            );
            assert_eq!(
                bit(step.o[1]),
                !qe,
                "{kind:?} NOT cell reads q_eff, lane {l}"
            );
            assert_eq!(
                bit(step.d[0]),
                next(kind, r, s, d),
                "{kind:?} next, lane {l}"
            );
        }
    }
}

/// Spec 3.5 truth table of `DFF_RS`, row by row, as printed there.
#[test]
fn dff_rs_next_state_table() {
    let cut = import(&one_flop(FlopKind::DffRs)).unwrap();
    for (r, s, d, want) in [
        (true, false, false, false),
        (true, false, true, false),
        (true, true, false, false),
        (true, true, true, false),
        (false, true, false, true),
        (false, true, true, true),
        (false, false, false, false),
        (false, false, true, true),
    ] {
        let w = |b: bool| if b { !0u64 } else { 0 };
        let step = cut.step64(&[w(r), w(s), w(d)], &[0]).unwrap();
        assert_eq!(step.d[0] & 1 == 1, want, "R={r} S={s} D={d}");
    }
}

/// The reason for `q_eff` (spec 3.5, "Why q_eff and not Q"): a flop *without*
/// a reset pin that sits behind a reset one must see the reset one's
/// effective 0 in the very cycle R is asserted, not its stale stored 1.
///
/// ```text
///   f0 = DFF_R  (D = d, R = rst)      f1 = DFF  (D = Q of f0)
///   Q(f0) = 1, rst = 1:   f1 loads q_eff(f0) = 0   (not the stale 1)
/// ```
#[test]
fn downstream_flop_sees_q_eff_in_the_same_cycle() {
    // ids: 2 clk, 3 rst, 4 d, 5 = f0.Q, 6 = f1.Q
    let flat = FlatNetlist {
        top: "pair".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "rst".into(),
                width: 1,
            },
            InputPort {
                name: "d".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "q".into(),
            bits: vec![5, 6],
        }],
        flops: vec![
            Flop {
                kind: FlopKind::DffR,
                d: 4,
                clk: 2,
                r: Some(3),
                s: None,
            },
            Flop {
                kind: FlopKind::Dff,
                d: 5,
                clk: 2,
                r: None,
                s: None,
            },
        ],
        cells: vec![],
        symbols: vec![],
    };
    let cut = import(&flat).unwrap();
    let w = |b: bool| if b { !0u64 } else { 0 };
    // state (f0, f1) = (1, 0)
    let held = cut
        .step64(&[w(false), w(true)], &[w(true), w(false)])
        .unwrap();
    assert_eq!(
        (held.d[0] & 1, held.d[1] & 1),
        (1, 1),
        "no reset: f1 loads f0"
    );
    let reset = cut
        .step64(&[w(true), w(true)], &[w(true), w(false)])
        .unwrap();
    assert_eq!(reset.d[0] & 1, 0, "f0 is reset");
    assert_eq!(
        reset.d[1] & 1,
        0,
        "f1 loads q_eff(f0) = 0, not the stale Q = 1"
    );
    assert_eq!(reset.o[0] & 1, 0, "the output reads q_eff too");
    // And a differential run over every kind in feedback.
    let mut rng = Rng::new(99);
    let probs = vec![1, 4]; // rst (rare), d
    diff_machine(&flat, &cut, &mut rng, 200, 64, &probs);
}

/// THE guard for VER18 3.4 (canonical input order). The differential harness
/// maps its stimulus *through* `cut.i_ids`, so it cannot see a wrong input
/// order (for example the clock included in `i`, or ids not ascending): only
/// the explicit assertions here, in `mod3`, `determinism` and `hostile`
/// catch that. Keep them.
#[test]
fn state_and_input_orders_are_canonical() {
    // inputs: a(2 bits) clk(1 bit) b(1 bit): clock id 4 is skipped.
    let flat = FlatNetlist {
        top: "order".into(),
        inputs: vec![
            InputPort {
                name: "a".into(),
                width: 2,
            },
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "b".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "o".into(),
            bits: vec![2, 3, 5, 6, 7],
        }],
        flops: vec![
            Flop {
                kind: FlopKind::Dff,
                d: 2,
                clk: 4,
                r: None,
                s: None,
            },
            Flop {
                kind: FlopKind::Dff,
                d: 3,
                clk: 4,
                r: None,
                s: None,
            },
        ],
        cells: vec![],
        symbols: vec![],
    };
    let cut = import(&flat).unwrap();
    assert_eq!(cut.clock, Some(4));
    assert_eq!(cut.i_ids, vec![2, 3, 5]);
    assert_eq!(cut.i.len(), 3);
    assert_eq!(cut.s.len(), 2);
    // AIG inputs are i then s: node numbers 1.. in creation order.
    for (k, e) in cut.i.iter().chain(&cut.s).enumerate() {
        assert_eq!(cut.aig.input_edge(k), Some(*e));
    }
    assert_eq!(cut.aig.num_inputs(), 5);
    // The clock bit of port "clk" reads false; the others are the edges.
    assert_eq!(
        cut.input_port("clk").unwrap().bits.bits,
        vec![bit_blaster::aig::Edge::FALSE]
    );
    assert_eq!(
        cut.input_port("a").unwrap().bits.bits,
        vec![cut.i[0], cut.i[1]]
    );
    assert_eq!(cut.input_port("b").unwrap().bits.bits, vec![cut.i[2]]);
    // Outputs (ids 2 3 5 6 7) read: a0, a1, b, then the two flops (no R or S, so q_eff = Q).
    assert_eq!(cut.output_port("o").unwrap().bits.bits, cut.o);
    assert_eq!(
        cut.o,
        vec![cut.i[0], cut.i[1], cut.i[2], cut.s[0], cut.s[1]]
    );
    assert_eq!(cut.d, vec![cut.i[0], cut.i[1]]);
    assert!(cut.input_port("o").is_none() && cut.output_port("a").is_none());
    assert!(cut.input_port("zzz").is_none());
}

/// The clock bit of an input port reads constant FALSE and is *marked*, so a
/// miter can exclude it instead of mistaking a constant for a free input. A
/// wide port may carry the clock in one bit and data in the others.
#[test]
fn the_clock_bit_of_a_wide_port_is_marked_and_constant() {
    // ctl[0..3] = ids 2 3 4, the clock is ctl[1] (id 3); en = id 5.
    let flat = FlatNetlist {
        top: "bus".into(),
        inputs: vec![
            InputPort {
                name: "ctl".into(),
                width: 3,
            },
            InputPort {
                name: "en".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "q".into(),
            bits: vec![6],
        }],
        flops: vec![Flop {
            kind: FlopKind::Dff,
            d: 4,
            clk: 3,
            r: None,
            s: None,
        }],
        cells: vec![],
        symbols: vec![],
    };
    let cut = import(&flat).unwrap();
    assert_eq!(cut.clock, Some(3));
    assert_eq!(cut.clock_port(), Some((0, 1)));
    let ctl = cut.input_port("ctl").unwrap();
    assert_eq!(ctl.clock_bit, Some(1));
    assert_eq!(ctl.bits.bits.len(), 3);
    assert_eq!(
        ctl.bits.bits[1],
        bit_blaster::aig::Edge::FALSE,
        "constant, not a variable"
    );
    assert_eq!(ctl.bits.bits[0], cut.i[0]);
    assert_eq!(ctl.bits.bits[2], cut.i[1]);
    assert!(
        !cut.i.contains(&ctl.bits.bits[1]),
        "the clock is not an AIG input"
    );
    assert_eq!(cut.i_ids, vec![2, 4, 5]);
    assert_eq!(cut.input_port("en").unwrap().clock_bit, None);
    assert_eq!(cut.output_port("q").unwrap().clock_bit, None);
    // a design with no flop has no clock
    let comb = FlatNetlist {
        flops: vec![],
        outputs: vec![OutputPort {
            name: "q".into(),
            bits: vec![4],
        }],
        ..flat
    };
    let cut = import(&comb).unwrap();
    assert_eq!(cut.clock_port(), None);
    assert!(cut.input_port("ctl").unwrap().clock_bit.is_none());
    assert_eq!(cut.i.len(), 4);
}

/// `Debug` prints sizes and edges but never the structural-hash table, so it
/// is the same on every run (never digest it all the same).
#[test]
fn debug_is_deterministic() {
    let flat = random_flat(&mut Rng::new(5), Cfg::SMALL);
    let a = format!("{:?}", imp(&flat));
    for _ in 0..5 {
        assert_eq!(a, format!("{:?}", imp(&flat)));
    }
    assert!(a.contains("CutAig") && !a.contains("strash"));
}
