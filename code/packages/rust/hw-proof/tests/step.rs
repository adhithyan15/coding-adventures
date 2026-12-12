//! `step-equiv` (VER18 5.2, 5.4) and non-vacuity (6.4): the mod-3 counter of section 3.8.

mod common;
use common::*;
use hw_proof::{rung_of, Claim, Code, Failure, Limits, Rung};

fn counter_claim<'a>(spec: &'a CounterSpec, inv: &'a NotThree) -> Claim<'a> {
    Claim::step("gate/t/counter", "counter spec", spec).with_inv("gate/t/inv", "gate/t/reset", inv)
}

#[test]
fn the_counter_steps_like_its_specification_under_the_invariant() {
    let (spec, inv) = (CounterSpec, NotThree);
    let r = prove(&counter_claim(&spec, &inv), &counter(), &Limits::default()).unwrap();
    let miter = &r.rows[0];
    assert_eq!(miter.inv.as_deref(), Some("gate/t/inv"));
    assert_eq!(miter.reset.as_deref(), Some("gate/t/reset"));
    assert!(miter.witness, "Inv is witnessed satisfiable");
    assert!(miter.iface.as_deref().unwrap().starts_with("K=1,inv="));
    // The miter is UNSAT with a checked proof, but it is stated under an invariant that slice 1
    // cannot establish (no `invariant` or `reset` claim kind): the row ranks `tested`, never
    // `checked`, and it cannot be rendered into a receipt at all (VER18 8.2, 14.2).
    assert_eq!(rung_of(miter), Rung::Tested);
    let e = miter.render().unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("stated under an invariant"), "{e}");
    // Under an invariant the enumeration is restricted, and ranks `tested`, never `exhaustive`.
    let e = &r.rows[1];
    assert_eq!(e.domain, "restricted:gate/t/inv");
    assert_eq!(rung_of(e), Rung::Tested);
    // Both compared groups (the output port q and next-state) have their own control.
    assert_eq!(miter.conj_controls, Some((2, 2)));
}

#[test]
fn without_the_invariant_state_three_is_a_counterexample() {
    // The netlist sends 3 to 2; the specification (which does not define 3) sends it to 0.
    let spec = CounterSpec;
    let claim = Claim::step("gate/t/counter", "counter spec", &spec);
    let Failure::Counterexample(c) = prove(&claim, &counter(), &Limits::default()).unwrap_err()
    else {
        panic!("expected a counterexample")
    };
    assert_eq!(c.s, vec![true, true], "the unreachable state q1 q0 = 11");
    assert_eq!(c.i, vec![false], "rst = 0");
    assert_eq!(c.groups, vec!["next-state".to_string()]);
}

#[test]
fn an_environment_restricts_the_domain_and_is_listed() {
    let (spec, inv, env) = (CounterSpec, NotThree, NoReset);
    let claim = counter_claim(&spec, &inv).with_env("gate/t/env-no-reset", &env);
    let r = prove(&claim, &counter(), &Limits::default()).unwrap();
    assert_eq!(r.rows[0].env.as_deref(), Some("gate/t/env-no-reset"));
    assert_eq!(
        r.rows[1].domain,
        "restricted:gate/t/env-no-reset+gate/t/inv"
    );
    let iface = r.rows[0].iface.as_deref().unwrap();
    assert!(iface.contains(",env="), "iface binds the environment cone");
    // The row with its citation fields removed still carries the invariant's digest in its
    // iface: an assumption with no citation, which does not render.
    let mut row = r.rows[0].clone();
    (row.inv, row.reset, row.kind) = (None, None, None);
    let e = row.render().unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("inv digest"), "{e}");
    // The row of the same claim without the invariant renders, with the environment listed.
    let env_part = iface.split(',').find(|p| p.starts_with("env=")).unwrap();
    row.iface = Some(format!("K=1,{env_part}"));
    let line = row.render().unwrap();
    assert!(line.contains(" env gate/t/env-no-reset "));
}

#[test]
fn an_environment_that_reads_state_is_refused_with_hw10() {
    let (spec, bad) = (CounterSpec, ReadsState);
    let claim =
        Claim::step("gate/t/counter", "counter spec", &spec).with_env("gate/t/env-bad", &bad);
    let err = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw10));
    assert!(err
        .to_string()
        .contains("environment predicate reads a state bit"));
}

#[test]
fn an_invariant_that_reads_an_input_is_refused_with_hw10() {
    let (spec, bad) = (CounterSpec, NoReset);
    let claim = Claim::step("gate/t/counter", "counter spec", &spec).with_inv(
        "gate/t/inv",
        "gate/t/reset",
        &bad,
    );
    let err = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw10));
    assert!(err
        .to_string()
        .contains("invariant predicate reads a primary input"));
}

#[test]
fn a_contradictory_environment_is_refused_as_vacuous_with_hw07() {
    let (spec, inv, bad) = (CounterSpec, NotThree, Contradiction);
    let claim = counter_claim(&spec, &inv).with_env("gate/t/env-false", &bad);
    let err = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw07));
}

#[test]
fn an_unsatisfiable_invariant_is_vacuous_too() {
    // Inv = q0 & !q0 is never true: every step claim under it would hold for free.
    struct Never;
    impl hw_proof::Pred for Never {
        fn eval<D: hw_proof::BvDomain>(&self, d: &mut D, io: &hw_proof::SpecIo<D::V>) -> D::V {
            let q0 = d.bit(&io.state, 0);
            let n = d.not(&q0);
            d.and(&q0, &n)
        }
    }
    let (spec, never) = (CounterSpec, Never);
    let claim = Claim::step("gate/t/counter", "counter spec", &spec).with_inv(
        "gate/t/inv",
        "gate/t/reset",
        &never,
    );
    assert_eq!(
        prove(&claim, &counter(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw07)
    );
}

#[test]
fn the_claim_kind_must_match_the_module() {
    let (spec, inv) = (CounterSpec, NotThree);
    // step-equiv on a module with no flip-flops, comb-equiv on one with flip-flops.
    let a = AdderSpec { w: 4, bug: false };
    let step_on_comb = Claim::step("gate/t/adder", "adder spec", &a);
    assert_eq!(
        prove(&step_on_comb, &adder(4), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    let comb_on_seq = Claim::comb("gate/t/counter", "counter spec", &spec);
    let err = prove(&comb_on_seq, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw10));
    let _ = inv;
}

#[test]
fn a_mutated_counter_is_caught_under_the_invariant() {
    // NOR2 -> OR2 (the control of VER18 7.3): 0 -> 0 and 1 -> 3, which breaks the spec.
    let net = counter();
    let nor = net
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Nor2)
        .unwrap();
    let m = hw_proof::Mutation::Sibling {
        cell: nor,
        to: hnl_flat::CellKind::Or2,
    };
    let bad = hw_proof::mutate::apply(&net, &m).unwrap();
    let (spec, inv) = (CounterSpec, NotThree);
    let err = prove(&counter_claim(&spec, &inv), &bad, &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw03));
}
