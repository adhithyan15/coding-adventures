//! The review of slice 2: the citation closure binds the environment; a failing job never
//! panics `gen`; duplicate row ids; the module check; row consistency; collapse; conjunct
//! citations.

mod common;
use common::*;
use hnl_builder::NetlistBuilder;
use hw_proof::labels::{label_bmc, LABEL_INDUCTION};
use hw_proof::receipt::Method;
use hw_proof::{
    closure, rungs, BvDomain, Claim, Code, Job, Limits, Row, Rung, Spec, SpecIo, SpecOut,
};

// ----------------------------------------------------------------- HIGH-1 --

/// `x' = rst ? 0 : in` (and `out = x`): right only while `x = 0` (the design is `x | in`).
struct LatchSpec;
impl Spec for LatchSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let zero = d.constant(1, 0);
        let next = d.mux(&io.inputs[1], &zero, &io.inputs[2]);
        SpecOut {
            outputs: vec![io.state.clone()],
            next: Some(next),
        }
    }
}

const L_INV: &str = "gate/l/inv";
const L_RST: &str = "gate/l/reset";
const L_STEP: &str = "gate/l/step";
const L_ENV: &str = "gate/l/env";

struct LatchWorld {
    net: hnl_flat::FlatNetlist,
    rst: RstInput,
    x_low: StateLow,
    in_low: InputLow,
}

fn latch_world() -> LatchWorld {
    LatchWorld {
        net: latch(),
        rst: RstInput,
        x_low: StateLow(0),
        in_low: InputLow(2),
    }
}

fn latch_jobs<'a>(
    w: &'a LatchWorld,
    reset_env: bool,
    inv_env: bool,
    step_env: bool,
) -> Vec<Job<'a>> {
    let mut reset = Claim::reset(L_RST, "reset", &w.rst, &[false]);
    if reset_env {
        reset = reset.with_env(L_ENV, &w.in_low);
    }
    let mut inv = Claim::invariant(L_INV, "inv", &w.rst).with_predicate(&w.x_low);
    if inv_env {
        inv = inv.with_env(L_ENV, &w.in_low);
    }
    let mut step = Claim::step(L_STEP, "step", &LatchSpec)
        .with_inv(L_INV, L_RST, &w.x_low)
        .with_rst(&w.rst);
    if step_env {
        step = step.with_env(L_ENV, &w.in_low);
    }
    [reset, inv.into(), step]
        .into_iter()
        .map(|claim| Job { claim, net: &w.net })
        .collect()
}

#[test]
fn a_step_claim_without_the_environment_of_its_invariant_is_refused() {
    let w = latch_world();
    // The invariant `!x` holds only under `Env = !in`; the step claim (spec wrong whenever
    // x = 1) states no environment, so it would inherit a premise it never assumed.
    let jobs = latch_jobs(&w, false, true, false);
    let e = gen("l", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("env digest"), "{e}");
    // The reset claim's environment is compared too, in both directions.
    for (r, i, s) in [(true, true, false), (false, true, true)] {
        let jobs = latch_jobs(&w, r, i, s);
        let e = gen("l", &Limits::default(), &jobs).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{r} {i} {s}: {e}");
    }
    // `closure` names the refused claim and emits nothing that rests on it.
    let c = closure("l", &Limits::default(), &latch_jobs(&w, false, true, false)).unwrap();
    assert!(c.refused.iter().any(|r| r.claim == L_STEP));
    assert!(c.emitted.iter().all(|r| !r.id.starts_with(L_STEP)));
    // Everyone under the same environment: the citation closes.
    let jobs = latch_jobs(&w, true, true, true);
    let g = gen("l", &Limits::default(), &jobs).unwrap();
    assert!(g
        .rows
        .iter()
        .any(|r| r.id.starts_with(L_STEP) && r.env.is_some()));
}

// ----------------------------------------------------------------- MEDIUM-2 --

