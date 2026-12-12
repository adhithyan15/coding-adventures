//! Citation closure (VER18 8.8): a step claim stated under `Inv` is emitted only if every row
//! of the cited invariant and of its reset claim is emitted in the same run, with equal `inv`
//! and `rst` digests.

mod common;
use common::*;
use hw_proof::{closure, rungs, Claim, Code, Job, Limits, Row, Rung};

const INV: &str = "gate/c/inv";
const RESET: &str = "gate/c/reset";
const STEP: &str = "gate/c/counter";

/// The three jobs of the worked example on the mod-3 counter. `inv_pred` is the predicate the
/// step claim is stated under; the cited invariant claim proves `NotThree`.
struct Fixture {
    net: hnl_flat::FlatNetlist,
    rst: RstInput,
    not_three: NotThree,
    spec: CounterSpec,
}

fn fixture() -> Fixture {
    Fixture {
        net: counter(),
        rst: RstInput,
        not_three: NotThree,
        spec: CounterSpec,
    }
}

fn reset_job<'a>(f: &'a Fixture, init: &[bool]) -> Job<'a> {
    Job {
        claim: Claim::reset(RESET, "reset spec", &f.rst, init),
        net: &f.net,
    }
}

fn inv_job<'a>(f: &'a Fixture) -> Job<'a> {
    Job {
        claim: Claim::invariant(INV, "inv spec", &f.rst)
            .with_predicate(&f.not_three)
            .into(),
        net: &f.net,
    }
}

fn step_job<'a, P: hw_proof::Pred, R: hw_proof::Pred>(
    f: &'a Fixture,
    inv: &'a P,
    rst: &'a R,
) -> Job<'a> {
    Job {
        claim: Claim::step(STEP, "counter spec", &f.spec)
            .with_inv(INV, RESET, inv)
            .with_rst(rst),
        net: &f.net,
    }
}

fn all_three(f: &Fixture) -> Vec<Job<'_>> {
    vec![
        reset_job(f, &[false, false]),
        inv_job(f),
        step_job(f, &f.not_three, &f.rst),
    ]
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn a_step_claim_under_inv_is_emitted_with_its_closure_and_ranks_checked() {
    let f = fixture();
    let g = gen("c", &Limits::default(), &all_three(&f)).unwrap();
    assert_eq!(
        ids(&g.rows),
        [
            RESET,
            "gate/c/inv/base",
            "gate/c/inv/step",
            "gate/c/counter/miter",
            "gate/c/counter/exhaustive"
        ]
    );
    let step_rows: Vec<&Row> = g.rows.iter().filter(|r| r.id.starts_with(STEP)).collect();
    assert!(!step_rows.is_empty());
    for r in &step_rows {
        assert_eq!(r.inv.as_deref(), Some(INV));
        assert_eq!(r.reset.as_deref(), Some(RESET));
        // The cited rows: every conjunct row of the invariant, and the reset row.
        assert_eq!(r.cites, ["gate/c/inv/base", "gate/c/inv/step", RESET]);
    }
    // The line carries the additive fields; check regenerates it byte for byte.
    assert!(g.text.contains(
        " kind step-equiv bounded - cites gate/c/inv/base,gate/c/inv/step,gate/c/reset\n"
    ));
    check("c", &Limits::default(), &all_three(&f), &g.text).unwrap();
    // Ranked through the closure: the miter row is `checked` (it was `tested` read alone).
    let rr = rungs(&g.rows);
    for (row, rung) in g.rows.iter().zip(&rr) {
        if row.id == "gate/c/counter/miter" {
            assert_eq!(*rung, Rung::Checked);
            assert_eq!(
                hw_proof::rung_of(row),
                Rung::Tested,
                "read alone it is tested"
            );
        }
        if row.id == "gate/c/counter/exhaustive" {
            assert_eq!(*rung, Rung::Tested, "a restricted enumeration");
        }
    }
    // Job order does not matter: the cited claims may come later in the list.
    let mut jobs = all_three(&f);
    jobs.reverse();
    let reordered = gen("c", &Limits::default(), &jobs).unwrap();
    assert_eq!(reordered.rows.len(), g.rows.len());
}

