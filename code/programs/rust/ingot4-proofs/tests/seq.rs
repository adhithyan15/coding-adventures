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