#[test]
fn a_failing_job_between_a_citing_job_and_its_cited_job_does_not_panic_gen() {
    let net = counter();
    let (rst, p, spec) = (RstInput, NotThree, CounterSpec);
    let jobs = || {
        vec![
            Job {
                claim: Claim::step("gate/c/counter", "step", &spec)
                    .with_inv("gate/c/inv", "gate/c/reset", &p)
                    .with_rst(&rst),
                net: &net,
            },
            // The reset value is wrong: HW03.
            Job {
                claim: Claim::reset("gate/c/reset", "reset", &rst, &[true, true]),
                net: &net,
            },
            Job {
                claim: Claim::invariant("gate/c/inv", "inv", &rst)
                    .with_predicate(&p)
                    .into(),
                net: &net,
            },
        ]
    };
    let e = gen("c", &Limits::default(), &jobs()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    let e = check("c", &Limits::default(), &jobs(), "").unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    let c = closure("c", &Limits::default(), &jobs()).unwrap();
    assert_eq!(c.refused.len(), 2, "the reset and the citing step");
}

// -------------------------------------------------------- MEDIUM-3 / LOW-4 --

fn with_dead_cell() -> hnl_flat::FlatNetlist {
    let mut b = NetlistBuilder::new("mod3");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q0 = b.wire("q0");
    let q1 = b.wire("q1");
    let d0 = b.nor(q1, q0);
    let d1 = b.buf(q0);
    let _unused = b.not(q1);
    b.dff_r_into(d0, clk, rst, q0);
    b.dff_r_into(d1, clk, rst, q1);
    b.output_bus("q", &vec![q0, q1]);
    flat(b.finish().expect("builds"))
}

#[test]
fn equal_predicate_digests_on_a_different_module_are_refused() {
    let (a, b) = (counter(), with_dead_cell());
    let (rst, p, spec) = (RstInput, NotThree, CounterSpec);
    let jobs = vec![
        Job {
            claim: Claim::reset("gate/c/reset", "reset", &rst, &[false, false]),
            net: &a,
        },
        Job {
            claim: Claim::invariant("gate/c/inv", "inv", &rst)
                .with_predicate(&p)
                .into(),
            net: &a,
        },
        Job {
            claim: Claim::step("gate/c/counter", "step", &spec)
                .with_inv("gate/c/inv", "gate/c/reset", &p)
                .with_rst(&rst),
            net: &b,
        },
    ];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("different module"), "{e}");
    // The same jobs all on one module close.
    let mut ok = jobs;
    ok[0].net = &b;
    ok[1].net = &b;
    gen("c", &Limits::default(), &ok).unwrap();
}

#[test]
fn a_bmc_claim_named_like_a_row_of_another_claim_is_a_duplicate_row_id() {
    let net = counter();
    let (rst, p) = (RstInput, NotThree);
    let jobs = vec![
        Job {
            claim: Claim::invariant("gate/c/inv", "inv", &rst)
                .with_predicate(&p)
                .into(),
            net: &net,
        },
        Job {
            claim: Claim::bmc("gate/c/inv/base", "bmc", &rst, 2)
                .with_predicate(&p)
                .into(),
            net: &net,
        },
    ];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("duplicate row id"), "{e}");
    // A list error, not a refusal of one of the two jobs: which of them "keeps" the id would
    // depend on the job order, and a claim that cites the loser would rest on rows that are
    // not in the receipt (tests/closure.rs has the finding and every permutation of it).
    let c = closure("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(c.code(), Some(Code::Hw10), "{c}");
    assert_eq!(c.to_string(), e.to_string());
}

