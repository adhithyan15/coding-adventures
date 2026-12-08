//! Non-vacuity (VER18 6.4) and structural refusals for the transition-system claims.

mod common;
use common::*;
use hw_proof::{BvDomain, Claim, Code, Limits, Pred, SpecIo};

fn code(r: Result<hw_proof::Report, hw_proof::Failure>) -> Option<Code> {
    r.err().and_then(|e| e.code())
}

#[test]
fn a_reset_predicate_that_is_always_true_is_vacuous() {
    // Rst = 1 on every input: `Env and not Rst` is unsatisfiable, reset says nothing.
    let rst = Const(true);
    let claim = Claim::reset("gate/t/reset", "s", &rst, &[false, false]);
    let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw07), "{e}");
    assert!(e.to_string().contains("not Rst"), "{e}");
}

#[test]
fn a_reset_predicate_that_is_never_true_is_vacuous() {
    let rst = Const(false);
    let claim = Claim::reset("gate/t/reset", "s", &rst, &[false, false]);
    let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw07), "{e}");
    assert!(e.to_string().contains("reset predicate"), "{e}");
}

#[test]
fn an_environment_that_contradicts_reset_is_vacuous() {
    // Env = !rst and Rst = rst: no input is both.
    let (rst, env) = (RstInput, InputLow(1));
    let claim =
        Claim::reset("gate/t/reset", "s", &rst, &[false, false]).with_env("gate/t/env", &env);
    assert_eq!(
        code(prove(&claim, &counter(), &Limits::default())),
        Some(Code::Hw07)
    );
    let p = StateLow(0);
    let inv = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&p)
        .with_env("gate/t/env", &env);
    assert_eq!(
        code(prove(&inv, &shift_zero(), &Limits::default())),
        Some(Code::Hw07)
    );
}

#[test]
fn an_unsatisfiable_invariant_is_vacuous() {
    struct Never;
    impl Pred for Never {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            let a = d.bit(&io.state, 0);
            let n = d.not(&a);
            d.and(&a, &n)
        }
    }
    let (rst, p) = (RstInput, Never);
    for claim in [
        Claim::invariant("gate/t/inv", "s", &rst).with_predicate(&p),
        Claim::bmc("gate/t/bmc", "s", &rst, 2).with_predicate(&p),
    ] {
        let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw07), "{e}");
        assert!(e.to_string().contains("invariant"), "{e}");
    }
}

#[test]
fn predicates_over_the_wrong_kind_of_bit_are_refused() {
    struct ReadsState;
    impl Pred for ReadsState {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            d.bit(&io.state, 0)
        }
    }
    let ok_rst = RstInput;
    // Rst reads state.
    let bad_rst = ReadsState;
    let c = Claim::reset("gate/t/reset", "s", &bad_rst, &[false, false]);
    let e = prove(&c, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(
        e.to_string().contains("reset predicate reads a state bit"),
        "{e}"
    );
    // P reads an input.
    let reads_input = InputLow(1);
    let c = Claim::invariant("gate/t/inv", "s", &ok_rst).with_predicate(&reads_input);
    let e = prove(&c, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("reads a primary input"), "{e}");
    // Env reads state.
    let c = Claim::invariant("gate/t/inv", "s", &ok_rst)
        .with_predicate(&NotThree)
        .with_env("gate/t/env", &ReadsState);
    let e = prove(&c, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(
        e.to_string()
            .contains("environment predicate reads a state bit"),
        "{e}"
    );
    // A two-bit predicate.
    struct Wide;
    impl Pred for Wide {
        fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
            io.state.clone()
        }
    }
    let c = Claim::invariant("gate/t/inv", "s", &ok_rst).with_predicate(&Wide);
    let e = prove(&c, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("2 bits wide"), "{e}");
}

#[test]
fn a_transition_claim_cites_nothing() {
    let (rst, p) = (RstInput, NotThree);
    let c = Claim::from(Claim::invariant("gate/t/inv", "s", &rst).with_predicate(&p))
        .with_inv("gate/t/i", "gate/t/r", &p);
    // `with_inv` replaced the conjunct set and set a citation: refused (HW10).
    assert_eq!(
        code(prove(&c, &counter(), &Limits::default())),
        Some(Code::Hw10)
    );
}

#[test]
fn a_combinational_block_has_no_state_for_an_invariant() {
    let (rst, p) = (RstInput, StateLow(0));
    let c = Claim::invariant("gate/t/inv", "s", &rst).with_predicate(&p);
    assert_eq!(
        code(prove(&c, &xor2(), &Limits::default())),
        Some(Code::Hw10)
    );
}

#[test]
fn a_constant_property_has_no_control_and_is_refused() {
    // P = true: every obligation is UNSAT and no mutation can change that: HW06, never a row.
    let (rst, p) = (RstInput, Const(true));
    let c = Claim::invariant("gate/t/inv", "s", &rst).with_predicate(&p);
    let e = prove(&c, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06), "{e}");
    assert!(e.to_string().contains("no control"), "{e}");
}

#[test]
fn a_budget_of_zero_conflicts_is_no_verdict_not_a_pass() {
    let (rst, p) = (RstInput, NotThree);
    let c = Claim::invariant("gate/t/inv", "s", &rst).with_predicate(&p);
    let none = Limits {
        max_conflicts: 0,
        ..Limits::default()
    };
    let e = prove(&c, &counter(), &none).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw05), "{e}");
}

#[test]
fn limits_above_their_ceilings_are_refused() {
    let (rst, p) = (RstInput, NotThree);
    let c = Claim::invariant("gate/t/inv", "s", &rst).with_predicate(&p);
    for l in [
        Limits {
            max_conjuncts: 33,
            ..Limits::default()
        },
        Limits {
            max_bmc_depth: 33,
            ..Limits::default()
        },
        Limits {
            max_state_bits: 1025,
            ..Limits::default()
        },
    ] {
        assert_eq!(code(prove(&c, &counter(), &l)), Some(Code::Hw01));
    }
}