#[test]
fn a_drifted_receipt_is_hw09() {
    let f = fixture();
    let g = gen("c", &Limits::default(), &all_three(&f)).unwrap();
    let drift = g
        .text
        .replacen("cites gate/c/inv/base", "cites gate/c/inv/bas3", 1);
    let e = check("c", &Limits::default(), &all_three(&f), &drift).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw09), "{e}");
}

#[test]
fn a_missing_cited_claim_emits_no_row_for_the_citing_claim() {
    let f = fixture();
    // No invariant claim in the job list.
    let jobs = || {
        vec![
            reset_job(&f, &[false, false]),
            step_job(&f, &f.not_three, &f.rst),
        ]
    };
    let e = gen("c", &Limits::default(), &jobs()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("not in the job list"), "{e}");
    let c = closure("c", &Limits::default(), &jobs()).unwrap();
    assert_eq!(ids(&c.emitted), [RESET]);
    assert_eq!(c.refused.len(), 1);
    assert_eq!(c.refused[0].claim, STEP);
    // No reset claim in the job list.
    let jobs = vec![inv_job(&f), step_job(&f, &f.not_three, &f.rst)];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert!(e.to_string().contains("reset claim"), "{e}");
}

#[test]
fn a_failed_cited_row_emits_nothing_that_rests_on_it() {
    let f = fixture();
    // The reset claim is false (init says 1, reset gives 0): it fails with HW03.
    let jobs = vec![
        reset_job(&f, &[true, false]),
        inv_job(&f),
        step_job(&f, &f.not_three, &f.rst),
    ];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(
        e.code(),
        Some(Code::Hw03),
        "the cited claim's own failure comes first: {e}"
    );
    let c = closure("c", &Limits::default(), &jobs).unwrap();
    // The invariant passed and is emitted; the reset and the citing claim are absent.
    assert_eq!(ids(&c.emitted), ["gate/c/inv/base", "gate/c/inv/step"]);
    let refused: Vec<(&str, Option<Code>)> = c
        .refused
        .iter()
        .map(|r| (r.claim.as_str(), r.failure.code()))
        .collect();
    assert_eq!(
        refused,
        [(RESET, Some(Code::Hw03)), (STEP, Some(Code::Hw10))]
    );
    let why = c.refused[1].failure.to_string();
    assert!(why.contains("did not pass (HW03)"), "{why}");
}

#[test]
fn a_failed_invariant_leaves_the_citing_claim_absent() {
    // The invariant claim proves `!(q == 1)` (false), the step claim cites it.
    let f = fixture();
    let wrong = NotOne;
    let jobs = vec![
        reset_job(&f, &[false, false]),
        Job {
            claim: Claim::invariant(INV, "wrong", &f.rst)
                .with_predicate(&wrong)
                .into(),
            net: &f.net,
        },
        step_job(&f, &wrong, &f.rst),
    ];
    let c = closure("c", &Limits::default(), &jobs).unwrap();
    assert_eq!(ids(&c.emitted), [RESET]);
    assert_eq!(c.refused.len(), 2);
}

#[test]
fn a_mismatched_inv_digest_is_hw10() {
    // The step claim is stated under a different (structurally different) predicate than the
    // invariant the job list proves: same function, different structure, different digest.
    let f = fixture();
    let other = NotThreeMux;
    let jobs = vec![
        reset_job(&f, &[false, false]),
        inv_job(&f),
        step_job(&f, &other, &f.rst),
    ];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("inv digest"), "{e}");
    let c = closure("c", &Limits::default(), &jobs).unwrap();
    assert_eq!(c.refused.len(), 1);
    assert_eq!(c.refused[0].claim, STEP);
    assert!(!ids(&c.emitted).iter().any(|i| i.starts_with(STEP)));
}

