//! The sweep (ING05 2.8, conform row 5c): every single-cell mutant is killed, or is shown
//! equivalent to the original under the claim's own `Env` and `Inv` with a DRAT certificate.
//!
//! No test here reads a clock: the evidence is counts, classes and certificates.

mod common;

use common::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::FlatNetlist;
use hw_proof::enumerate::enum_work;
use hw_proof::sweep::{
    check_claims, equivalence_certificate, equivalent_under, sweep, sweep_with, Class, Detected,
    Equivalence, Scope, SweepConfig, MAX_MUTANTS,
};
use hw_proof::{
    BvDomain, Claim, Code, Failure, Kind, Limits, Mutation, Pred, Spec, SpecIo, SpecOut,
};

fn cfg() -> SweepConfig {
    SweepConfig::default()
}

// ------------------------------------------------------------------ designs --

/// `y = a | (a & b)`: by absorption this is `a`, and the `AND` is redundant.
fn redundant() -> FlatNetlist {
    let mut b = NetlistBuilder::new("absorb");
    let a = b.input_bit("a");
    let x = b.input_bit("b");
    let ab = b.and(a, x);
    let y = b.or(a, ab);
    b.output_sig("y", y);
    flat(b.finish().expect("builds"))
}

/// `y = a`.
struct IsA;

impl Spec for IsA {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        SpecOut {
            outputs: vec![io.inputs[0].clone()],
            next: None,
        }
    }
}

/// The mod-3 counter of `common`, with `d1 = q0 & !q1` in place of `d1 = q0`. The two differ only
/// in state 3 (`q1 q0 = 11`): there the plain buffer gives 1 and this gives 0, which is what the
/// specification says too (it sends 3 to 0). So this design meets the claim both under
/// `Inv = !(q1 & q0)` and over every state.
fn counter_alt() -> (FlatNetlist, usize) {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.nor(q1, q0);
    let n1 = b.not(q1);
    let d1 = b.and(q0, n1);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    let net = flat(b.finish().expect("builds"));
    let not_cell = net
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Not)
        .expect("a NOT cell");
    (net, not_cell)
}

fn step_under_inv<'a>(spec: &'a CounterSpec, inv: &'a NotThree) -> Claim<'a> {
    Claim::step("gate/t/counter", "counter spec", spec).with_inv("gate/t/inv", "gate/t/reset", inv)
}

// ------------------------------------------------------------ the gate itself --

#[test]
fn an_adder_is_swept_in_full_and_every_mutant_is_killed() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "adder spec", &spec).with_native(adder_native(2));
    let report = sweep(&net, &[&claim], &cfg()).expect("the sweep runs");
    for l in report.lines() {
        eprintln!("{l}");
    }
    let all = report.score("all");
    assert!(all.total > 30, "swept {} mutants", all.total);
    assert_eq!(all.survivors, 0, "{:?}", report.survivors());
    assert_eq!(all.killed + all.equivalent, all.total);
    assert!(report.passes());
    // A ripple adder has no redundant gate: nothing may be called equivalent.
    assert_eq!(all.equivalent, 0);
    assert_eq!(all.per_mille(), Some(1000));
    // The score is reported by catalogue name, never by the engine's coarser id.
    let names: Vec<&str> = report.scores().iter().map(|s| s.name).collect();
    assert!(names.contains(&"Sibling") && names.contains(&"Invert") && names.contains(&"Stuck"));
    assert_eq!(*names.last().unwrap(), "all");
    // The enumeration cross-check changes no verdict.
    let no_enum = SweepConfig {
        enum_work_cap: 0,
        ..cfg()
    };
    let plain = sweep(&net, &[&claim], &no_enum).unwrap();
    assert_eq!(plain.mutants, report.mutants);
    assert_eq!(plain.work.enumerated, 0);
    assert!(report.work.fully_enumerated());
}

#[test]
fn a_mux_sweep_has_mux_swaps() {
    let net = mux(2);
    let claim = Claim::comb("gate/t/mux", "mux spec", &MuxSpec);
    let report = sweep(&net, &[&claim], &cfg()).unwrap();
    assert!(report.passes(), "{:?}", report.survivors());
    assert!(report.score("MuxSwap").total >= 2);
    assert_eq!(
        report.score("MuxSwap").killed,
        report.score("MuxSwap").total
    );
}

