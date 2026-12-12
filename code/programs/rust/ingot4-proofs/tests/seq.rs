//! The sequential blocks: the program counter (W = 8 and W = 12) and the accumulator + carry,
//! as `step-equiv` claims (VER18 5.2). The reset input is an ordinary input of each claim; no
//! `inv` or `reset` claim is cited (slice 1 refuses them) and none is established here.

mod common;
use common::*;

use hnl_aig::import;
use hw_proof::enumerate::enumerate;
use hw_proof::receipt::{Collapsed, ControlKind, Method, RowVerdict};
use hw_proof::{rung_of, Claim, Code, Failure, Limits, Rung};
use ingot4_proofs::acc_spec::AccSpec;
use ingot4_proofs::pc_spec::{flop_order, PcSpec};
use ingot4_proofs::{acc_claim, limits, pc12_claim, pc8_claim, Blocks, Specs};

static PC8: PcSpec = PcSpec {
    w: 8,
    count_beats_load: false,
};
static PC12: PcSpec = PcSpec {
    w: 12,
    count_beats_load: false,
};
static ACC: AccSpec = AccSpec {
    ignore_cy_we: false,
};

fn blocks() -> Blocks {
    Blocks::build().expect("the blocks build")
}

#[test]
fn the_sequential_rows_have_the_rungs_the_input_size_allows() {
    let g = ingot4_proofs::generate(&blocks(), &Specs::default()).expect("every gate passes");
    let by_id = |id: &str| {
        g.reports
            .iter()
            .find(|r| r.rows[0].id == format!("{id}/miter"))
            .unwrap_or_else(|| panic!("no report for {id}"))
    };
    for (id, groups) in [
        ("gate/ingot4/pc-w8", 3),
        ("gate/ingot4/pc-w12", 3),
        ("gate/ingot4/acc-cy", 3),
    ] {
        let r = by_id(id);
        let miter = &r.rows[0];
        assert_eq!(
            (miter.method, miter.verdict),
            (Method::SatDrat, RowVerdict::Unsat)
        );
        assert_eq!(rung_of(miter), Rung::Checked, "{id}");
        assert_eq!(miter.control, ControlKind::Sat);
        assert_eq!(
            miter.collapsed,
            Collapsed::No,
            "{id}: the miter must not fold"
        );
        assert_eq!(
            miter.conj_controls,
            Some((groups, groups)),
            "q/acc, next/cy, next-state"
        );
        assert_eq!(
            (miter.inv.as_ref(), miter.reset.as_ref(), miter.env.as_ref()),
            (None, None, None)
        );
        assert!(!miter.witness);
    }
    // W = 8: 8 + 3 inputs and 8 flops = 19 bits, enumerated against the native form: full.
    let r = by_id("gate/ingot4/pc-w8");
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.rows[1].domain, "full");
    assert_eq!(r.rows[1].cases, Some(1 << 19));
    assert_eq!(rung_of(&r.rows[1]), Rung::Exhaustive);
    // W = 12: 15 inputs and 12 flops = 27 bits, above enum_bits 24: the miter row only.
    let r = by_id("gate/ingot4/pc-w12");
    assert_eq!(r.rows.len(), 1);
    assert!(r.calibration.is_none());
    // Accumulator: 8 + 5 = 13 bits, full.
    let r = by_id("gate/ingot4/acc-cy");
    assert_eq!(r.rows.len(), 2);
    assert_eq!(
        (r.rows[1].domain.as_str(), r.rows[1].cases),
        ("full", Some(8192))
    );
    assert_eq!(rung_of(&r.rows[1]), Rung::Exhaustive);
}

#[test]
fn the_new_netlists_have_exactly_the_ports_the_specifications_read() {
    let b = blocks();
    let ports = |n: &hnl_flat::FlatNetlist| {
        (
            n.inputs
                .iter()
                .map(|p| (p.name.clone(), p.width as usize))
                .collect::<Vec<_>>(),
            n.outputs
                .iter()
                .map(|p| (p.name.clone(), p.bits.len()))
                .collect::<Vec<_>>(),
        )
    };
    let v = |a: &[(&str, usize)]| {
        a.iter()
            .map(|(n, w)| (n.to_string(), *w))
            .collect::<Vec<_>>()
    };
    for (net, w, top) in [(&b.pc8, 8, "ingot4_pc_w8"), (&b.pc12, 12, "ingot4_pc_w12")] {
        assert_eq!(
            ports(net),
            (
                v(&[
                    ("load_val", w),
                    ("load", 1),
                    ("en", 1),
                    ("clk", 1),
                    ("rst", 1)
                ]),
                v(&[("q", w), ("next", w)])
            )
        );
        assert_eq!(net.top, top);
        assert_eq!(net.flops.len(), w);
    }
    assert_eq!(
        ports(&b.acc),
        (
            v(&[
                ("d", 4),
                ("acc_we", 1),
                ("cy_d", 1),
                ("cy_we", 1),
                ("clk", 1),
                ("rst", 1)
            ]),
            v(&[("acc", 4), ("cy", 1)])
        )
    );
    assert_eq!(
        (b.acc.top.as_str(), b.acc.flops.len()),
        ("ingot4_acc_cy", 5)
    );
}

