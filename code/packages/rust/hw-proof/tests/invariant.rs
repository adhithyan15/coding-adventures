//! `invariant` (VER18 5.5, 1-induction with conjunct sets) and `bmc(N)`.

mod common;
use common::*;
use hw_proof::{rung_of, Claim, Code, Failure, Limits, Rung};

#[test]
fn the_mod3_counter_pointer_invariant_is_inductive_with_base_and_step_rows() {
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::invariant("gate/t/inv", "inv spec", &rst).with_predicate(&p);
    let r = prove(&claim, &counter(), &Limits::default()).unwrap();
    let ids: Vec<&str> = r.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["gate/t/inv/base", "gate/t/inv/step"]);
    for row in &r.rows {
        assert_eq!(row.method, hw_proof::receipt::Method::Induction);
        assert_eq!(row.k, Some(1));
        assert_eq!(rung_of(row), Rung::Checked);
        assert_eq!(row.label, hw_proof::labels::LABEL_INDUCTION);
        assert!(row.witness);
        assert_eq!(row.conj_controls, Some((1, 1)));
        let iface = row.iface.as_deref().unwrap();
        assert!(iface.starts_with("K=1,inv="), "{iface}");
        assert!(iface.contains(",rst="), "{iface}");
        assert!(
            row.render()
                .unwrap()
                .ends_with(" kind invariant-base bounded - cites -")
                || row
                    .render()
                    .unwrap()
                    .ends_with(" kind invariant-step bounded - cites -")
        );
    }
    // The controls are netlist edits (VER18 7.2 rule 1): the step row's first kill is the
    // first candidate in the cone that breaks `P` (here the BUF of the carry bit, inverted).
    let step = &r.uncommitted.rows[1];
    assert!(step.control.starts_with("M-"), "{}", step.control);
    // No single edit breaks the base (a flop reset to 01 or 10 still satisfies `!(q1 & q0)`):
    // the control is the whole reset network flipped, a netlist edit as well.
    let base = &r.uncommitted.rows[0];
    assert!(base.control.contains("ResetNetwork"), "{}", base.control);
    assert!(base.survivors.len() >= 5, "{:?}", base.survivors);
}

#[test]
fn the_catalogue_edit_nor_to_or_is_the_sabotage_of_the_worked_example() {
    // VER18 5.5 / 7.3: `M-sibling` on NOR2(q1, q0): NOR2 -> OR2, applied by the engine's own
    // mutation, gives the same failing step as the hand-built `counter_or`.
    let net = counter();
    let cell = net
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Nor2)
        .expect("the NOR2");
    let mutant = hw_proof::mutate::apply(
        &net,
        &hw_proof::Mutation::Sibling {
            cell,
            to: hnl_flat::CellKind::Or2,
        },
    )
    .unwrap();
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::invariant("gate/t/inv", "inv spec", &rst).with_predicate(&p);
    let Failure::Counterexample(c) = prove(&claim, &mutant, &Limits::default()).unwrap_err() else {
        panic!("expected a counterexample")
    };
    assert_eq!((c.s, c.i), (vec![true, false], vec![false]));
}

#[test]
fn the_sabotaged_counter_nor_to_or_breaks_the_step_with_a_replayed_counterexample() {
    // VER18 5.5 worked example: OR2 for NOR2 sends state 1 to 3.
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::invariant("gate/t/inv", "inv spec", &rst).with_predicate(&p);
    let Failure::Counterexample(c) = prove(&claim, &counter_or(), &Limits::default()).unwrap_err()
    else {
        panic!("expected a counterexample")
    };
    // State (q1, q0) = (0, 1), i.e. flop order [q0, q1] = [1, 0]; rst = 0.
    assert_eq!(c.s, vec![true, false]);
    assert_eq!(c.i, vec![false]);
    assert_eq!(c.claim, "gate/t/inv/step");
    assert!(c.groups[0].contains("not preserved"), "{:?}", c.groups);
    // The cycle model agrees: from (q0,q1) = (1,0) the mutant goes to (1,1).
    let net_or = counter_or();
    let mut m = hnl_flat::Machine::new(&net_or).unwrap();
    m.set_state(&[true, false]).unwrap();
    m.step(&[false, false]).unwrap();
    assert_eq!(m.state(), &[true, true]);
    let net_ok = counter();
    let mut ok = hnl_flat::Machine::new(&net_ok).unwrap();
    ok.set_state(&[true, false]).unwrap();
    ok.step(&[false, false]).unwrap();
    assert_eq!(ok.state(), &[false, true]);
}

#[test]
fn a_wrong_invariant_fails_closed_with_no_row() {
    // `not state 1` holds after reset but 0 -> 1: base is UNSAT, step is SAT.
    let (rst, p) = (RstInput, NotOne);
    let claim = Claim::invariant("gate/t/inv", "wrong", &rst).with_predicate(&p);
    let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    assert!(e.to_string().contains("counterexample to induction"), "{e}");
}
