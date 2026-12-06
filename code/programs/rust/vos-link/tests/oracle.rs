//! CC11's pure judge ([`vos_link::oracle`], VOS-039c): the cases a fixture crate cannot reach, because
//! the document analysis only returns a `BuildShape` that is a constructor (or not) and the other
//! shapes (a budget given up, a wide model) are decided by the walk's own limits.

use std::collections::{BTreeMap, BTreeSet};

use vos_link::build_gen::PlanEntry;
use vos_link::oracle::{
    is_numeric_type, judge, load, successor_ops, Facts, NATURAL_PAIR_FAULT, ORACLE_FAULT,
};
use vos_manifest::warrant::{BuildShape, OpFact};

fn no_natural_pairs() -> &'static BTreeSet<String> {
    static EMPTY: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(BTreeSet::new)
}

fn no_ineligible_natural_pairs() -> &'static BTreeSet<String> {
    static EMPTY: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(BTreeSet::new)
}

fn entry(claim: &str) -> PlanEntry {
    PlanEntry {
        tier: "exhaustive".into(),
        name: claim.into(),
        fault: ORACLE_FAULT.into(),
        attack: None,
        line: 1,
    }
}

/// The claims the contract owns in the fixtures: `c1`.
fn owned() -> BTreeSet<String> {
    ["c1".to_string()].into_iter().collect()
}

fn faults(pairs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
    pairs
        .iter()
        .map(|(o, f)| (o.to_string(), f.iter().map(|x| x.to_string()).collect()))
        .collect()
}

/// A compliant crate's facts: the build shape, the successors, their faults, the plan and the calls.
type GoodFacts = (
    BuildShape,
    BTreeSet<String>,
    BTreeMap<String, Vec<String>>,
    Vec<PlanEntry>,
    Vec<(String, Vec<String>)>,
);

fn good_facts() -> GoodFacts {
    (
        BuildShape::Constructor {
            in_cone: vec![true, false],
        },
        ["ins".to_string()].into_iter().collect(),
        faults(&[("ins", &["field-zero", ORACLE_FAULT])]),
        vec![entry("c1")],
        vec![("c1".to_string(), vec!["ins".to_string()])],
    )
}

#[test]
fn a_compliant_crate_has_no_finding() {
    let (b, s, f, p, c) = good_facts();
    assert!(judge(&Facts {
        build: &b,
        successors: &s,
        natural_pairs: no_natural_pairs(),
        ineligible_natural_pairs: no_ineligible_natural_pairs(),
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &f,
        plan: &p,
        calls: &c
    })
    .is_empty());
}

#[test]
fn a_cone_walk_that_cannot_decide_fails_closed() {
    let (_, s, f, p, c) = good_facts();
    for (shape, word) in [
        (BuildShape::Missing, "is missing"),
        (BuildShape::NotConstructor, "not an `Impl(..)` constructor"),
        (BuildShape::BudgetExhausted, "could not decide"),
        (BuildShape::WideModel, "could not decide"),
    ] {
        let out = judge(&Facts {
            build: &shape,
            successors: &s,
            natural_pairs: no_natural_pairs(),
            ineligible_natural_pairs: no_ineligible_natural_pairs(),
            last_field: Some("U8"),
            unclassified: &[],
            owned: &owned(),
            faults: &f,
            plan: &p,
            calls: &c,
        });
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].contains(word), "{out:?}");
    }
}

#[test]
fn a_constructor_with_no_field_is_refused_not_a_panic() {
    // `Impl()` has no last field: the subtraction that finds it must not underflow.
    let (_, s, f, p, c) = good_facts();
    let shape = BuildShape::Constructor { in_cone: vec![] };
    let out = judge(&Facts {
        build: &shape,
        successors: &s,
        natural_pairs: no_natural_pairs(),
        ineligible_natural_pairs: no_ineligible_natural_pairs(),
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &f,
        plan: &p,
        calls: &c,
    });
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].contains("are none;"), "{out:?}");
}