#[test]
fn a_planted_equivalent_mutant_is_equivalent_with_a_drat_certificate() {
    let net = redundant();
    let claim = Claim::comb("gate/t/absorb", "y = a", &IsA);
    let report = sweep(&net, &[&claim], &cfg()).unwrap();
    for l in report.lines() {
        eprintln!("{l}");
    }
    assert!(report.passes(), "{:?}", report.survivors());
    let equivalent: Vec<_> = report
        .mutants
        .iter()
        .filter(|m| matches!(m.class, Class::Equivalent { .. }))
        .collect();
    // Exactly one: the AND cell (index 0) stuck at 0. `a | 0` is `a`.
    assert_eq!(equivalent.len(), 1, "{equivalent:?}");
    let planted = equivalent[0];
    assert_eq!(
        planted.mutation,
        Mutation::Stuck {
            cell: 0,
            value: false
        }
    );
    assert_eq!(planted.name, "Stuck");
    let Class::Equivalent { scope, proofs } = &planted.class else {
        unreachable!()
    };
    assert_eq!(
        *scope,
        Scope::Everywhere,
        "a redundant gate, not a narrow claim"
    );
    assert_eq!(proofs.len(), 1);
    assert_eq!(proofs[0].claim, "gate/t/absorb");
    assert_eq!(proofs[0].evidence.certificate.len(), 64);
    // The other nine edits (AND to OR, NAND, ...; the OR cell; stuck at 1) are killed, so the
    // score counts the one equivalent mutant out of the denominator.
    let all = report.score("all");
    assert_eq!((all.total, all.killed, all.equivalent), (10, 9, 1));
    assert_eq!(all.per_mille(), Some(1000));
    assert_eq!(report.score("Stuck").equivalent, 1);

    // The certificate is re-checked here, independently, by `drat-check`.
    let mutant = hw_proof::mutate::apply(&net, &planted.mutation).unwrap();
    let cert = equivalence_certificate(&net, &mutant, &claim, &Limits::default())
        .unwrap()
        .expect("equivalent, so there is a certificate");
    let accepted = drat_check::check(&cert.dimacs, &cert.drat).expect("drat-check accepts it");
    assert!(accepted.work > 0);
}

#[test]
fn a_mutant_equal_only_under_the_invariant_is_equivalent_under_env_inv_and_killed_without_it() {
    let (net, not_cell) = counter_alt();
    let (spec, inv) = (CounterSpec, NotThree);
    // The edit: the NOT of q1 stuck at 1 turns `q0 & !q1` into `q0`, which differs in state 3 only.
    let edit = Mutation::Stuck {
        cell: not_cell,
        value: true,
    };

    // Under `Inv` the claim says nothing about state 3: equivalent, in that scope only.
    let with_inv = step_under_inv(&spec, &inv);
    let report = sweep(&net, &[&with_inv], &cfg()).unwrap();
    for l in report.lines() {
        eprintln!("{l}");
    }
    assert!(report.survivor_free(), "{:?}", report.survivors());
    // ... and that is not a clean pass: the claim is narrower than the design at this cell, the
    // mutant stays in the denominator, and the score says so.
    assert!(!report.passes());
    let all = report.score("all");
    assert_eq!((all.equivalent, all.constrained), (1, 1));
    assert!(all.per_mille().unwrap() < 1000, "{all:?}");
    assert_eq!(all.live(), all.total);
    let m = report
        .mutants
        .iter()
        .find(|m| m.mutation == edit)
        .expect("the edit is in the catalogue");
    let Class::Equivalent { scope, proofs } = &m.class else {
        panic!("expected equivalent under Inv, got {:?}", m.class)
    };
    assert_eq!(*scope, Scope::UnderEnvInv);
    assert_eq!(proofs[0].claim, "gate/t/counter");
    assert_eq!(report.equivalent_under_constraints_only(), 1);
    assert!(report.lines()[0].contains("1 equivalent only under Env/Inv"));
    assert!(report.lines()[0].contains(&format!("{} killed of {}", all.killed, all.total)));

    // The same design, the same edit, a claim over every state: killed, with state 3 as the
    // counterexample's group `next-state`.
    let everywhere = Claim::step("gate/t/counter", "counter spec", &spec);
    let report = sweep(&net, &[&everywhere], &cfg()).unwrap();
    assert!(report.passes());
    assert_eq!(report.equivalent_under_constraints_only(), 0);
    let m = report.mutants.iter().find(|m| m.mutation == edit).unwrap();
    let Class::Killed { claim, groups } = &m.class else {
        panic!("expected killed without Inv, got {:?}", m.class)
    };
    assert_eq!(claim, "gate/t/counter");
    assert!(groups.contains(&"next-state".to_string()), "{groups:?}");

    // Both claims given together: the unconstrained one decides, and kills it.
    let report = sweep(&net, &[&with_inv, &everywhere], &cfg()).unwrap();
    let m = report.mutants.iter().find(|m| m.mutation == edit).unwrap();
    assert!(matches!(m.class, Class::Killed { .. }));

    // The direct question, with the original of `common` (`d1 = q0`) and `counter_alt` as the pair:
    // equivalent under Inv, different without it, and the difference is state 3.
    let plain = counter();
    let limits = Limits::default();
    match equivalent_under(&plain, &net, &with_inv, &limits).unwrap() {
        Equivalence::Equivalent(ev) => assert_eq!(ev.certificate.len(), 64),
        other => panic!("{other:?}"),
    }
    match equivalent_under(&plain, &net, &everywhere, &limits).unwrap() {
        Equivalence::Differs(d) => {
            assert_eq!(d.s, vec![true, true]);
            assert!(d.next_state);
        }
        other => panic!("{other:?}"),
    }
    assert!(equivalence_certificate(&plain, &net, &everywhere, &limits)
        .unwrap()
        .is_none());
}