#[test]
fn the_flop_order_the_specifications_assume_is_the_netlists() {
    let b = blocks();
    for (net, w) in [(&b.pc8, 8), (&b.pc12, 12)] {
        // Flop k drives the k-th smallest Q id; the symbol table names that id `q[bit]`.
        let mut qs: Vec<_> = net.symbols.iter().filter(|s| s.name == "q").collect();
        qs.sort_by_key(|s| s.id);
        let bits: Vec<usize> = qs.iter().map(|s| s.bit as usize).collect();
        assert_eq!(bits, flop_order(w), "W = {w}");
    }
    // From W = 11 on the order is not 0, 1, 2, ... (the byte order of the decimal names).
    assert_eq!(flop_order(12), [0, 1, 10, 11, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(flop_order(8), (0..8).collect::<Vec<_>>());
    // The accumulator's flops: ACC bit 0 to 3 then CY (checked behaviourally by the claim and
    // by the exhaustive comparison with the native form below).
    assert!(matches_step_model(&b.acc, &acc_model()));
}

#[test]
fn the_small_netlists_equal_their_models_exhaustively() {
    let b = blocks();
    assert!(matches_step_model(&b.pc8, &pc_model(8)));
    assert!(matches_step_model(&b.acc, &acc_model()));
}

// ------------------------------------------------------------- sabotage --

fn all_caught(s: &Sweep, at_least: usize) {
    assert!(s.total >= at_least, "swept only {}", s.total);
    assert_eq!(s.caught, s.total, "{s:?}");
    assert_eq!(s.equivalent, 0, "{s:?}");
}

#[test]
fn every_single_gate_edit_of_the_pc8_is_caught() {
    let s = sweep_step(|| pc8_claim(&PC8), &blocks().pc8, &pc_model(8), true);
    println!("pc8: {s:?}");
    all_caught(&s, 30);
}

#[test]
fn every_single_gate_edit_of_the_pc12_is_caught() {
    let s = sweep_step(|| pc12_claim(&PC12), &blocks().pc12, &pc_model(12), false);
    println!("pc12: {s:?}");
    all_caught(&s, 40);
}

#[test]
fn every_single_gate_edit_of_the_accumulator_is_caught() {
    let s = sweep_step(|| acc_claim(&ACC), &blocks().acc, &acc_model(), true);
    println!("acc: {s:?}");
    all_caught(&s, 15);
}

// -------------------------------------------------------- wrong specs --

#[test]
fn a_wrong_pc_specification_is_caught_by_sat_and_by_enumeration_and_they_agree() {
    let b = blocks();
    let wrong = PcSpec {
        w: 8,
        count_beats_load: true,
    };
    let claim = Claim::step("gate/ingot4/pc-w8-wrong", "wrong", &wrong);
    let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &b.pc8, &limits()) else {
        panic!("the wrong specification was accepted");
    };
    // The two priorities differ only with rst = 0, and then either when load = en = 1 or when
    // load = en = 0 (the wrong one loads whenever en = 0).
    let (i, s) = (pattern(&c.i), pattern(&c.s));
    assert_eq!((i >> 10) & 1, 0, "rst = 0: {c:?}");
    assert_eq!((i >> 8) & 1, (i >> 9) & 1, "load = en: {c:?}");
    let cut = import(&b.pc8).unwrap();
    let probe = i | (s << c.i.len());
    let r = enumerate(&claim, &cut, 24, None, Some(probe)).unwrap();
    assert_eq!(r.probe_failing, Some(true));
    // rst = 0 and load = en: with load = en = 1 the load value must differ from pc + 1, with
    // load = en = 0 from pc: 256 * 256 - 256 patterns each.
    assert_eq!(r.failing, 2 * (256 * 256 - 256));
    assert_eq!(c.groups, vec!["next-state".to_string()]);
}

#[test]
fn a_wrong_pc12_specification_is_caught_by_sat() {
    let wrong = PcSpec {
        w: 12,
        count_beats_load: true,
    };
    let claim = Claim::step("gate/ingot4/pc-w12-wrong", "wrong", &wrong);
    let e = hw_proof::prove(&claim, &blocks().pc12, &limits()).unwrap_err();
    assert!(matches!(e, Failure::Counterexample(_)), "{e}");
}

#[test]
fn a_wrong_accumulator_specification_is_caught_by_sat_and_by_enumeration_and_they_agree() {
    let b = blocks();
    let wrong = AccSpec { ignore_cy_we: true };
    let claim = Claim::step("gate/ingot4/acc-cy-wrong", "wrong", &wrong);
    let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &b.acc, &limits()) else {
        panic!("the wrong specification was accepted");
    };
    let (i, s) = (pattern(&c.i), pattern(&c.s));
    assert_eq!((i >> 6) & 3, 0b00, "cy_we = 0, rst = 0: {c:?}");
    let cut = import(&b.acc).unwrap();
    let r = enumerate(&claim, &cut, 24, None, Some(i | (s << c.i.len()))).unwrap();
    assert_eq!(r.probe_failing, Some(true));
    // Wrong where rst = 0, cy_we = 0 and cy_d != cy: 2^4 d x 2 acc_we x (2 cy_d x 2^5 state)/2.
    assert_eq!(r.failing, 16 * 2 * 32);
    assert_eq!(c.groups, vec!["next-state".to_string()]);
}