#[test]
fn a_bmc_or_invariant_claim_is_not_a_reset_or_an_invariant_citation_target() {
    let net = counter();
    let (rst, p, spec) = (RstInput, NotThree, CounterSpec);
    let reset = || Job {
        claim: Claim::reset("gate/c/reset", "reset", &rst, &[false, false]),
        net: &net,
    };
    let inv = || Job {
        claim: Claim::invariant("gate/c/inv", "inv", &rst)
            .with_predicate(&p)
            .into(),
        net: &net,
    };
    let bmc = || Job {
        claim: Claim::bmc("gate/c/bmc", "bmc", &rst, 3)
            .with_predicate(&p)
            .into(),
        net: &net,
    };
    let step = |i: &str, r: &str| Job {
        claim: Claim::step("gate/c/counter", "step", &spec)
            .with_inv(i, r, &p)
            .with_rst(&rst),
        net: &net,
    };
    // A bmc claim cited as the invariant.
    let e = gen(
        "c",
        &Limits::default(),
        &[reset(), bmc(), step("gate/c/bmc", "gate/c/reset")],
    )
    .unwrap_err();
    assert!(e.to_string().contains("not a claim of that kind"), "{e}");
    // An invariant cited as the reset claim.
    let e = gen(
        "c",
        &Limits::default(),
        &[inv(), step("gate/c/inv", "gate/c/inv")],
    )
    .unwrap_err();
    assert!(e.to_string().contains("not a claim of that kind"), "{e}");
    // The step claim cannot cite itself.
    let e = gen(
        "c",
        &Limits::default(),
        &[reset(), inv(), step("gate/c/counter", "gate/c/reset")],
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

#[test]
fn the_collapse_field_of_a_transition_row_is_what_the_obligation_did() {
    use hw_proof::labels::CollapseReason::{ConstantFold, PropagationOnly};
    use hw_proof::receipt::Collapsed::{No, Reason};
    let (rst, p) = (RstInput, NotThree);
    let net = counter();
    let rows = |claim: &Claim<'_>, net: &hnl_flat::FlatNetlist| {
        prove(claim, net, &Limits::default())
            .unwrap()
            .rows
            .iter()
            .map(|r| r.collapsed)
            .collect::<Vec<_>>()
    };
    // Propagation alone refutes the reset, the invariant and a short bmc of the counter.
    let c = Claim::reset("gate/c/reset", "r", &rst, &[false, false]);
    assert_eq!(rows(&c, &net), [Reason(PropagationOnly)]);
    let c = Claim::invariant("gate/c/inv", "i", &rst).with_predicate(&p);
    assert_eq!(rows(&c, &net), [Reason(PropagationOnly); 2]);
    let c = Claim::bmc("gate/c/bmc", "b", &rst, 3).with_predicate(&p);
    assert_eq!(rows(&c, &net), [Reason(PropagationOnly)]);
    // A deeper unrolling needs real search: not collapsed, and the row says so.
    let c = Claim::bmc("gate/c/bmc", "b", &rst, 5).with_predicate(&p);
    assert_eq!(rows(&c, &net), [No]);
    // A property the next-state logic folds to a constant.
    let c = Claim::bmc("gate/c/bmc", "b", &rst, 4).with_predicate(&p);
    assert_eq!(rows(&c, &shift_zero()), [Reason(ConstantFold)]);
}

#[test]
fn a_step_claim_cites_a_multi_conjunct_invariant_by_the_digest_of_the_set() {
    let net = counter();
    let (rst, a, b, spec) = (RstInput, NotThree, NotThreeMux, CounterSpec);
    let inv = |first_a: bool| {
        let c = Claim::invariant("gate/c/inv", "inv", &rst);
        if first_a {
            c.with_conjunct("a", &a).with_conjunct("b", &b)
        } else {
            c.with_conjunct("b", &b).with_conjunct("a", &a)
        }
    };
    let step = |first_a: bool, both: bool| {
        let c = Claim::step("gate/c/counter", "step", &spec).with_rst(&rst);
        let c = if first_a {
            c.with_inv("gate/c/inv", "gate/c/reset", &a)
        } else {
            c.with_inv("gate/c/inv", "gate/c/reset", &b)
        };
        if both {
            if first_a {
                c.with_inv_conjunct(&b)
            } else {
                c.with_inv_conjunct(&a)
            }
        } else {
            c
        }
    };
    let jobs = |inv_first_a: bool, step_first_a: bool, both: bool| {
        vec![
            Job {
                claim: Claim::reset("gate/c/reset", "reset", &rst, &[false, false]),
                net: &net,
            },
            Job {
                claim: inv(inv_first_a).into(),
                net: &net,
            },
            Job {
                claim: step(step_first_a, both),
                net: &net,
            },
        ]
    };
    // The digest of the set does not depend on the order of the conjuncts, on either side.
    for (i, s) in [(true, true), (true, false), (false, true), (false, false)] {
        let g = gen("c", &Limits::default(), &jobs(i, s, true))
            .unwrap_or_else(|e| panic!("{i} {s}: {e}"));
        assert!(g.rows.iter().any(|r| r.id.starts_with("gate/c/counter")));
    }
    // A subset of the cited set names a different predicate.
    let e = gen("c", &Limits::default(), &jobs(true, true, false)).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("inv digest"), "{e}");
    // `prove` conjoins every conjunct: a weak first conjunct alone is not enough for the
    // specification, the whole set is.
    let weak = Const(true);
    let weak_only = Claim::step("gate/c/counter", "s", &spec).with_inv("i", "r", &weak);
    assert_eq!(
        prove(&weak_only, &net, &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw03)
    );
    let both = Claim::step("gate/c/counter", "s", &spec)
        .with_inv("i", "r", &weak)
        .with_inv_conjunct(&a);
    prove(&both, &net, &Limits::default()).unwrap();
}