#[test]
fn a_planted_live_mutant_fails_the_gate() {
    // The check is the engine's own, except that it is blind to one edit: the OR cell becomes an
    // AND, which really changes the function (`a & (a & b)` is `a & b`, not `a`).
    let net = redundant();
    let claim = Claim::comb("gate/t/absorb", "y = a", &IsA);
    let live = Mutation::Sibling {
        cell: 1,
        to: hnl_flat::CellKind::And2,
    };
    let report = sweep_with(&net, &[&claim], &cfg(), |n, m| {
        if *m == live {
            Ok(Detected::Passed)
        } else {
            check_claims(&[&claim], n, &cfg())
        }
    })
    .unwrap();
    assert!(!report.passes(), "a live mutant must fail the gate");
    let s = report.survivors();
    assert_eq!(s.len(), 1, "{s:?}");
    assert!(s[0].0.contains("Sibling"), "{s:?}");
    assert!(s[0].1.starts_with("differs from the original"), "{s:?}");
    assert_eq!(report.score("all").survivors, 1);
    assert_eq!(report.score("Sibling").survivors, 1);
    assert!(report.score("all").per_mille().is_some_and(|p| p < 1000));
    assert!(report.lines().iter().any(|l| l.contains("SURVIVOR")));
    // And the same sweep with the real check passes: the survivor was the blindness, not the design.
    assert!(sweep(&net, &[&claim], &cfg()).unwrap().passes());
}

#[test]
fn a_check_that_cannot_decide_leaves_a_survivor_with_its_reason() {
    let net = redundant();
    let claim = Claim::comb("gate/t/absorb", "y = a", &IsA);
    let report = sweep_with(&net, &[&claim], &cfg(), |n, m| {
        if matches!(m, Mutation::Invert { cell: 0 }) {
            Err(Failure::finding(Code::Hw05, "no verdict in this test"))
        } else {
            check_claims(&[&claim], n, &cfg())
        }
    })
    .unwrap();
    assert!(!report.passes());
    let s = report.survivors();
    assert_eq!(s.len(), 1);
    assert!(s[0].1.starts_with("undecided: the check"), "{s:?}");
}

// ------------------------------------------------------------------- refusals --

#[test]
fn a_sweep_of_a_design_that_fails_its_own_claim_is_refused() {
    let net = adder(2);
    let wrong = AdderSpec { w: 2, bug: true };
    let claim = Claim::comb("gate/t/adder", "wrong", &wrong);
    let e = sweep(&net, &[&claim], &cfg()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string()
            .contains("does not hold on the unmutated netlist"),
        "{e}"
    );
}

#[test]
fn a_sweep_with_no_miter_claim_is_refused_and_a_skipped_claim_is_named() {
    let (net, _) = counter_alt();
    let (spec, inv) = (CounterSpec, NotThree);
    let rst = RstInput;
    let reset = Claim::reset("gate/t/reset", "r", &rst, &[false, false]);
    let e = sweep(&net, &[&reset], &cfg()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("nothing to run"), "{e}");

    let step = step_under_inv(&spec, &inv);
    // A reset claim is run on every mutant (it is not skipped)...
    let report = sweep(&net, &[&reset, &step], &cfg()).unwrap();
    assert_eq!(
        report.claims,
        vec!["gate/t/reset".to_string(), "gate/t/counter".to_string()]
    );
    assert!(report.skipped.is_empty());
    // ... but the second form of reset cannot be run on a mutant: it is named, and while it is
    // there no passing mutant is called equivalent.
    let second = Claim::reset_second_form("gate/t/reset2", "r2");
    let report = sweep(&net, &[&second, &step], &cfg()).unwrap();
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].0, "gate/t/reset2");
    assert!(report
        .lines()
        .iter()
        .any(|l| l.contains("not run on mutants: claim gate/t/reset2")));
    assert_eq!(report.score("all").equivalent, 0);
    assert!(report
        .survivors()
        .iter()
        .all(|(_, why)| why.starts_with("unexplained: claim gate/t/reset2")));
    assert!(!report.survivor_free(), "unexplained mutants fail the gate");
    // `check_claims` skips the same claim.
    assert_eq!(
        check_claims(&[&second, &step], &net, &cfg()).unwrap(),
        Detected::Passed
    );
}

#[test]
fn a_vacuous_constraint_is_refused_not_swept() {
    let (net, _) = counter_alt();
    let (spec, inv, bad) = (CounterSpec, NotThree, Contradiction);
    let claim = step_under_inv(&spec, &inv).with_env("gate/t/env-false", &bad);
    let e = sweep(&net, &[&claim], &cfg()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw07), "{e}");
}

