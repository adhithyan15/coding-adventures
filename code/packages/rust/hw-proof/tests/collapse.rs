//! Collapse (VER18 6.6): a miter between two circuits of one recipe folds before any CNF.

mod common;
use common::*;
use hw_proof::labels::{label_sat_collapsed, CollapseReason, LABEL_SAT_DRAT};
use hw_proof::{prove, Claim, Limits};

#[test]
fn the_same_recipe_collapses_by_constant_fold_and_the_label_says_so() {
    let r = prove(
        &Claim::comb("gate/t/xor", "xor same", &XorSame),
        &xor2(),
        &Limits::default(),
    )
    .unwrap();
    let row = &r.rows[0];
    assert_eq!(row.label, label_sat_collapsed(CollapseReason::ConstantFold));
    assert!(row.label.ends_with("; collapsed (constant-fold)"));
    assert!(row.render().unwrap().contains(" collapsed constant-fold "));
    // The control is still mandatory and still SAT (a collapsed miter proves nothing alone).
    assert_eq!(row.control_index, Some(0));
    assert_eq!(row.conj_controls, Some((1, 1)));
}

#[test]
fn a_different_recipe_does_not_collapse() {
    let r = prove(
        &Claim::comb("gate/t/xor", "xor mux", &XorMux),
        &xor2(),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(r.rows[0].label, LABEL_SAT_DRAT);
    assert!(r.rows[0].render().unwrap().contains(" collapsed no "));
}

#[test]
fn constraints_that_pin_every_input_collapse_by_propagation_only() {
    // Env pins a = b = 1: unit propagation alone evaluates both sides and refutes Bad.
    let env = BothOne;
    let claim = Claim::comb("gate/t/xor", "xor mux", &XorMux).with_env("gate/t/env-ones", &env);
    let r = prove(&claim, &xor2(), &Limits::default()).unwrap();
    let row = &r.rows[0];
    assert_eq!(
        row.label,
        label_sat_collapsed(CollapseReason::PropagationOnly)
    );
    assert!(row
        .render()
        .unwrap()
        .contains(" collapsed propagation-only "));
    assert!(row.witness);
    // Restricted enumeration: one case survives of four, and the domain is not `full`.
    let e = &r.rows[1];
    assert_eq!(e.domain, "restricted:gate/t/env-ones");
    // `cases` is the live count: the one pattern the constraints leave, not 2^n.
    assert_eq!(e.cases, Some(1));
}