#[test]
fn a_flip_fault_that_is_not_the_oracle_fault_does_not_count() {
    // `field-flip` on the claim is another fault: only `field-flip-last` reaches the last field.
    let (b, s, f, _, c) = good_facts();
    let mut e = entry("c1");
    e.fault = "field-flip".into();
    let out = judge(&Facts {
        build: &b,
        successors: &s,
        natural_pairs: no_natural_pairs(),
        ineligible_natural_pairs: no_ineligible_natural_pairs(),
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &f,
        plan: &[e],
        calls: &c,
    });
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].contains("no `exhaustive/<claim> field-flip-last` entry"),
        "{out:?}"
    );
}

struct NaturalPairFacts {
    build: BuildShape,
    successors: BTreeSet<String>,
    faults: BTreeMap<String, Vec<String>>,
    plan: Vec<PlanEntry>,
    calls: Vec<(String, Vec<String>)>,
    ineligible: BTreeSet<String>,
}

fn natural_pair_facts() -> NaturalPairFacts {
    let mut plan = entry("c1");
    plan.fault = NATURAL_PAIR_FAULT.into();
    plan.attack = Some("step".into());
    NaturalPairFacts {
        build: BuildShape::Constructor {
            in_cone: vec![true, false],
        },
        successors: ["step".to_string()].into_iter().collect(),
        faults: faults(&[("step", &[NATURAL_PAIR_FAULT])]),
        plan: vec![plan],
        calls: vec![("c1".to_string(), vec!["step".to_string()])],
        ineligible: BTreeSet::new(),
    }
}

#[test]
fn a_natural_pair_requires_its_exact_tuple_fault_and_attack_selector() {
    let source = natural_pair_facts();
    let natural_pairs = ["step".to_string()].into_iter().collect();
    let facts = Facts {
        build: &source.build,
        successors: &source.successors,
        natural_pairs: &natural_pairs,
        ineligible_natural_pairs: &source.ineligible,
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &source.faults,
        plan: &source.plan,
        calls: &source.calls,
    };
    assert!(judge(&facts).is_empty());

    let mut wrong_faults = source.faults.clone();
    wrong_faults.insert("step".into(), vec![ORACLE_FAULT.into()]);
    let wrong_fault = judge(&Facts {
        faults: &wrong_faults,
        ..facts
    });
    assert!(wrong_fault
        .iter()
        .any(|finding| finding.contains(NATURAL_PAIR_FAULT)));

    let mut wrong_plan_fault = source.plan.clone();
    wrong_plan_fault[0].fault = ORACLE_FAULT.into();
    let wrong_plan = judge(&Facts {
        plan: &wrong_plan_fault,
        ..facts
    });
    assert!(wrong_plan
        .iter()
        .any(|finding| finding.contains("no `exhaustive/<claim> tuple1-field-flip-last`")));

    let mut missing_attack = source.plan.clone();
    missing_attack[0].attack = None;
    let wrong_attack = judge(&Facts {
        plan: &missing_attack,
        ..facts
    });
    assert!(wrong_attack
        .iter()
        .any(|finding| finding.contains("attack=\"step\"")));
}

#[test]
fn an_ineligible_natural_pair_cannot_fall_back_to_the_legacy_fault() {
    let mut source = natural_pair_facts();
    source.ineligible.insert("step".into());
    source
        .faults
        .insert("step".into(), vec![ORACLE_FAULT.into()]);
    source.plan[0].fault = ORACLE_FAULT.into();
    source.plan[0].attack = None;
    let natural_pairs = ["step".to_string()].into_iter().collect();
    let out = judge(&Facts {
        build: &source.build,
        successors: &source.successors,
        natural_pairs: &natural_pairs,
        ineligible_natural_pairs: &source.ineligible,
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &source.faults,
        plan: &source.plan,
        calls: &source.calls,
    });
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].contains("not eligible for `tuple1-field-flip-last`"));
}