#[test]
fn forms_that_disagree_are_an_engine_fault_not_a_clean_sweep() {
    // The symbolic form says AND, the concrete form says OR: the SAT miter holds, the
    // enumeration does not, and the sweep refuses to pick one.
    let mut b = NetlistBuilder::new("and");
    let a = b.input("a", 2);
    let y = b.and(a[0], a[1]);
    b.output_sig("y", y);
    let net = flat(b.finish().unwrap());
    let claim = Claim::from_parts(
        Kind::Comb,
        "gate/t/and",
        "s",
        |d, io| {
            let (x, y) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
            SpecOut {
                outputs: vec![d.and(&x, &y)],
                next: None,
            }
        },
        |d, io| {
            let (x, y) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
            SpecOut {
                outputs: vec![d.or(&x, &y)],
                next: None,
            }
        },
    );
    let e = sweep(&net, &[&claim], &cfg()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    assert!(e.to_string().contains("disagrees with itself"), "{e}");
}

#[test]
fn equivalence_refuses_ports_that_do_not_match_and_predicates_that_cross_their_domain() {
    let limits = Limits::default();
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let e = equivalent_under(&adder(2), &adder(3), &claim, &limits).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("not an edit of it"), "{e}");

    let (cspec, inv) = (CounterSpec, NotThree);
    let reads_state = ReadsState;
    let c = Claim::step("gate/t/counter", "s", &cspec).with_env("gate/t/env", &reads_state);
    let e = equivalent_under(&counter(), &counter(), &c, &limits).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("reads a state bit"), "{e}");

    let reads_input = NoReset;
    let c =
        Claim::step("gate/t/counter", "s", &cspec).with_inv("gate/t/inv", "gate/t/r", &reads_input);
    let e = equivalent_under(&counter(), &counter(), &c, &limits).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("reads a primary input bit"), "{e}");

    // An environment restricts the question, too: `!rst` makes the reset path unobservable.
    let env = NoReset;
    let c = step_under_inv(&cspec, &inv).with_env("gate/t/no-reset", &env);
    let (alt, _) = counter_alt();
    assert!(matches!(
        equivalent_under(&counter(), &alt, &c, &limits).unwrap(),
        Equivalence::Equivalent(_)
    ));
}

#[test]
fn a_predicate_that_misuses_an_operation_is_a_refusal() {
    // A 2-bit environment predicate: the engine wants one bit.
    struct Wide;
    impl Pred for Wide {
        fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
            io.state.clone()
        }
    }
    let (spec, wide) = (CounterSpec, Wide);
    let c = Claim::step("gate/t/counter", "s", &spec).with_inv("gate/t/inv", "gate/t/r", &wide);
    let e = equivalent_under(&counter(), &counter(), &c, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");

    // A width mismatch inside a predicate sets the domain's sticky fault.
    struct Mismatch;
    impl Pred for Mismatch {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            let one = d.constant(1, 1);
            d.and(&io.state, &one)
        }
    }
    let m = Mismatch;
    let c = Claim::step("gate/t/counter", "s", &spec).with_inv("gate/t/inv", "gate/t/r", &m);
    let e = equivalent_under(&counter(), &counter(), &c, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("misused"), "{e}");
}

#[test]
fn a_miter_over_the_size_budget_is_hw01_and_a_bad_limit_is_refused() {
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let tiny = Limits {
        max_ands: 4,
        ..Limits::default()
    };
    let e = equivalent_under(&adder(2), &adder(2), &claim, &tiny).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    let bad = Limits {
        max_conflicts: u64::MAX,
        ..Limits::default()
    };
    assert!(equivalent_under(&adder(2), &adder(2), &claim, &bad).is_err());
    let c = SweepConfig {
        limits: bad,
        ..cfg()
    };
    assert!(sweep(&adder(2), &[&claim], &c).is_err());
}

#[test]
fn the_catalogue_cap_is_a_named_constant_and_a_design_with_nothing_to_edit_does_not_pass() {
    assert_eq!(MAX_MUTANTS, 1 << 16);
    // A wire from input to output: no cell to mutate. Nothing was tested, so the gate fails
    // closed rather than reporting an empty 100%.
    let net = FlatNetlist {
        top: "wire".into(),
        inputs: vec![hnl_flat::InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![hnl_flat::OutputPort {
            name: "y".into(),
            bits: vec![2],
        }],
        flops: vec![],
        cells: vec![],
        symbols: vec![],
    };
    struct Id;
    impl Spec for Id {
        fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            SpecOut {
                outputs: vec![io.inputs[0].clone()],
                next: None,
            }
        }
    }
    let claim = Claim::comb("gate/t/wire", "s", &Id);
    let report = sweep(&net, &[&claim], &cfg()).unwrap();
    assert!(report.mutants.is_empty());
    assert!(!report.passes());
    assert_eq!(report.score("all").per_mille(), None);
    assert!(report.lines()[0].contains("n/a"));
}

#[test]
fn no_label_or_line_uses_a_forbidden_word() {
    let net = redundant();
    let claim = Claim::comb("gate/t/absorb", "y = a", &IsA);
    let report = sweep(&net, &[&claim], &cfg()).unwrap();
    let text = report.lines().join("\n").to_lowercase();
    for w in hw_proof::labels::FORBIDDEN_WORDS {
        assert!(!text.contains(w), "`{w}` in:\n{text}");
    }
    for w in ["proven", "guaranteed", "certain"] {
        assert!(!text.contains(w), "`{w}` in:\n{text}");
    }
    assert!(!hw_proof::sweep::LABEL_EQUIVALENT
        .to_lowercase()
        .contains("proved"));
    assert!(hw_proof::labels::forbidden_word_in(hw_proof::sweep::LABEL_EQUIVALENT).is_none());
}