#[test]
fn a_mismatched_rst_digest_is_hw10() {
    let f = fixture();
    // `Rst' = rst or rst`... a different predicate: the inverted-low form, `!(!rst)`, is the
    // same function but built differently? Use an honestly different one: rst & !hlt-less
    // constant: here `Rst' = rst` read through a mux.
    struct RstMux;
    impl hw_proof::Pred for RstMux {
        fn eval<D: hw_proof::BvDomain>(&self, d: &mut D, io: &hw_proof::SpecIo<D::V>) -> D::V {
            let one = d.constant(1, 1);
            let zero = d.constant(1, 0);
            d.mux(&io.inputs[1], &one, &zero)
        }
    }
    let other = RstMux;
    let jobs = vec![
        reset_job(&f, &[false, false]),
        inv_job(&f),
        step_job(&f, &f.not_three, &other),
    ];
    let c = closure("c", &Limits::default(), &jobs).unwrap();
    // `mux(rst, 1, 0)` folds to `rst` in the AIG, so this is the SAME structure: emitted.
    assert!(ids(&c.emitted).iter().any(|i| i.starts_with(STEP)));
    // A different Rst: active-low reset.
    let low = InputLow(1);
    let jobs = vec![
        reset_job(&f, &[false, false]),
        inv_job(&f),
        step_job(&f, &f.not_three, &low),
    ];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("rst digest"), "{e}");
}

#[test]
fn a_citing_claim_must_state_its_rst_and_cite_real_claims_of_the_right_kind() {
    let f = fixture();
    // No `with_rst`.
    let no_rst = Job {
        claim: Claim::step(STEP, "counter spec", &f.spec).with_inv(INV, RESET, &f.not_three),
        net: &f.net,
    };
    let jobs = vec![reset_job(&f, &[false, false]), inv_job(&f), no_rst];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert!(e.to_string().contains("Rst"), "{e}");
    // A claim cites itself (a cycle of length one): the target is not an invariant claim.
    let selfy = Job {
        claim: Claim::step(STEP, "counter spec", &f.spec)
            .with_inv(STEP, RESET, &f.not_three)
            .with_rst(&f.rst),
        net: &f.net,
    };
    let e = gen(
        "c",
        &Limits::default(),
        &[reset_job(&f, &[false, false]), selfy],
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("not a claim of that kind"), "{e}");
    // The reset claim named as the invariant, and the invariant as the reset.
    let swapped = Job {
        claim: Claim::step(STEP, "counter spec", &f.spec)
            .with_inv(RESET, INV, &f.not_three)
            .with_rst(&f.rst),
        net: &f.net,
    };
    let jobs = vec![reset_job(&f, &[false, false]), inv_job(&f), swapped];
    assert_eq!(
        gen("c", &Limits::default(), &jobs).unwrap_err().code(),
        Some(Code::Hw10)
    );
}

#[test]
fn a_citation_about_another_module_is_hw10() {
    // The invariant and reset claims are proved on the counter; the step claim runs on a
    // different netlist (the sabotaged counter, a different module digest).
    let f = fixture();
    let other = counter_or();
    let jobs = vec![
        reset_job(&f, &[false, false]),
        inv_job(&f),
        Job {
            claim: Claim::step(STEP, "counter spec", &f.spec)
                .with_inv(INV, RESET, &f.not_three)
                .with_rst(&f.rst),
            net: &other,
        },
    ];
    let c = closure("c", &Limits::default(), &jobs).unwrap();
    // The sabotaged counter fails its own step claim before the citation is looked at, or if
    // it passes the citation fails: either way nothing is emitted for it.
    assert!(!ids(&c.emitted).iter().any(|i| i.starts_with(STEP)));
    assert_eq!(c.refused.len(), 1);
}

#[test]
fn duplicate_claim_ids_are_refused() {
    let f = fixture();
    let jobs = vec![
        reset_job(&f, &[false, false]),
        reset_job(&f, &[false, false]),
    ];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("duplicate claim id"), "{e}");
}