#[test]
fn a_natural_pair_claim_cannot_borrow_a_sibling_successor() {
    let mut source = natural_pair_facts();
    source.successors.insert("sibling".into());
    source
        .faults
        .insert("sibling".into(), vec![NATURAL_PAIR_FAULT.into()]);
    source.calls[0].1.push("sibling".into());
    let natural_pairs = ["step".to_string(), "sibling".to_string()]
        .into_iter()
        .collect();
    let out = judge(&Facts {
        build: &source.build,
        successors: &source.successors,
        natural_pairs: &natural_pairs,
        ineligible_natural_pairs: &source.ineligible,
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &source.faults,
        plan: &source.plan,
        calls: &source.calls,
    });
    assert_eq!(
        out.len(),
        2,
        "one claim calling two successors credits neither: {out:?}"
    );
    assert!(out
        .iter()
        .all(|finding| finding.contains("no other state-producing operation")));

    // The exact plan must also target the contract-owned claim, not a matching implementation claim.
    source.plan[0].name = "impl_own".into();
    let only_step = ["step".to_string()].into_iter().collect();
    let out = judge(&Facts {
        build: &source.build,
        successors: &only_step,
        natural_pairs: &only_step,
        ineligible_natural_pairs: &source.ineligible,
        last_field: Some("U8"),
        unclassified: &[],
        owned: &owned(),
        faults: &source.faults,
        plan: &source.plan,
        calls: &source.calls,
    });
    assert!(out
        .iter()
        .any(|finding| finding.contains("no `exhaustive/<claim> tuple1-field-flip-last`")));
}

fn op(name: &str, returns_state: bool, state_params: usize, inout_state: bool) -> OpFact {
    OpFact {
        name: name.into(),
        returns_state,
        state_params,
        inout_state,
        exact_natural_pair: false,
        natural_pair_fault_eligible: false,
    }
}

#[test]
fn successors_are_the_state_to_state_operations_of_the_document() {
    let ops = [
        op("init", true, 0, false),     // no state argument
        op("ins", true, 1, false),      // the state-to-state shape
        op("ins_out", false, 1, false), // a projection
        op("pair", true, 2, false),
        op("opt", true, 1, false), // `Option<Impl>` mentions Impl too: a state
        op("mutate", false, 1, true), // an `inout Impl`: mutated in place
        op("cfg", false, 0, false),
    ];
    let s: Vec<String> = successor_ops(&ops).into_iter().collect();
    assert_eq!(s, ["ins", "mutate", "opt", "pair"]);
}

fn judged_with<'a>(
    unclassified: &'a [String],
    owned: &'a BTreeSet<String>,
    f: impl FnOnce(&mut Facts<'a>),
) -> Vec<String> {
    let (b, s, fa, p, c) = good_facts();
    let (b, s, fa, p, c) = (
        &*Box::leak(Box::new(b)),
        &*Box::leak(Box::new(s)),
        &*Box::leak(Box::new(fa)),
        &*Box::leak(Box::new(p)),
        &*Box::leak(Box::new(c)),
    );
    let mut facts = Facts {
        build: b,
        successors: s,
        natural_pairs: no_natural_pairs(),
        ineligible_natural_pairs: no_ineligible_natural_pairs(),
        last_field: Some("U8"),
        unclassified,
        owned,
        faults: fa,
        plan: p,
        calls: c,
    };
    f(&mut facts);
    judge(&facts)
}