#[test]
fn the_wrong_native_form_of_a_step_claim_is_hw08() {
    let b = blocks();
    let claim = Claim::step("gate/ingot4/acc-native", "drift", &ACC).with_native(|io| {
        let mut o = ingot4_proofs::acc_spec::acc_native(io);
        o.next ^= 1;
        o
    });
    let e = hw_proof::prove(&claim, &b.acc, &limits()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    // A two-form claim on the W = 12 block (27 bits) is refused, not accepted unchecked.
    let claim = Claim::step("gate/ingot4/pc-native", "no", &PC12)
        .with_native(ingot4_proofs::pc_spec::pc_native(12));
    let e = hw_proof::prove(&claim, &b.pc12, &limits()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    // And the default budget would enumerate 2^27 patterns; the receipt's limits do not.
    assert_eq!(limits().enum_bits, 24);
    assert_eq!(Limits::default().enum_bits, 30);
}

// ------------------------------------------------- literal PF46 vectors --
//
// `pc_model` and `acc_model` are the specifications' own native forms, so agreeing with them
// shows the netlist equals the specification, not that the specification says what PF46 says.
// These vectors are worked by hand from the spec text and are checked against the native form
// and, through the AIG evaluator, against the netlist itself.

/// A flop-order state word holding the counter value `pc`.
fn pc_state(w: usize, pc: u64) -> u64 {
    flop_order(w)
        .iter()
        .enumerate()
        .fold(0, |acc, (k, &bit)| acc | (((pc >> bit) & 1) << k))
}

struct PcVec {
    w: usize,
    pc: u64,
    load_val: u64,
    load: u64,
    en: u64,
    rst: u64,
    /// The expected `q`, `next` (the `pc + en` output) and the next state value.
    want: (u64, u64, u64),
    why: &'static str,
}

fn pc_vectors() -> Vec<PcVec> {
    let v = |w, pc, load_val, load, en, rst, want, why| PcVec {
        w,
        pc,
        load_val,
        load,
        en,
        rst,
        want,
        why,
    };
    vec![
        // PF46 6.4: pc.next = pc + en, W bits, wrapping.
        v(
            8,
            0xFF,
            0,
            0,
            1,
            0,
            (0xFF, 0, 0),
            "PF46 6.4: 0xFF + 1 wraps to 0 at W = 8",
        ),
        v(
            12,
            0xFFF,
            0,
            0,
            1,
            0,
            (0xFFF, 0, 0),
            "PF46 6.4: 0xFFF + 1 wraps to 0 at W = 12",
        ),
        v(
            8,
            0x0F,
            0,
            0,
            1,
            0,
            (0x0F, 0x10, 0x10),
            "PF46 6.4: the carry crosses nibbles",
        ),
        // Bits 10 and 11 of a W = 12 counter sit out of order in the flops (HNLF 8).
        v(
            12,
            0x3FF,
            0,
            0,
            1,
            0,
            (0x3FF, 0x400, 0x400),
            "PF46 6.4: 0x3FF + 1 reaches bit 10",
        ),
        v(
            12,
            0x7FF,
            0,
            0,
            1,
            0,
            (0x7FF, 0x800, 0x800),
            "PF46 6.4: 0x7FF + 1 reaches bit 11",
        ),
        // PF46d 4.2: PC enable; hold when neither enable nor load.
        v(
            8,
            0x34,
            0xAA,
            0,
            0,
            0,
            (0x34, 0x34, 0x34),
            "PF46d 4.2: hold (en = 0, load = 0)",
        ),
        // PF46d 4.2 / 4.3: PC load takes the load value (a load with en = 1 loads).
        v(
            8,
            0x12,
            0xAB,
            1,
            1,
            0,
            (0x12, 0x13, 0xAB),
            "PF46d 4.2: load with en = 1 gives load_val",
        ),
        v(
            8,
            0x12,
            0xAB,
            1,
            0,
            0,
            (0x12, 0x12, 0xAB),
            "PF46d 4.2: load with en = 0 gives load_val",
        ),
        v(
            12,
            0x123,
            0xFED,
            1,
            1,
            0,
            (0x123, 0x124, 0xFED),
            "PF46d 4.2: load at W = 12",
        ),
        // PF46 5 / PF46d 7: reset sets PC = 0, asynchronous, dominates the clock.
        v(
            8,
            0x34,
            0x55,
            1,
            1,
            1,
            (0, 1, 0),
            "PF46d 7: rst with load: q = 0, next state 0",
        ),
        v(
            12,
            0xABC,
            0x555,
            1,
            0,
            1,
            (0, 0, 0),
            "PF46d 7: rst with load at W = 12",
        ),
        v(
            8,
            0x34,
            0,
            0,
            0,
            1,
            (0, 0, 0),
            "PF46 5: rst clears the counter",
        ),
    ]
}

#[test]
fn literal_pf46_vectors_for_the_program_counter_hold_for_the_native_form_and_the_netlist() {
    let b = blocks();
    for t in pc_vectors() {
        let w = t.w;
        // The native form. Inputs in port order: load_val, load, en, clk, rst.
        let native = ingot4_proofs::pc_spec::pc_native(w);
        let o = native(&hw_proof::NativeIo {
            inputs: vec![t.load_val, t.load, t.en, 0, t.rst],
            state: pc_state(w, t.pc),
        });
        assert_eq!(
            (o.outputs[0], o.outputs[1], o.next),
            (t.want.0, t.want.1, pc_state(w, t.want.2)),
            "native form: {}",
            t.why
        );
        // The netlist, by the AIG evaluator: inputs load_val bits, load, en, rst; the state in
        // flop order. Outputs q then next, W bits each.
        let net = if w == 8 { &b.pc8 } else { &b.pc12 };
        let bits = |x: u64, n: usize| (0..n).map(move |k| (x >> k) & 1 == 1);
        let i: Vec<bool> = bits(t.load_val, w)
            .chain([t.load == 1, t.en == 1, t.rst == 1])
            .collect();
        let s: Vec<bool> = bits(pc_state(w, t.pc), w).collect();
        let (out, next) = step_eval(net, &i, &s);
        let mask = (1u64 << w) - 1;
        assert_eq!(
            (out & mask, out >> w, next),
            (t.want.0, t.want.1, pc_state(w, t.want.2)),
            "netlist: {}",
            t.why
        );
    }
}

type AccIn = (u64, u64, u64, u64, u64, u64, u64);
type AccOut = (u64, u64, u64, u64);

#[test]
fn literal_pf46_vectors_for_the_accumulator_hold_for_the_native_form_and_the_netlist() {
    let b = blocks();
    // (acc, cy, d, acc_we, cy_d, cy_we, rst) -> (acc out, cy out, next acc, next cy), why.
    #[rustfmt::skip]
    let vectors: [(AccIn, AccOut, &str); 7] = [
        ((5, 1, 9, 1, 0, 0, 0), (5, 1, 9, 1), "PF46 4.2 / PF46d 4.2: acc_we writes ACC, cy_we = 0 keeps CY"),
        ((5, 0, 9, 0, 1, 1, 0), (5, 0, 5, 1), "PF46 4.2 / PF46d 4.2: cy_we writes only CY, ACC kept"),
        ((6, 1, 9, 0, 0, 0, 0), (6, 1, 6, 1), "PF46 4.2: neither enable set, both kept"),
        ((6, 1, 9, 1, 0, 1, 0), (6, 1, 9, 0), "PF46d 4.2: both enables write both"),
        ((10, 1, 3, 1, 1, 1, 1), (0, 0, 0, 0), "PF46 5 / PF46d 7: rst with both writes: outputs 0, next 0"),
        ((10, 1, 3, 0, 0, 0, 1), (0, 0, 0, 0), "PF46 5: rst clears ACC and CY"),
        ((15, 0, 0, 1, 1, 0, 0), (15, 0, 0, 0), "PF46d 4.2: ACC written with 0, CY kept at 0"),
    ];
    for ((acc, cy, d, acc_we, cy_d, cy_we, rst), (o_acc, o_cy, n_acc, n_cy), why) in vectors {
        let state = acc | (cy << 4);
        let want_next = n_acc | (n_cy << 4);
        let o = ingot4_proofs::acc_spec::acc_native(&hw_proof::NativeIo {
            // d, acc_we, cy_d, cy_we, clk, rst
            inputs: vec![d, acc_we, cy_d, cy_we, 0, rst],
            state,
        });
        assert_eq!(
            (o.outputs[0], o.outputs[1], o.next),
            (o_acc, o_cy, want_next),
            "native form: {why}"
        );
        let bit = |x: u64, k: usize| (x >> k) & 1 == 1;
        let mut i: Vec<bool> = (0..4).map(|k| bit(d, k)).collect();
        i.extend([acc_we == 1, cy_d == 1, cy_we == 1, rst == 1]);
        let s: Vec<bool> = (0..5).map(|k| bit(state, k)).collect();
        let (out, next) = step_eval(&b.acc, &i, &s);
        assert_eq!(
            (out & 15, out >> 4, next),
            (o_acc, o_cy, want_next),
            "netlist: {why}"
        );
    }
}

#[test]
#[should_panic(expected = "outside 1..=16")]
fn a_zero_width_pc_specification_is_refused() {
    let _ = PcSpec::new(0);
}

#[test]
#[should_panic(expected = "outside 1..=16")]
fn a_too_wide_pc_native_form_is_refused() {
    let _ = ingot4_proofs::pc_spec::pc_native(64);
}

#[test]
#[should_panic(expected = "outside 1..=16")]
fn a_pc_specification_with_a_bad_width_set_by_hand_is_refused_when_evaluated() {
    let b = blocks();
    let bad = PcSpec {
        w: 0,
        count_beats_load: false,
    };
    let _ = hw_proof::prove(&pc12_claim(&bad), &b.pc12, &limits());
}

#[test]
fn the_widest_allowed_pc_width_builds_a_native_form() {
    // 16 is the top of the documented range: the mask does not overflow.
    let native = ingot4_proofs::pc_spec::pc_native(16);
    let o = native(&hw_proof::NativeIo {
        inputs: vec![0, 0, 1, 0, 0],
        state: pc_state(16, 0xFFFF),
    });
    assert_eq!(o.outputs[1], 0);
}

/// Opt-in (about 12 s in release): the smallest width at which the flop permutation is not the
/// identity (`0 1 10 2 ... 9`) and the block (11 + 3 + 11 = 25 bits) can still be enumerated
/// with the default `enum_bits` 30. A two-form claim there compares `pc_native`'s permutation
/// with the symbolic form's, which the W = 8 row cannot. Run: `cargo test --release --test seq
/// -- --ignored`.
#[test]
#[ignore = "about 12 s in release; run with --release -- --ignored"]
fn the_two_form_pc_claim_at_w11_compares_the_permuted_native_form_with_the_symbolic_form() {
    assert_ne!(flop_order(11), (0..11).collect::<Vec<_>>());
    let spec = PcSpec::new(11);
    let net = ingot4_proofs::blocks::pc_net(11).expect("a W = 11 counter builds");
    let claim = Claim::step(
        "gate/ingot4/pc-w11",
        include_str!("../src/pc_spec.rs"),
        &spec,
    )
    .with_native(ingot4_proofs::pc_spec::pc_native(11));
    let limits = Limits {
        enum_bits: 30,
        ..Limits::default()
    };
    let r = hw_proof::prove(&claim, &net, &limits).expect("both forms and the netlist agree");
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.rows[1].cases, Some(1 << 25));
}