#[test]
fn a_citing_row_ranks_no_higher_than_its_weakest_cited_row() {
    let f = fixture();
    let g = gen("c", &Limits::default(), &all_three(&f)).unwrap();
    let mut rows = g.rows.clone();
    let at = |rows: &[Row], id: &str| rows.iter().position(|r| r.id == id).unwrap();
    let (miter, base) = (
        at(&rows, "gate/c/counter/miter"),
        at(&rows, "gate/c/inv/base"),
    );
    assert_eq!(rungs(&rows)[miter], Rung::Checked);
    // The cited base row is only bounded: the citing row follows it down.
    rows[base].bounded = Some(2);
    assert_eq!(rungs(&rows)[miter], Rung::Bounded(2));
    // A cited row that is not in the receipt: tested.
    rows[miter].cites.push("gate/c/nowhere".to_string());
    assert_eq!(rungs(&rows)[miter], Rung::Tested);
    // A citing row with no `cites` was never resolved: tested.
    let mut bare = g.rows.clone();
    let m = at(&bare, "gate/c/counter/miter");
    bare[m].cites.clear();
    assert_eq!(rungs(&bare)[m], Rung::Tested);
    // A fixpoint over a chain: a citing row of a citing row.
    let mut chain = g.rows.clone();
    let (a, b) = (
        at(&chain, "gate/c/counter/miter"),
        at(&chain, "gate/c/counter/exhaustive"),
    );
    chain[b].cites = vec![chain[a].id.clone()];
    let base = at(&chain, "gate/c/inv/base");
    chain[base].bounded = Some(1);
    assert_eq!(rungs(&chain)[b], Rung::Tested);
}

#[test]
fn a_row_that_cites_cannot_be_rendered_without_its_closure() {
    let f = fixture();
    let claim = Claim::step(STEP, "counter spec", &f.spec)
        .with_inv(INV, RESET, &f.not_three)
        .with_rst(&f.rst);
    let r = prove(&claim, &f.net, &Limits::default()).unwrap();
    let e = r.rows[0].render().unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("stated under an invariant"), "{e}");
    // With `cites` it renders (gen is what fills it after resolving).
    let mut row = r.rows[0].clone();
    row.cites = vec!["gate/c/inv/base".to_string()];
    assert!(row.render().is_ok());
}

// ---------------------------------------- the reset row's own Rst (VER18 8.8) --

/// The reset claim proves the reset image under ITS `Rst`. A citing claim states one `Rst`,
/// and the comparison with the invariant's rows does not cover the reset row: it is a
/// comparison of its own.
///
/// ```text
///   invariant   Rst = rst            citing step   Rst = rst
///   reset       Rst = rst & spare    (true: it says the counter clears on fewer clocks)
/// ```
///
/// The invariant's base case needs "after any clock with `rst`, the state is 0"; the reset
/// row only says so for clocks with `rst & spare`. The citation is refused, naming the reset
/// row and the `rst` digest.
#[test]
fn a_reset_claim_under_another_rst_than_its_citers_is_not_a_citable_reset() {
    let net = counter_spare(false);
    let lim = Limits::default();
    let (rst, narrow, p, spec) = (RstInput, RstAndNext, NotThree, CounterSpec);
    let jobs = |reset_narrow: bool, step_narrow: bool| -> Vec<Job<'_>> {
        let reset = if reset_narrow {
            Claim::reset(RESET, "reset spec", &narrow, &[false, false])
        } else {
            Claim::reset(RESET, "reset spec", &rst, &[false, false])
        };
        let step = Claim::step(STEP, "counter spec", &spec).with_inv(INV, RESET, &p);
        let step = if step_narrow {
            step.with_rst(&narrow)
        } else {
            step.with_rst(&rst)
        };
        vec![
            Job {
                claim: reset,
                net: &net,
            },
            Job {
                claim: Claim::invariant(INV, "inv spec", &rst)
                    .with_predicate(&p)
                    .into(),
                net: &net,
            },
            Job {
                claim: step,
                net: &net,
            },
        ]
    };
    // All three under `rst`: closed.
    let g = gen("c", &lim, &jobs(false, false)).unwrap();
    assert_eq!(g.rows.len(), 5);
    // The narrow reset claim is true on its own, and its row has another `rst` digest.
    let c = closure("c", &lim, &jobs(true, false)).unwrap();
    assert!(
        c.reports.iter().all(|r| r.is_some()),
        "every claim passes its own gates"
    );
    assert_eq!(
        ids(&c.emitted),
        [RESET, "gate/c/inv/base", "gate/c/inv/step"]
    );
    let part = |r: &Row, name: &str| -> String {
        let iface = r.iface.clone().unwrap();
        let found = iface
            .split(',')
            .find_map(|p| p.strip_prefix(&format!("{name}=")));
        found.unwrap().to_string()
    };
    assert_ne!(part(&c.emitted[0], "rst"), part(&c.emitted[1], "rst"));
    assert_eq!(part(&c.emitted[1], "rst"), part(&c.emitted[2], "rst"));
    // The citing claim agrees with the invariant rows on everything and is refused for the
    // reset row alone.
    assert_eq!(c.refused.len(), 1);
    assert_eq!(c.refused[0].claim, STEP);
    assert_eq!(c.refused[0].failure.code(), Some(Code::Hw10));
    let why = c.refused[0].failure.to_string();
    assert!(why.contains("the rst digest"), "{why}");
    assert!(why.contains(&format!("the cited row {RESET}'s")), "{why}");
    let e = gen("c", &lim, &jobs(true, false)).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    // The citing claim under the reset claim's Rst instead: now the INVARIANT rows differ.
    let c = closure("c", &lim, &jobs(true, true)).unwrap();
    assert_eq!(c.refused.len(), 1);
    let why = c.refused[0].failure.to_string();
    assert!(why.contains("the rst digest"), "{why}");
    assert!(why.contains("gate/c/inv/"), "{why}");
}

