//! The `reset` claim (VER18 5.3, first form).

mod common;
use common::*;
use hw_proof::{rung_of, Claim, Code, Failure, Limits, Rung};

#[test]
fn the_sticky_halted_reset_bug_is_found_where_a_zero_powerup_simulator_sees_nothing() {
    let net = sticky(false);
    // The simulator view: power up at 0, hold reset for a clock: it looks reset.
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    assert_eq!(m.state(), &[false]);
    m.step(&[false, true, false]).unwrap();
    assert_eq!(
        m.state(),
        &[false],
        "the design looks reset from the power-up state"
    );
    // The claim quantifies over ALL states.
    let rst = RstInput;
    let claim = Claim::reset("gate/t/reset", "sticky reset", &rst, &[false]);
    let Failure::Counterexample(c) = prove(&claim, &net, &Limits::default()).unwrap_err() else {
        panic!("expected a counterexample")
    };
    assert_eq!(c.s, vec![true], "halted = 1 before the reset clock");
    assert_eq!(c.i, vec![true, false], "rst = 1, hlt = 0");
    assert!(c.groups[0].contains("state bit 0"), "{:?}", c.groups);
    // The same one-clock run on the cycle model: halted stays 1.
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    m.set_state(&[true]).unwrap();
    m.step(&[false, true, false]).unwrap();
    assert_eq!(m.state(), &[true]);
}

#[test]
fn a_reset_that_reaches_init_has_a_row_with_controls_and_witnesses() {
    let rst = RstInput;
    for net in [sticky(true), counter()] {
        let init = vec![false; net.flops.len()];
        let claim = Claim::reset("gate/t/reset", "reset spec", &rst, &init);
        let r = prove(&claim, &net, &Limits::default()).unwrap();
        assert_eq!(r.rows.len(), 1);
        let row = &r.rows[0];
        assert_eq!(row.id, "gate/t/reset");
        assert_eq!(row.kind, Some(hw_proof::RowKind::Reset));
        assert!(row.witness);
        assert_eq!(row.conj_controls, Some((init.len(), init.len())));
        assert_eq!(rung_of(row), Rung::Checked);
        let iface = row.iface.as_deref().unwrap();
        assert!(iface.starts_with("K=1,rst="), "{iface}");
        let line = row.render().unwrap();
        assert!(line.ends_with(" kind reset bounded - cites -"), "{line}");
        assert!(line.contains(" method sat-drat "));
    }
}

#[test]
fn a_flop_whose_reset_path_is_removed_is_a_control_that_replays() {
    // The first-kill control on the counter's reset is a netlist edit that breaks reset.
    let rst = RstInput;
    let claim = Claim::reset("gate/t/reset", "reset spec", &rst, &[false, false]);
    let r = prove(&claim, &counter(), &Limits::default()).unwrap();
    assert!(!r.uncommitted.rows[0].control.is_empty());
}

#[test]
fn a_flop_without_a_reset_path_makes_the_miter_sat_and_replay() {
    // q1 is a plain DFF holding its value: reset does not clear it, so from q1 = 1 one reset
    // clock leaves q1 = 1, and the claim fails on state bit 1.
    let rst = RstInput;
    let claim = Claim::reset("gate/t/reset", "reset spec", &rst, &[false, false]);
    let Failure::Counterexample(c) =
        prove(&claim, &counter_no_reset_on_q1(), &Limits::default()).unwrap_err()
    else {
        panic!("expected a counterexample")
    };
    assert_eq!(
        c.groups,
        vec!["state bit 1 after one reset clock".to_string()]
    );
    assert_eq!(c.i, vec![true], "rst = 1");
    assert!(c.s[1], "q1 = 1 survives the reset clock");
}

#[test]
fn the_intended_value_matters_and_a_wrong_one_is_a_counterexample() {
    // Reset sets both flops to 0; a claim that says init = (1, 0) is false on every state.
    let rst = RstInput;
    let claim = Claim::reset("gate/t/reset", "wrong init", &rst, &[true, false]);
    let Failure::Counterexample(c) = prove(&claim, &counter(), &Limits::default()).unwrap_err()
    else {
        panic!("expected a counterexample")
    };
    assert_eq!(
        c.groups,
        vec!["state bit 0 after one reset clock".to_string()]
    );
}

#[test]
fn a_set_flop_reset_to_one_is_checked_against_its_init() {
    // `DFF_S`-style: sticky(true) is DFF_R; flip it with the engine's own mutation and the
    // reset image is 1: init = [true] holds on the mutant and [false] does not.
    let mutant =
        hw_proof::mutate::apply(&sticky(true), &hw_proof::Mutation::FlopSibling { flop: 0 })
            .expect("a DFF_R flips");
    let rst = RstInput;
    let ones = Claim::reset("gate/t/reset", "ones", &rst, &[true]);
    assert!(prove(&ones, &mutant, &Limits::default()).is_ok());
    let zeros = Claim::reset("gate/t/reset", "zeros", &rst, &[false]);
    assert_eq!(
        prove(&zeros, &mutant, &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw03)
    );
}

#[test]
fn a_dont_care_set_and_the_second_form_are_refused_with_hw10() {
    let rst = RstInput;
    let d = Claim::reset("gate/t/reset", "s", &rst, &[false, false]).with_dont_care(&[1]);
    let e = prove(&d, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("refine"), "{e}");
    let second = Claim::reset_second_form("gate/t/reset", "s");
    let e = prove(&second, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("second form"), "{e}");
}

#[test]
fn reset_claim_shape_is_checked() {
    let rst = RstInput;
    let short = Claim::reset("gate/t/reset", "s", &rst, &[false]);
    let e = prove(&short, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("initial values"), "{e}");
    // A combinational block has nothing to reset.
    let comb = Claim::reset("gate/t/reset", "s", &rst, &[]);
    assert_eq!(
        prove(&comb, &xor2(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    // A reset claim carries no invariant conjuncts and cites nothing.
    let p = NotThree;
    let with_inv = Claim::reset("gate/t/reset", "s", &rst, &[false, false])
        .with_inv("gate/t/i", "gate/t/r", &p);
    assert_eq!(
        prove(&with_inv, &counter(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    let tight = Limits {
        max_state_bits: 1,
        ..Limits::default()
    };
    let big = Claim::reset("gate/t/reset", "s", &rst, &[false, false]);
    assert_eq!(
        prove(&big, &counter(), &tight).unwrap_err().code(),
        Some(Code::Hw01)
    );
}

#[test]
fn the_reset_row_binds_init_into_its_spec_digest() {
    let rst = RstInput;
    let mutant =
        hw_proof::mutate::apply(&sticky(true), &hw_proof::Mutation::FlopSibling { flop: 0 })
            .unwrap();
    let a = prove(
        &Claim::reset("gate/t/reset", "s", &rst, &[true]),
        &mutant,
        &Limits::default(),
    )
    .unwrap();
    let b = prove(
        &Claim::reset("gate/t/reset", "s", &rst, &[true]),
        &mutant,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(
        a.rows[0].render().unwrap(),
        b.rows[0].render().unwrap(),
        "deterministic"
    );
    // Same source text, different init: a different spec digest.
    let net = sticky(true);
    let z = prove(
        &Claim::reset("gate/t/reset", "s", &rst, &[false]),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_ne!(a.rows[0].spec, z.rows[0].spec);
}