// ------------------------------------------------------------- budgets and hostile input --

#[test]
fn a_predicate_that_overruns_the_and_budget_is_hw01_not_a_pass() {
    // Walk the AND budget up from nothing: somewhere the predicates, not the copy of the
    // netlist, are what push the miter over it, and that is a size refusal (HW01), never a
    // fault of the predicate's own (HW10) and never a verdict.
    let (spec, inv) = (CounterSpec, NotThree);
    let claim = step_under_inv(&spec, &inv);
    let (alt, _) = counter_alt();
    let mut messages = std::collections::BTreeSet::new();
    for max_ands in 1..120 {
        let limits = Limits {
            max_ands,
            ..Limits::default()
        };
        if let Err(e) = equivalent_under(&counter(), &alt, &claim, &limits) {
            assert_eq!(e.code(), Some(Code::Hw01), "max_ands {max_ands}: {e}");
            messages.insert(e.to_string());
        }
    }
    assert!(
        messages.iter().any(|m| m.contains("over its size budget")),
        "{messages:?}"
    );
}

#[test]
fn a_netlist_the_importer_refuses_is_hw01() {
    let bad = FlatNetlist {
        top: "bad".into(),
        inputs: vec![hnl_flat::InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![hnl_flat::OutputPort {
            name: "y".into(),
            bits: vec![999],
        }],
        flops: vec![],
        cells: vec![],
        symbols: vec![],
    };
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let e = equivalent_under(&bad, &bad, &claim, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(e.to_string().contains("cannot be imported"), "{e}");
    let e = sweep(&bad, &[&claim], &cfg()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
}

#[test]
fn a_catalogue_over_the_cap_is_refused_not_truncated() {
    // A chain of 2-input ANDs: five catalogue edits per cell, so 14,000 cells are over the cap.
    let n = 14_000usize;
    let mut cells = Vec::with_capacity(n);
    let mut prev = 2u32; // the input bit
    for k in 0..n {
        cells.push(hnl_flat::Cell {
            kind: hnl_flat::CellKind::And2,
            ins: vec![prev, 2],
        });
        prev = 3 + k as u32;
    }
    let net = FlatNetlist {
        top: "chain".into(),
        inputs: vec![hnl_flat::InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![hnl_flat::OutputPort {
            name: "y".into(),
            bits: vec![prev],
        }],
        flops: vec![],
        cells,
        symbols: vec![],
    };
    let claim = Claim::comb("gate/t/chain", "y = a", &IsA);
    let e = sweep_with(&net, &[&claim], &cfg(), |_, _| Ok(Detected::Passed)).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(e.to_string().contains("too many to sweep"), "{e}");
}

#[test]
fn a_miter_with_no_verdict_inside_the_budget_leaves_a_named_survivor() {
    // Every mutant "passes" the check, so every mutant needs an equivalence miter; with no
    // conflicts allowed, some of those miters cannot be decided. A miter that is not decided is
    // a survivor, never an equivalent.
    let net = adder(3);
    let spec = AdderSpec { w: 3, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let c = SweepConfig {
        limits: Limits {
            max_conflicts: 0,
            ..Limits::default()
        },
        enum_work_cap: 0,
        ..cfg()
    };
    let report = sweep_with(&net, &[&claim], &c, |_, _| Ok(Detected::Passed)).unwrap();
    assert!(!report.passes());
    let undecided = report
        .survivors()
        .into_iter()
        .filter(|(_, why)| why.starts_with("undecided: the equivalence miter"))
        .count();
    assert!(undecided > 0, "{:?}", report.survivors());
    // and nothing was called equivalent that a budget of zero could not have decided
    for m in &report.mutants {
        if let Class::Equivalent { proofs, .. } = &m.class {
            assert!(proofs.iter().all(|p| p.evidence.conflicts == 0));
        }
    }
}

// ----------------------------------------------------- round 2: what the gate is made of --

/// `a == 0 and b == 0 and cin == 0`: one input point of the 4-bit adder.
struct OnePoint;

impl Pred for OnePoint {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let za = d.constant(4, 0);
        let a0 = d.eq(&io.inputs[0], &za);
        let b0 = d.eq(&io.inputs[1], &za);
        let c0 = d.not(&io.inputs[2]);
        let t = d.and(&a0, &b0);
        d.and(&t, &c0)
    }
}

#[test]
fn a_reset_fault_is_killed_by_the_reset_claim_not_called_equivalent() {
    // The step claim is stated under `Env = !rst`: it cannot see the reset path at all. Without
    // the reset claim, every edit that touches only the reset path is "equivalent under Env/Inv"
    // and the score is 100%. With the reset claim run on every mutant, those edits are killed by
    // it. (Fable's reproduction R1: three mutants, two FlopSibling and the reset network.)
    let net = counter();
    let (spec, inv, env, rst) = (CounterSpec, NotThree, NoReset, RstInput);
    let step = Claim::step("gate/t/counter", "s", &spec)
        .with_inv("gate/t/inv", "gate/t/reset", &inv)
        .with_env("gate/t/no-reset", &env);
    let reset = Claim::reset("gate/t/reset", "r", &rst, &[false, false]);

    // The blind sweep (the step claim alone) is the thing that was wrong.
    let blind = sweep(&net, &[&step], &cfg()).unwrap();
    let blind_equivalent: Vec<&Mutation> = blind
        .mutants
        .iter()
        .filter(|m| matches!(m.class, Class::Equivalent { .. }))
        .map(|m| &m.mutation)
        .collect();
    assert!(
        blind_equivalent.len() >= 3,
        "the step claim alone is blind to the reset path: {blind_equivalent:?}"
    );

    let report = sweep(&net, &[&step, &reset], &cfg()).unwrap();
    for l in report.lines() {
        eprintln!("{l}");
    }
    // Every mutant the reset claim fails on is killed, and by the reset claim.
    for m in &report.mutants {
        let mutant = hw_proof::mutate::apply(&net, &m.mutation).unwrap();
        let fails = matches!(
            hw_proof::prove(&reset, &mutant, &Limits::default()),
            Err(Failure::Counterexample(_))
        );
        if fails {
            assert!(
                matches!(&m.class, Class::Killed { .. }),
                "{:?} fails the reset claim but is {:?}",
                m.mutation,
                m.class
            );
        }
    }
    for edit in blind_equivalent {
        let m = report.mutants.iter().find(|m| &m.mutation == edit).unwrap();
        assert!(
            matches!(&m.class, Class::Killed { claim, .. } if claim == "gate/t/reset"),
            "{edit:?} is {:?}",
            m.class
        );
    }
    assert!(report.work.transition_pairs > 0);
    assert!(report.passes(), "{:?}", report.survivors());
}

#[test]
fn an_invariant_claim_is_run_on_every_mutant() {
    // `q != 3` from reset: the mutant that sends state 2 to 3 breaks it. The invariant claim
    // kills a mutant that the (constrained) step claim, which assumes the invariant, cannot see.
    let net = counter();
    let (spec, inv, env, rst) = (CounterSpec, NotThree, NoReset, RstInput);
    let step = Claim::step("gate/t/counter", "s", &spec)
        .with_inv("gate/t/inv", "gate/t/reset", &inv)
        .with_env("gate/t/no-reset", &env);
    let reset = Claim::reset("gate/t/reset", "r", &rst, &[false, false]);
    let invariant: Claim = Claim::invariant("gate/t/inv", "i", &rst)
        .with_predicate(&inv)
        .into();
    let without = sweep(&net, &[&step, &reset], &cfg()).unwrap();
    let with = sweep(&net, &[&step, &reset, &invariant], &cfg()).unwrap();
    assert!(with.claims.contains(&"gate/t/inv".to_string()));
    // Adding a claim never turns a kill into anything else.
    for (a, b) in without.mutants.iter().zip(&with.mutants) {
        if matches!(a.class, Class::Killed { .. }) {
            assert!(matches!(b.class, Class::Killed { .. }), "{:?}", a.mutation);
        }
    }
    // Where the two sweeps differ, the invariant claim is the one that killed.
    for (a, b) in without.mutants.iter().zip(&with.mutants) {
        if a.class != b.class {
            assert!(
                matches!(&b.class, Class::Killed { claim, .. } if claim == "gate/t/inv"),
                "{:?}: {:?} then {:?}",
                a.mutation,
                a.class,
                b.class
            );
        }
    }
    // The invariant claim is checked on the unmutated design first.
    let mut hold = counter();
    assert_eq!(
        check_claims(&[&invariant], &hold, &cfg()).unwrap(),
        Detected::Passed
    );
    // and it fails on a design that breaks it (state 2 -> 3: d0 = OR instead of NOR).
    hold = counter_spare_free_broken();
    match check_claims(&[&invariant], &hold, &cfg()).unwrap() {
        Detected::Killed { claim, .. } => assert_eq!(claim, "gate/t/inv"),
        Detected::Passed => panic!("the invariant claim must fail on a counter that reaches 3"),
    }
}

/// The counter with `d0 = q1 | q0` (the OR in place of the NOR): from state 1 it goes to 3.
fn counter_spare_free_broken() -> FlatNetlist {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.or(q1, q0);
    let d1 = b.buf(q0);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("builds"))
}

#[test]
fn constrained_equivalents_do_not_inflate_the_score() {
    // Env narrowed to one input point: nearly every edit of the adder is invisible under it.
    // Each is "equivalent under Env", the score must say so (it is NOT 100% of almost nothing),
    // and the full gate fails. (Fable's reproduction R2: 36 equivalents on adder(4).)
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let point = OnePoint;
    let narrow = Claim::comb("gate/t/adder", "s", &spec).with_env("gate/t/e", &point);
    let report = sweep(&net, &[&narrow], &cfg()).unwrap();
    let all = report.score("all");
    assert!(all.constrained >= 10, "{all:?}");
    assert_eq!(
        all.constrained, all.equivalent,
        "no redundant gate in an adder"
    );
    assert_eq!(
        all.live(),
        all.total,
        "constrained equivalents stay in the denominator"
    );
    assert!(all.per_mille().unwrap() < 1000, "{all:?}");
    assert_eq!(
        all.per_mille(),
        Some((all.killed * 1000 / all.total) as u32)
    );
    assert!(report.survivor_free());
    assert!(!report.passes());
    assert!(report.lines()[0].contains(&format!("{} killed of {}", all.killed, all.total)));

    // An unconstrained claim on the same design: nothing constrained, the gate passes.
    let wide = Claim::comb("gate/t/adder", "s", &spec);
    let report = sweep(&net, &[&wide], &cfg()).unwrap();
    assert_eq!(report.equivalent_under_constraints_only(), 0);
    assert!(report.passes());
}

#[test]
fn only_an_equivalent_everywhere_mutant_leaves_the_denominator() {
    let net = redundant();
    let claim = Claim::comb("gate/t/absorb", "y = a", &IsA);
    let report = sweep(&net, &[&claim], &cfg()).unwrap();
    let all = report.score("all");
    assert_eq!((all.equivalent, all.constrained), (1, 0));
    assert_eq!(all.live(), all.total - 1);
    assert!(report.passes());
}

#[test]
fn the_enumeration_cross_check_is_counted_and_printed() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let on = sweep(&net, &[&claim], &cfg()).unwrap();
    assert!(on.work.miter_pairs >= on.score("all").total);
    assert_eq!(on.work.enumerated, on.work.miter_pairs);
    assert!(on.work.fully_enumerated());
    assert!(on
        .lines()
        .iter()
        .any(|l| l.contains("enumeration cross-check:")
            && l.contains(&format!(
                "{} of {}",
                on.work.enumerated, on.work.miter_pairs
            ))));

    let off = sweep(
        &net,
        &[&claim],
        &SweepConfig {
            enum_work_cap: 0,
            ..cfg()
        },
    )
    .unwrap();
    assert_eq!(off.work.enumerated, 0);
    assert!(!off.work.fully_enumerated());
    assert!(off.work.miter_pairs > 0);
    assert!(off.lines().iter().any(|l| l.contains("SAT only where not")));
    // A sweep that ran nothing through the engine's check has nothing to say about enumeration.
    let none = sweep_with(&net, &[&claim], &cfg(), |_, _| Ok(Detected::Passed)).unwrap();
    assert!(!none.work.fully_enumerated());
}

#[test]
fn a_mutant_is_enumerated_against_the_spec_without_redoing_the_native_cross_check() {
    let net = adder(2);
    let cut = hnl_aig::import(&net).unwrap();
    let spec = AdderSpec { w: 2, bug: false };
    // A spy around the native form: how often it is asked says whether it was cross-checked.
    let calls = std::cell::Cell::new(0u64);
    let native = adder_native(2);
    let claim = Claim::comb("gate/t/adder", "s", &spec).with_native(|io| {
        calls.set(calls.get() + 1);
        native(io)
    });
    // The receipt path (`enumerate`, which `prove` uses) still asks it, once per live pattern.
    let receipt = hw_proof::enumerate::enumerate(&claim, &cut, 24, None, None).unwrap();
    assert_eq!(calls.get(), receipt.cases);
    calls.set(0);
    // A cap that admits the netlist comparison and not the native one: before, this claim was
    // not enumerated at all.
    let cap = 4 * enum_work(&cut, false);
    assert!(enum_work(&cut, true) > cap);
    let config = SweepConfig {
        enum_work_cap: cap,
        ..cfg()
    };
    let report = sweep(&net, &[&claim], &config).unwrap();
    assert!(report.passes(), "{:?}", report.survivors());
    assert!(report.work.fully_enumerated(), "{:?}", report.lines());
    assert_eq!(calls.get(), 0, "no mutant redoes the native cross-check");
}

#[test]
fn the_netlist_is_still_compared_with_the_spec_when_the_native_check_is_skipped() {
    // A wrong specification stands in for a wrong netlist: the walk must find the patterns.
    let cut = hnl_aig::import(&adder(2)).unwrap();
    let good = AdderSpec { w: 2, bug: false };
    let bad = AdderSpec { w: 2, bug: true };
    let claim = Claim::comb("gate/t/adder", "s", &good);
    let r = hw_proof::enumerate::enumerate_netlist(&claim, &cut, 24).unwrap();
    assert_eq!((r.failing, r.cases), (0, 32));
    let claim = Claim::comb("gate/t/adder", "s", &bad).with_native(adder_native(2));
    assert!(hw_proof::enumerate::enumerate_netlist(&claim, &cut, 24)
        .map(|r| r.failing > 0)
        .unwrap());
    // the limit on input bits is still enforced
    let e = hw_proof::enumerate::enumerate_netlist(&claim, &cut, 4).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
}

#[test]
fn check_claims_refuses_limits_above_their_ceilings() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let bad = SweepConfig {
        limits: Limits {
            max_conflicts: u64::MAX,
            ..Limits::default()
        },
        ..cfg()
    };
    let e = check_claims(&[&claim], &net, &bad).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
}

#[test]
fn the_aggregate_conflict_budget_ends_the_sweep_with_undecided_survivors() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let full = sweep(&net, &[&claim], &cfg()).unwrap();
    assert!(full.work.conflicts > 0, "{:?}", full.work);
    assert!(full.passes());
    let tight = SweepConfig {
        max_total_conflicts: full.work.conflicts / 4,
        ..cfg()
    };
    let cut = sweep(&net, &[&claim], &tight).unwrap();
    assert!(!cut.survivor_free());
    let spent = cut
        .survivors()
        .iter()
        .filter(|(_, why)| why.contains("aggregate budget"))
        .count();
    assert!(spent > 0, "{:?}", cut.survivors());
    // Deterministic: the same budget, the same sweep.
    assert_eq!(sweep(&net, &[&claim], &tight).unwrap(), cut);
    // The mutants decided before the budget ran out are the same as in the full sweep.
    for (a, b) in full.mutants.iter().zip(&cut.mutants) {
        if !matches!(b.class, Class::Survivor { .. }) {
            assert_eq!(a.class, b.class);
        }
    }
}