// ------------------------------------------- rungs trusts no hand-built row --

/// `rungs` is handed rows, not jobs: anything a caller built. It runs the audit `gen` runs
/// on its own output, and whatever fails it ranks `tested`.
#[test]
fn rungs_rank_a_citation_that_would_not_pass_the_audit_as_tested() {
    let f = fixture();
    let g = gen("c", &Limits::default(), &all_three(&f)).unwrap();
    let at = |rows: &[Row], id: &str| rows.iter().position(|r| r.id == id).unwrap();
    let miter = at(&g.rows, "gate/c/counter/miter");
    assert_eq!(rungs(&g.rows)[miter], Rung::Checked);
    let tested = |what: &str, edit: &dyn Fn(&mut Vec<Row>)| {
        let mut rows = g.rows.clone();
        edit(&mut rows);
        let k = at(&rows, "gate/c/counter/miter");
        assert_eq!(rungs(&rows)[k], Rung::Tested, "{what}");
    };
    // Cites only the reset row; only the invariant rows; a base without its step.
    tested("only the reset", &|rows| {
        rows[miter].cites = vec![RESET.to_string()];
    });
    tested("only the invariant", &|rows| {
        rows[miter].cites = vec!["gate/c/inv/base".into(), "gate/c/inv/step".into()];
    });
    tested("no step row", &|rows| {
        rows[miter].cites = vec!["gate/c/inv/base".into(), RESET.to_string()];
    });
    tested("no base row", &|rows| {
        rows[miter].cites = vec!["gate/c/inv/step".into(), RESET.to_string()];
    });
    // The cited rows are about another module, or carry another interface.
    tested("another module digest", &|rows| {
        let b = at(rows, "gate/c/inv/base");
        rows[b].module_sha = rows[b]
            .module_sha
            .replace(|c: char| c.is_ascii_digit(), "f");
        assert_ne!(rows[b].module_sha, g.rows[b].module_sha);
    });
    tested("another module name", &|rows| {
        let b = at(rows, RESET);
        rows[b].module = "other".into();
    });
    tested("another interface", &|rows| {
        let b = at(rows, RESET);
        let iface = rows[b].iface.clone().unwrap();
        let (head, digest) = iface.rsplit_once('=').unwrap();
        let flipped: String = digest
            .chars()
            .map(|c| if c == '0' { '1' } else { '0' })
            .collect();
        rows[b].iface = Some(format!("{head}={flipped}"));
    });
    // The `inv` or `reset` field names another claim than the cited rows belong to.
    tested("another inv id", &|rows| {
        rows[miter].inv = Some("gate/c/other".into());
    });
    tested("another reset id", &|rows| {
        rows[miter].reset = Some("gate/c/other".into());
    });
    // The cites out of order, or one twice.
    tested("unsorted", &|rows| rows[miter].cites.reverse());
    tested("twice", &|rows| {
        let first = rows[miter].cites[0].clone();
        rows[miter].cites.insert(0, first);
    });
    // A row whose own fields disagree, citing or not.
    tested("no inv digest", &|rows| {
        let iface = rows[miter].iface.clone().unwrap();
        let kept: Vec<&str> = iface
            .split(',')
            .filter(|p| !p.starts_with("inv="))
            .collect();
        rows[miter].iface = Some(kept.join(","));
    });
    // A row id used twice: neither row, nor a row citing it, is ranked above tested.
    let mut rows = g.rows.clone();
    rows.push(g.rows[at(&g.rows, RESET)].clone());
    let rr = rungs(&rows);
    assert_eq!(rr[at(&rows, RESET)], Rung::Tested);
    assert_eq!(*rr.last().unwrap(), Rung::Tested);
    assert_eq!(rr[miter], Rung::Tested);
    assert_eq!(rr[at(&rows, "gate/c/inv/base")], Rung::Checked);
    // An uncited block row with an invariant digest (the shape of the first finding).
    let mut rows = g.rows.clone();
    rows[miter].inv = None;
    rows[miter].reset = None;
    rows[miter].kind = None;
    rows[miter].cites.clear();
    assert_eq!(rungs(&rows)[miter], Rung::Tested);
}