fn judged(f: impl FnOnce(&mut Facts<'_>)) -> Vec<String> {
    let o: &'static BTreeSet<String> = Box::leak(Box::new(owned()));
    judged_with(&[], o, f)
}

#[test]
fn an_oracle_that_is_not_a_number_is_refused() {
    // F2: `field-flip-last` flips a numeric field, so a Bool, Bytes, alias or composite oracle fails.
    for t in ["Bool", "Bytes", "Mine", ""] {
        let out = judged(|f| f.last_field = Some(t));
        assert_eq!(out.len(), 1, "{t}: {out:?}");
        assert!(out[0].contains("cannot flip"), "{out:?}");
    }
    assert_eq!(judged(|f| f.last_field = None).len(), 1);
    for t in ["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "Nat"] {
        assert!(judged(|f| f.last_field = Some(t)).is_empty(), "{t}");
    }
}

#[test]
fn the_numeric_predicate_is_the_generators_table() {
    // The generator's `is_numeric` accepts the checker's fixed-width types (`FixedTy`, which
    // `is_numeric_type` consults itself) and `Nat`.  This pins every fixed-width name accepted,
    // and the non-numeric names of the language refused.
    use coding_adventures_warrant_grammar::fixed::FixedTy;
    for t in FixedTy::ALL {
        assert!(is_numeric_type(t.name()), "{}", t.name());
    }
    for t in ["Bool", "Bytes", "Int", "Option", "List", "Impl", "u8"] {
        assert!(!is_numeric_type(t), "{t}");
    }
}

#[test]
fn a_binding_that_is_no_op_of_the_document_fails_closed() {
    let o = owned();
    assert!(judged_with(&[], &o, |_| {}).is_empty());
    let u = ["ghost".to_string()];
    let out = judged_with(&u, &o, |_| {});
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].contains("no `op` of the generated document"),
        "{out:?}"
    );
}

#[test]
fn a_plan_entry_on_a_claim_the_contract_does_not_own_does_not_count() {
    // F3: `c1` is the implementation's own here (the contract owns nothing).
    let none = BTreeSet::new();
    let out = judged_with(&[], &none, |_| {});
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].contains("claim of the contract's `any` tier"),
        "{out:?}"
    );
}

#[test]
fn unreadable_bindings_and_documents_are_refusals_with_a_message() {
    let doc = "warrant t v1\n  record M(a: Bool)\n  record Impl(x: U8)\n  op ins(s: Impl, t: U8) -> Impl\n  op shadow(s: Impl) -> U8\n  labels ins:\n    s public\n    t public\n  labels shadow:\n    s public\n  model build(m: M) -> Impl = (Impl(if m.a then 1u8 else 0u8))\n".to_string();
    let bad = load("not a bindings file\n", doc.clone()).expect("a verdict");
    assert!(bad.unwrap_err().starts_with("evidence.bindings:"));
    let good_bindings = "package p\nrevision 0.1.0\nspec code/specs/p.warrant\noutput code/packages/rust/p/tests/generated/warrant_evidence.rs\nseed 0x1\nproperty_cases 4096\nfuzz_iterations 5000\nnegctl_fuzz_iterations 1000\nexhaustive_budget 400000\nop f export=vos_ghost_f args=u8 ret=u8 faults=field-zero\nop ins export=vos_ghost_ins faults=field-zero\n";
    let bad_doc = load(
        good_bindings,
        "warrant t v1\n  claim c:\n    forall v: Bool. zz(v)\n".to_string(),
    )
    .expect("a verdict");
    assert!(bad_doc.unwrap_err().starts_with("the document:"));
    let d = load(good_bindings, doc).expect("a verdict").expect("loads");
    assert_eq!(
        d.build,
        BuildShape::Constructor {
            in_cone: vec![true]
        }
    );
    // `ins` is a successor although its binding spells neither `args=` nor `ret=` (F1); `f` is
    // bound but is no `op` of the document.
    assert_eq!(d.successors.into_iter().collect::<Vec<_>>(), ["ins"]);
    assert_eq!(d.unclassified, ["f"]);
    assert_eq!(d.last_field.as_deref(), Some("U8"));
}

#[test]
fn a_document_with_no_state_to_state_operation_fails() {
    let none = BTreeSet::new();
    let o = owned();
    let out = {
        let (b, _, fa, p, c) = good_facts();
        judge(&Facts {
            build: &b,
            successors: &none,
            natural_pairs: no_natural_pairs(),
            ineligible_natural_pairs: no_ineligible_natural_pairs(),
            last_field: Some("U8"),
            unclassified: &[],
            owned: &o,
            faults: &fa,
            plan: &p,
            calls: &c,
        })
    };
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].contains("no `op` of the document returns `Impl` from an `Impl` argument"));
}