// -------------------------------------------------------------------- LOW-5 --

fn real_rows() -> (Row, Row, Row, Row, Vec<Row>) {
    let net = counter();
    let (rst, p, spec) = (RstInput, NotThree, CounterSpec);
    let jobs = vec![
        Job {
            claim: Claim::reset("gate/c/reset", "reset", &rst, &[false, false]),
            net: &net,
        },
        Job {
            claim: Claim::invariant("gate/c/inv", "inv", &rst)
                .with_predicate(&p)
                .into(),
            net: &net,
        },
        Job {
            claim: Claim::bmc("gate/c/bmc", "bmc", &rst, 3)
                .with_predicate(&p)
                .into(),
            net: &net,
        },
        Job {
            claim: Claim::step("gate/c/counter", "step", &spec)
                .with_inv("gate/c/inv", "gate/c/reset", &p)
                .with_rst(&rst),
            net: &net,
        },
    ];
    let g = gen("c", &Limits::default(), &jobs).unwrap();
    let find = |id: &str| g.rows.iter().find(|r| r.id == id).unwrap().clone();
    (
        find("gate/c/reset"),
        find("gate/c/inv/base"),
        find("gate/c/bmc"),
        find("gate/c/counter/miter"),
        g.rows,
    )
}

#[test]
fn impossible_combinations_of_row_fields_are_not_rendered() {
    let (reset, base, bmc, step, _) = real_rows();
    for r in [&reset, &base, &bmc, &step] {
        assert!(r.render().is_ok(), "{}", r.id);
    }
    type Forge = (&'static str, Row, fn(&mut Row));
    let forge: Vec<Forge> = vec![
        ("no kind with the induction label", step.clone(), |r| {
            r.kind = None;
            r.inv = None;
            r.reset = None;
            r.cites.clear();
            r.label = LABEL_INDUCTION.to_string();
        }),
        ("reset with induction", reset.clone(), |r| {
            r.method = Method::Induction;
        }),
        ("reset with a k", reset.clone(), |r| r.k = Some(1)),
        ("invariant with no k", base.clone(), |r| r.k = None),
        ("invariant with k 2", base.clone(), |r| r.k = Some(2)),
        ("invariant as sat-drat", base.clone(), |r| {
            r.method = Method::SatDrat;
        }),
        ("bmc with no k", bmc.clone(), |r| r.k = None),
        ("bmc with a k that is not its bound", bmc.clone(), |r| {
            r.k = Some(9);
        }),
        ("bmc as induction", bmc.clone(), |r| {
            r.method = Method::Induction;
        }),
        ("step-equiv cites without inv or reset", step.clone(), |r| {
            r.inv = None;
            r.reset = None;
        }),
        (
            "step-equiv with a citation and no cites",
            step.clone(),
            |r| {
                r.cites.clear();
            },
        ),
        ("step-equiv with only an inv", step.clone(), |r| {
            r.reset = None
        }),
        ("step-equiv as induction", step.clone(), |r| {
            r.method = Method::Induction;
        }),
        ("step-equiv kind that cites nothing", step.clone(), |r| {
            r.inv = None;
            r.reset = None;
            r.cites.clear();
        }),
        ("a reset row that cites", reset.clone(), |r| {
            r.inv = Some("gate/c/inv".into());
            r.reset = Some("gate/c/reset".into());
            r.cites = vec!["gate/c/inv/base".into()];
        }),
        ("the induction label on a reset row", reset.clone(), |r| {
            r.label = LABEL_INDUCTION.to_string();
        }),
        ("a kind-less row that cites", step.clone(), |r| {
            r.kind = None
        }),
        ("an induction method with no kind", base.clone(), |r| {
            r.kind = None;
        }),
        ("a step-equiv with a reset and no inv", step.clone(), |r| {
            r.inv = None;
        }),
        ("an invariant row that cites", base.clone(), |r| {
            r.inv = Some("gate/c/inv".into());
            r.reset = Some("gate/c/reset".into());
            r.cites = vec!["gate/c/inv/base".into()];
        }),
        ("a bmc row that cites", bmc.clone(), |r| {
            r.inv = Some("gate/c/inv".into());
            r.reset = Some("gate/c/reset".into());
            r.cites = vec!["gate/c/inv/base".into()];
        }),
        ("a bmc row with no bound at all", bmc.clone(), |r| {
            r.k = None;
            r.bounded = None;
        }),
        ("a step-equiv row with a k", step.clone(), |r| r.k = Some(1)),
    ];
    for (what, row, f) in forge {
        let mut r = row;
        f(&mut r);
        let e = r.render().unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{what}: {e}");
    }
}

#[test]
fn the_forged_bmc_label_guards_fire_on_rows_with_known_labels() {
    let (reset, _, bmc, _, _) = real_rows();
    // A bmc label on a reset row, and a bmc kind with a block label: each message names its
    // own guard.
    let mut r = reset.clone();
    r.label = label_bmc(3);
    let e = r.render().unwrap_err();
    assert!(e.to_string().contains("bmc label needs a bmc row"), "{e}");
    let mut r = bmc.clone();
    r.bounded = Some(4);
    let e = r.render().unwrap_err();
    assert!(e.to_string().contains("bmc label needs a bmc row"), "{e}");
    let mut r = bmc.clone();
    r.label = reset.label.clone();
    let e = r.render().unwrap_err();
    assert!(e.to_string().contains("must carry the bmc(N) label"), "{e}");
    // A bound with no kind.
    let mut r = reset.clone();
    r.kind = None;
    r.bounded = Some(2);
    let e = r.render().unwrap_err();
    assert!(e.to_string().contains("needs a kind"), "{e}");
    // A kind-less row that cites.
    let (_, _, _, step, _) = real_rows();
    let mut r = step;
    r.kind = None;
    r.bounded = None;
    assert!(r.render().is_err());
}

#[test]
fn rungs_distrust_a_self_cite_or_a_cite_of_the_wrong_kind() {
    let (_, _, _, step, rows) = real_rows();
    let at = |rows: &[Row], id: &str| rows.iter().position(|r| r.id == id).unwrap();
    let base = rungs(&rows);
    assert_eq!(base[at(&rows, "gate/c/counter/miter")], Rung::Checked);
    let k = at(&rows, "gate/c/counter/miter");
    // A row that cites itself.
    let mut rs = rows.clone();
    rs[k].cites.push(step.id.clone());
    assert_eq!(rungs(&rs)[k], Rung::Tested);
    // A row that cites a bmc row, or a row of no kind, or a row that does not exist.
    for target in ["gate/c/bmc", "gate/c/counter/exhaustive", "gate/c/nowhere"] {
        let mut rs = rows.clone();
        rs[k].cites.push(target.to_string());
        assert_eq!(rungs(&rs)[k], Rung::Tested, "{target}");
    }
    // Many rows: the work is not quadratic in the number of rows times the fixpoint rounds.
    let mut many = Vec::new();
    for n in 0..2000 {
        let mut r = rows[k].clone();
        r.id = format!("gate/c/many{n}");
        many.push(r);
    }
    many.extend(rows.iter().cloned());
    let rs = rungs(&many);
    assert_eq!(rs.len(), many.len());
}

#[test]
fn a_row_whose_control_was_the_whole_reset_network_says_so() {
    use hw_proof::receipt::ControlKind;
    let (rst, p) = (RstInput, NotThree);
    let net = counter();
    // `!(q1 & q0)` after reset holds even if one flop resets to the wrong value: only the whole
    // network sabotaged moves the base row.
    let r = prove(
        &Claim::invariant("gate/c/inv", "inv", &rst).with_predicate(&p),
        &net,
        &Limits::default(),
    )
    .unwrap();
    let base = r.rows.iter().find(|x| x.id.ends_with("/base")).unwrap();
    let step = r.rows.iter().find(|x| x.id.ends_with("/step")).unwrap();
    assert_eq!(base.control, ControlKind::SatResetNetwork);
    assert_eq!(step.control, ControlKind::Sat);
    assert!(base
        .render()
        .unwrap()
        .contains(" control sat-reset-network "));
    // It belongs to a reset, base or bmc row only.
    let mut forged = step.clone();
    forged.control = ControlKind::SatResetNetwork;
    assert_eq!(forged.render().unwrap_err().code(), Some(Code::Hw10));
}

#[test]
fn bmc_label_bounds_are_read_back_only_from_the_canonical_text() {
    use hw_proof::labels::bmc_label_bound;
    assert_eq!(bmc_label_bound(&label_bmc(3)), Some(3));
    // N = 0 is not a bound, and a leading zero is not the canonical spelling.
    assert_eq!(bmc_label_bound(&label_bmc(0)), None);
    assert_eq!(
        bmc_label_bound(&label_bmc(3).replace("to 3 ", "to 03 ")),
        None
    );
}

#[test]
fn a_conjunct_added_to_a_claim_that_states_no_invariant_is_ignored() {
    // `with_inv_conjunct` extends an invariant a claim is stated under; with none stated it
    // must not invent one (the claim then still cites nothing and is checked as a plain step).
    let w = latch_world();
    let jobs = vec![Job {
        claim: Claim::step(L_STEP, "step", &LatchSpec)
            .with_rst(&w.rst)
            .with_inv_conjunct(&w.x_low),
        net: &w.net,
    }];
    let c = closure("l", &Limits::default(), &jobs).unwrap();
    assert!(c
        .emitted
        .iter()
        .all(|r| r.inv.is_none() && r.cites.is_empty()));
}

/// `prove` and `obligation_cnf` bound the invariant conjuncts of a block claim themselves
/// (`max_conjuncts`), not only `gen`'s job-list check: one conjunct over the limit is `HW01`
/// before any miter is built, and the claim at the limit is proved.
#[test]
fn prove_refuses_a_block_claim_over_the_conjunct_limit() {
    let net = counter();
    let (rst, a, b, spec) = (RstInput, NotThree, NotThreeMux, CounterSpec);
    let two = || {
        Claim::step("gate/c/counter", "step", &spec)
            .with_rst(&rst)
            .with_inv("gate/c/inv", "gate/c/reset", &a)
            .with_inv_conjunct(&b)
    };
    let one = Limits {
        max_conjuncts: 1,
        ..Limits::default()
    };
    let e = hw_proof::prove(&two(), &net, &one).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(
        e.to_string()
            .contains("2 invariant conjuncts, over the limit 1"),
        "{e}"
    );
    let e = hw_proof::obligation_cnf(&two(), &net, &one).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    // At the limit: proved.
    let two_ok = Limits {
        max_conjuncts: 2,
        ..Limits::default()
    };
    assert!(hw_proof::prove(&two(), &net, &two_ok).is_ok());
}