#[test]
fn rungs_do_linear_work_on_rows_with_enormous_cites_lists() {
    let f = fixture();
    let g = gen("c", &Limits::default(), &all_three(&f)).unwrap();
    let miter = g
        .rows
        .iter()
        .find(|r| r.id == "gate/c/counter/miter")
        .unwrap();
    // 3000 citing rows, each with 3000 cites of each other: nine million cites. A row with
    // more than the receipt's limit of cites fails the audit before its list is walked, so
    // this is a few thousand length checks, not a fixed point over nine million edges.
    let n = 3000;
    let names: Vec<String> = (0..n).map(|k| format!("gate/c/many{k:05}")).collect();
    let mut rows: Vec<Row> = names
        .iter()
        .map(|id| {
            let mut r = miter.clone();
            r.id = id.clone();
            r.cites = names.clone();
            r
        })
        .collect();
    rows.extend(g.rows.iter().cloned());
    let start = std::time::Instant::now();
    let rr = rungs(&rows);
    let took = start.elapsed();
    assert!(rr[..n].iter().all(|r| *r == Rung::Tested));
    assert_eq!(rr[n..], rungs(&g.rows)[..]);
    assert!(took.as_secs() < 5, "{took:?}");
}

/// The job-list check bounds its own work: it plans two row ids per conjunct, so an invariant
/// with more conjuncts than `max_conjuncts` is refused (HW01) by `gen` and `closure` before any
/// row id is built or any claim is proved, with the limit `check_claim` applies later.
#[test]
fn a_job_list_whose_invariant_has_too_many_conjuncts_is_refused_before_planning() {
    let f = fixture();
    let tight = Limits {
        max_conjuncts: 2,
        ..Limits::default()
    };
    let three = Job {
        claim: Claim::invariant(INV, "inv spec", &f.rst)
            .with_conjunct("a", &f.not_three)
            .with_conjunct("b", &f.not_three)
            .with_conjunct("c", &f.not_three)
            .into(),
        net: &f.net,
    };
    let e = hw_proof::gen("c", &tight, &[three]).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    assert!(
        e.to_string().contains("3 conjuncts, over the limit 2"),
        "{e}"
    );
    let three = Job {
        claim: Claim::invariant(INV, "inv spec", &f.rst)
            .with_conjunct("a", &f.not_three)
            .with_conjunct("b", &f.not_three)
            .with_conjunct("c", &f.not_three)
            .into(),
        net: &f.net,
    };
    let e = closure("c", &tight, &[three]).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    // At the limit the list is accepted and the claim is proved as usual.
    let two = Job {
        claim: Claim::invariant(INV, "inv spec", &f.rst)
            .with_conjunct("a", &f.not_three)
            .with_conjunct("b", &f.not_three)
            .into(),
        net: &f.net,
    };
    assert!(closure("c", &tight, &[two]).is_ok());
}