#[test]
fn constraint_sets_are_told_apart_by_what_they_are_not_by_their_ids() {
    let (net, not_cell) = counter_alt();
    let edit = Mutation::Stuck {
        cell: not_cell,
        value: true,
    };
    let (spec, inv, mux) = (CounterSpec, NotThree, NotThreeMux);
    let proofs_of = |claims: &[&Claim<'_>]| {
        let r = sweep_with(&net, claims, &cfg(), |_, _| Ok(Detected::Passed)).unwrap();
        let m = r.mutants.iter().find(|m| m.mutation == edit).unwrap();
        match &m.class {
            Class::Equivalent { proofs, .. } => proofs.len(),
            other => panic!("{other:?}"),
        }
    };
    let step = |id: &str, i: &str, p: &'static NotThree| {
        Claim::step(id, "s", &spec).with_inv(i, "gate/t/reset", p)
    };
    static NT: NotThree = NotThree;
    // two ids, one predicate: one constraint
    let (a, b) = (
        step("gate/t/a", "gate/t/i1", &NT),
        step("gate/t/b", "gate/t/i2", &NT),
    );
    assert_eq!(proofs_of(&[&a, &b]), 1);
    // one id, two different predicates: two constraints (an id says nothing about the predicate)
    let c = Claim::step("gate/t/a", "s", &spec).with_inv("gate/t/i1", "gate/t/reset", &inv);
    let d = Claim::step("gate/t/b", "s", &spec).with_inv("gate/t/i1", "gate/t/reset", &mux);
    assert_eq!(proofs_of(&[&c, &d]), 2);
}

// -------------------------------------------------------------------- round 3 --

#[test]
fn a_budget_of_zero_decides_nothing_and_a_cut_off_sweep_is_not_fully_enumerated() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let none = SweepConfig {
        max_total_conflicts: 0,
        ..cfg()
    };
    let report = sweep(&net, &[&claim], &none).unwrap();
    assert!(!report.survivor_free());
    assert_eq!(report.work.mutants_run, 0);
    assert!(report.work.mutants > 0);
    assert!(!report.work.fully_enumerated());
    assert!(report
        .survivors()
        .iter()
        .all(|(_, why)| why.contains("aggregate budget")));
    // a partial run: every pair it did run was enumerated, yet it is not "fully enumerated"
    let full = sweep(&net, &[&claim], &cfg()).unwrap();
    let tight = SweepConfig {
        max_total_conflicts: full.work.conflicts / 2,
        ..cfg()
    };
    let cut = sweep(&net, &[&claim], &tight).unwrap();
    assert!(cut.work.mutants_run < cut.work.mutants, "{:?}", cut.work);
    assert_eq!(cut.work.enumerated, cut.work.miter_pairs);
    assert!(!cut.work.fully_enumerated());
    assert!(cut.lines().iter().any(|l| l.contains(&format!(
        "over {} of {} mutants run",
        cut.work.mutants_run, cut.work.mutants
    ))));
    assert!(full.work.fully_enumerated());
}

#[test]
fn the_aggregate_budget_has_a_ceiling() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let over = SweepConfig {
        max_total_conflicts: hw_proof::sweep::MAX_TOTAL_CONFLICTS_CEILING + 1,
        ..cfg()
    };
    for e in [
        sweep(&net, &[&claim], &over).unwrap_err(),
        check_claims(&[&claim], &net, &over).unwrap_err(),
    ] {
        assert_eq!(e.code(), Some(Code::Hw01), "{e}");
        assert!(e.to_string().contains("max_total_conflicts"), "{e}");
    }
}
