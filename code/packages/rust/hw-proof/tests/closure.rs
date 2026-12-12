//! The citation closure holds **by construction** (VER18 8.8):
//!
//! ```text
//!   a row that cites is in the receipt  =>  every row it cites is in the same receipt,
//!                                           is a reset or an invariant row,
//!                                           is about the same module,
//!                                           and carries the same inv, rst and env digests
//! ```
//!
//! The finding these tests were written for: a `bmc` claim named like the base row of an
//! invariant claim made the invariant claim lose its rows (a duplicate row id), and the step
//! claim that cited the invariant was emitted all the same, citing rows that were another
//! claim's. Two changes close it, and each has its tests here:
//!
//! * a job list in which two claims could emit the same row id is refused **as a list**,
//!   before anything is proved (so neither `gen` nor `closure` returns a row);
//! * a citation is resolved against the **emitted set**, so whatever the reason a cited claim
//!   emits nothing, nothing that rests on it is emitted (the resolver's unit tests in
//!   `src/receipt.rs` cover the shapes no public constructor can build; the property test
//!   below covers random job lists through the public API).
//!
//! The oracle of the property test is written here, against the rows alone: it shares no code
//! with the resolver.

mod common;
use common::*;
use hw_proof::{closure, Claim, Closure, Code, Job, Limits, Row, RowKind};
use std::collections::BTreeMap;

// ------------------------------------------------------------------ job recipes --

/// Which predicate an invariant (or a claim stated under one) uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum P {
    /// `!(q1 & q0)`: inductive on the counter.
    Inductive,
    /// The same function built as a mux: a different structural digest.
    SameAsMux,
    /// `q != 1`: true after reset, not preserved (0 goes to 1).
    Unpreserved,
}

/// A job, as data: a `Job` holds closures and cannot be cloned, so every permutation and
/// every random list is rebuilt from these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum J {
    Reset {
        id: &'static str,
        /// `false`: the claim says the counter resets to 1 (it fails with `HW03`).
        right: bool,
        /// Proved on the sabotaged counter: another module.
        other_net: bool,
        /// Under `Rst = rst & spare` instead of `rst`: a true claim about fewer reset
        /// clocks, with another `rst` digest than every invariant and citing claim has.
        narrow: bool,
    },
    Invariant {
        id: &'static str,
        p: P,
        /// Under `Env = !rst`, which contradicts `Rst`: vacuous (`HW07`).
        env: bool,
    },
    Bmc {
        id: &'static str,
    },
    Step {
        id: &'static str,
        inv: &'static str,
        reset: &'static str,
        p: P,
        /// `Some(true)`: `Rst = rst`; `Some(false)`: `Rst = !rst`; `None`: not stated.
        rst: Option<bool>,
        /// Under `Env = !rst`.
        env: bool,
    },
    /// A step claim that cites nothing. It is false on the counter (state 3 is unreachable
    /// and the specification does not follow the netlist there), so it never has rows:
    /// the only thing that could make it pass is an assumption, and an assumption needs a
    /// citation. `conjunct`: with `with_inv_conjunct`, which a claim that has no `with_inv`
    /// ignores (the one public builder that could have smuggled an assumption in).
    Uncited {
        id: &'static str,
        conjunct: bool,
        rst: bool,
    },
}

impl J {
    fn id(&self) -> &'static str {
        match self {
            J::Reset { id, .. }
            | J::Invariant { id, .. }
            | J::Bmc { id }
            | J::Step { id, .. }
            | J::Uncited { id, .. } => id,
        }
    }

    /// The row ids the job may emit, as this test reads the documentation.
    fn row_ids(&self) -> Vec<String> {
        match self {
            J::Reset { id, .. } | J::Bmc { id } => vec![id.to_string()],
            J::Invariant { id, .. } => vec![format!("{id}/base"), format!("{id}/step")],
            J::Step { id, .. } | J::Uncited { id, .. } => {
                vec![format!("{id}/miter"), format!("{id}/exhaustive")]
            }
        }
    }
}

struct World {
    net: hnl_flat::FlatNetlist,
    other: hnl_flat::FlatNetlist,
    rst: RstInput,
    rst_narrow: RstAndNext,
    rst_low: InputLow,
    no_reset: NoReset,
    not_three: NotThree,
    not_three_mux: NotThreeMux,
    not_one: NotOne,
    spec: CounterSpec,
}

fn world() -> World {
    World {
        net: counter_spare(false),
        other: counter_spare(true),
        rst: RstInput,
        rst_narrow: RstAndNext,
        rst_low: InputLow(1),
        no_reset: NoReset,
        not_three: NotThree,
        not_three_mux: NotThreeMux,
        not_one: NotOne,
        spec: CounterSpec,
    }
}

fn job<'a>(w: &'a World, j: J) -> Job<'a> {
    let claim = match j {
        J::Reset {
            id, right, narrow, ..
        } => {
            if narrow {
                Claim::reset(id, "reset spec", &w.rst_narrow, &[!right, false])
            } else {
                Claim::reset(id, "reset spec", &w.rst, &[!right, false])
            }
        }
        J::Uncited { id, conjunct, rst } => {
            let c = Claim::step(id, "counter spec", &w.spec);
            let c = if conjunct {
                c.with_inv_conjunct(&w.not_three)
            } else {
                c
            };
            if rst {
                c.with_rst(&w.rst)
            } else {
                c
            }
        }
        J::Invariant { id, p, env } => {
            let c = Claim::invariant(id, "inv spec", &w.rst);
            let c = match p {
                P::Inductive => c.with_predicate(&w.not_three),
                P::SameAsMux => c.with_predicate(&w.not_three_mux),
                P::Unpreserved => c.with_predicate(&w.not_one),
            };
            if env {
                c.with_env("gate/c/env", &w.no_reset).into()
            } else {
                c.into()
            }
        }
        J::Bmc { id } => Claim::bmc(id, "bmc spec", &w.rst, 2)
            .with_predicate(&w.not_three)
            .into(),
        J::Step {
            id,
            inv,
            reset,
            p,
            rst,
            env,
        } => {
            let c = Claim::step(id, "counter spec", &w.spec);
            let c = match p {
                P::Inductive => c.with_inv(inv, reset, &w.not_three),
                P::SameAsMux => c.with_inv(inv, reset, &w.not_three_mux),
                P::Unpreserved => c.with_inv(inv, reset, &w.not_one),
            };
            let c = match rst {
                Some(true) => c.with_rst(&w.rst),
                Some(false) => c.with_rst(&w.rst_low),
                None => c,
            };
            if env {
                c.with_env("gate/c/env", &w.no_reset)
            } else {
                c
            }
        }
    };
    let other = matches!(
        j,
        J::Reset {
            other_net: true,
            ..
        }
    );
    Job {
        claim,
        net: if other { &w.other } else { &w.net },
    }
}

fn jobs<'a>(w: &'a World, list: &[J]) -> Vec<Job<'a>> {
    list.iter().map(|&j| job(w, j)).collect()
}

/// Every order of `items` (Heap's algorithm, iterative).
fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    let mut a = items.to_vec();
    let n = a.len();
    let mut c = vec![0usize; n];
    let mut out = vec![a.clone()];
    let mut i = 0;
    while i < n {
        if c[i] < i {
            a.swap(if i % 2 == 0 { 0 } else { c[i] }, i);
            out.push(a.clone());
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}

const INV: &str = "gate/c/inv";
const RESET: &str = "gate/c/reset";
const STEP: &str = "gate/c/counter";

const GOOD_RESET: J = J::Reset {
    id: RESET,
    right: true,
    other_net: false,
    narrow: false,
};
const GOOD_INV: J = J::Invariant {
    id: INV,
    p: P::Inductive,
    env: false,
};
const GOOD_STEP: J = J::Step {
    id: STEP,
    inv: INV,
    reset: RESET,
    p: P::Inductive,
    rst: Some(true),
    env: false,
};

// ---------------------------------------------------------------- the oracle --

/// One part of an `iface` field, read here with no help from the crate.
fn part<'a>(row: &'a Row, name: &str) -> Option<&'a str> {
    row.iface.as_deref()?.split(',').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        (k == name).then_some(v)
    })
}

/// **The invariant.** Every emitted row that cites: its cited rows are all in the emitted
/// set, of the right kind, about the same module, with matching `inv`, `rst` and `env` parts;
/// and no row id is emitted twice. Returns the number of citing rows it checked.
fn assert_closed(rows: &[Row], context: &str) -> usize {
    let mut by_id: BTreeMap<&str, &Row> = BTreeMap::new();
    for r in rows {
        assert!(
            by_id.insert(r.id.as_str(), r).is_none(),
            "{context}: row id {} is emitted twice",
            r.id
        );
    }
    let mut citing = 0;
    for r in rows {
        let states = r.inv.is_some() || r.reset.is_some();
        // No assumption without a citation: a row whose interface carries the digest of a
        // state predicate is a row ABOUT that predicate (invariant, bmc) or a row that
        // cites the claim proving it. And a restricted domain says what restricted it.
        let about_predicates = matches!(
            r.kind,
            Some(RowKind::InvariantBase | RowKind::InvariantStep | RowKind::Bmc)
        );
        assert_eq!(
            part(r, "inv").is_some(),
            about_predicates || states,
            "{context}: {} carries an inv digest exactly when it is about a predicate or cites",
            r.id
        );
        if let Some(ids) = r.domain.strip_prefix("restricted:") {
            let want: Vec<&str> = [r.env.as_deref(), r.inv.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            assert!(
                !want.is_empty(),
                "{context}: {} restricted by nothing",
                r.id
            );
            assert_eq!(ids, want.join("+"), "{context}: domain of {}", r.id);
        } else {
            assert!(
                r.domain == "-" || r.domain == "full",
                "{context}: domain {} of {}",
                r.domain,
                r.id
            );
        }
        // A block row (no slice-2 kind) cites nothing and assumes no state predicate.
        if r.kind.is_none() {
            assert!(!states && part(r, "inv").is_none(), "{context}: {}", r.id);
        }
        assert_eq!(
            states,
            !r.cites.is_empty(),
            "{context}: {} states an invariant exactly when it cites",
            r.id
        );
        if !states {
            continue;
        }
        citing += 1;
        let (inv, reset) = (r.inv.as_deref().unwrap(), r.reset.as_deref().unwrap());
        // The cited rows are exactly the rows of the cited invariant claim and of the cited
        // reset claim, which must therefore be in the emitted set.
        let mut want = vec![
            format!("{inv}/base"),
            format!("{inv}/step"),
            reset.to_string(),
        ];
        want.sort();
        assert_eq!(r.cites, want, "{context}: the cites of {}", r.id);
        for c in &r.cites {
            let cited = by_id.get(c.as_str()).unwrap_or_else(|| {
                panic!(
                    "{context}: {} cites {c}, which is not in the emitted set",
                    r.id
                )
            });
            let is_inv = matches!(
                cited.kind,
                Some(RowKind::InvariantBase | RowKind::InvariantStep)
            );
            assert!(
                is_inv || cited.kind == Some(RowKind::Reset),
                "{context}: {} cites {c}, a row of kind {:?}",
                r.id,
                cited.kind
            );
            assert_eq!(
                is_inv,
                c.starts_with(&format!("{inv}/")),
                "{context}: {c} is an invariant row exactly when it is a row of {inv}"
            );
            assert_eq!(cited.module_sha, r.module_sha, "{context}: module of {c}");
            assert!(cited.cites.is_empty(), "{context}: a cited row cites");
            if is_inv {
                assert!(part(r, "inv").is_some(), "{context}: {} has an inv", r.id);
                assert_eq!(part(cited, "inv"), part(r, "inv"), "{context}: inv of {c}");
            }
            assert!(part(r, "rst").is_some(), "{context}: {} has a rst", r.id);
            assert_eq!(part(cited, "rst"), part(r, "rst"), "{context}: rst of {c}");
            assert_eq!(part(cited, "env"), part(r, "env"), "{context}: env of {c}");
        }
    }
    citing
}

/// What `closure` says about a list, cross-checked: the partition into emitted and refused
/// jobs, the invariant above, and `gen` and `check` deciding the same thing.
fn assert_consistent(w: &World, list: &[J], c: &Closure, context: &str) -> usize {
    let citing = assert_closed(&c.emitted, context);
    let emitted: Vec<&str> = c.emitted.iter().map(|r| r.id.as_str()).collect();
    let refused: Vec<&str> = c.refused.iter().map(|r| r.claim.as_str()).collect();
    assert_eq!(c.reports.len(), list.len(), "{context}");
    for (k, j) in list.iter().enumerate() {
        let mine: Vec<String> = j.row_ids();
        let has_rows = mine.iter().any(|id| emitted.contains(&id.as_str()));
        // A job is refused or has rows, never both and never neither; a job whose own gates
        // failed is refused.
        assert_ne!(has_rows, refused.contains(&j.id()), "{context}: job {j:?}");
        if c.reports[k].is_none() {
            assert!(!has_rows, "{context}: {j:?} failed and has rows");
        }
    }
    // Every emitted row belongs to exactly one job of the list.
    for id in &emitted {
        let owners = list
            .iter()
            .filter(|j| j.row_ids().iter().any(|x| x == id))
            .count();
        assert_eq!(owners, 1, "{context}: row {id}");
    }
    // `gen` succeeds exactly when nothing is refused, with the same rows; `check` agrees.
    let lim = Limits::default();
    match gen("c", &lim, &jobs(w, list)) {
        Ok(g) => {
            assert!(refused.is_empty(), "{context}: gen passed, {refused:?}");
            assert_eq!(g.rows, c.emitted, "{context}");
            check("c", &lim, &jobs(w, list), &g.text).unwrap();
        }
        Err(e) => {
            assert!(!refused.is_empty(), "{context}: gen failed with {e}");
            assert!(e.code().is_some(), "{context}: {e}");
        }
    }
    citing
}

// ------------------------------------------------------------- the finding --

/// The four jobs of the finding, in the order it was reported in.
const FINDING: [J; 4] = [
    J::Bmc {
        id: "gate/c/inv/base",
    },
    GOOD_INV,
    GOOD_RESET,
    GOOD_STEP,
];

fn assert_refused_as_a_list(w: &World, list: &[J]) {
    let lim = Limits::default();
    let e = closure("c", &lim, &jobs(w, list))
        .err()
        .unwrap_or_else(|| panic!("{list:?}: closure returned rows"));
    assert_eq!(e.code(), Some(Code::Hw10), "{list:?}: {e}");
    assert!(e.to_string().contains("duplicate row id"), "{e}");
    assert!(e.to_string().contains("gate/c/inv/base"), "{e}");
    let g = gen("c", &lim, &jobs(w, list)).unwrap_err();
    assert_eq!(g.to_string(), e.to_string(), "gen and closure say the same");
    assert!(check("c", &lim, &jobs(w, list), "hw-proof 1\n").is_err());
}

#[test]
fn a_bmc_claim_named_like_an_invariant_row_refuses_the_whole_list() {
    // Before the fix: `closure` refused only `gate/c/inv` and still emitted
    // `gate/c/counter/miter` and `/exhaustive` citing `gate/c/inv/base` (the bmc claim's
    // row), `gate/c/inv/step` (emitted by nobody) and `gate/c/reset`.
    let w = world();
    assert_refused_as_a_list(&w, &FINDING);
}

#[test]
fn every_order_of_the_colliding_list_is_refused_the_same_way() {
    let w = world();
    let all = permutations(&FINDING);
    assert_eq!(all.len(), 24);
    for list in &all {
        assert_refused_as_a_list(&w, list);
    }
    // Without the citing claim, and without the reset: the collision alone is the error.
    for list in permutations(&FINDING[..2]) {
        assert_refused_as_a_list(&w, &list);
    }
}

#[test]
fn a_collision_is_a_list_error_whichever_claims_would_have_passed() {
    // The check reads the claims' shapes, never a verdict: a colliding claim that would fail
    // its own gates (a false invariant) still makes the list an error, so the outcome cannot
    // depend on which claim passes.
    let w = world();
    let list = [
        J::Bmc {
            id: "gate/c/inv/base",
        },
        J::Invariant {
            id: INV,
            p: P::Unpreserved,
            env: false,
        },
    ];
    assert_refused_as_a_list(&w, &list);
    // A reset claim named like a block row, even one the block would not emit (the counter
    // enumerates, so here it would).
    let list = [
        GOOD_RESET,
        GOOD_INV,
        GOOD_STEP,
        J::Reset {
            id: "gate/c/counter/exhaustive",
            right: true,
            other_net: false,
            narrow: false,
        },
    ];
    let e = closure("c", &Limits::default(), &jobs(&w, &list)).unwrap_err();
    assert!(e.to_string().contains("duplicate row id"), "{e}");
    // Named like nothing another claim plans: an ordinary list.
    let list = [
        GOOD_RESET,
        GOOD_INV,
        GOOD_STEP,
        J::Bmc {
            id: "gate/c/inv/bmc",
        },
    ];
    let c = closure("c", &Limits::default(), &jobs(&w, &list)).unwrap();
    assert!(c.refused.is_empty());
    assert_eq!(assert_consistent(&w, &list, &c, "no collision"), 2);
}

#[test]
fn every_order_of_a_closed_list_emits_the_same_rows() {
    let w = world();
    let lim = Limits::default();
    let mut seen: Option<Vec<String>> = None;
    for list in permutations(&[GOOD_RESET, GOOD_INV, GOOD_STEP]) {
        let c = closure("c", &lim, &jobs(&w, &list)).unwrap();
        assert!(c.refused.is_empty(), "{list:?}");
        assert_eq!(assert_consistent(&w, &list, &c, "closed"), 2);
        let mut ids: Vec<String> = c.emitted.iter().map(|r| r.id.clone()).collect();
        ids.sort();
        assert_eq!(*seen.get_or_insert(ids.clone()), ids, "{list:?}");
    }
}

#[test]
fn every_order_of_a_list_with_a_failed_cited_claim_leaves_the_citer_absent() {
    let w = world();
    let lim = Limits::default();
    // The invariant claim fails its own gates; two claims cite it, one cites a good one.
    let failed_inv = J::Invariant {
        id: INV,
        p: P::Unpreserved,
        env: false,
    };
    let good_inv2 = J::Invariant {
        id: "gate/c/inv2",
        p: P::Inductive,
        env: false,
    };
    let on_good = J::Step {
        id: "gate/c/other",
        inv: "gate/c/inv2",
        reset: RESET,
        p: P::Inductive,
        rst: Some(true),
        env: false,
    };
    for list in permutations(&[GOOD_RESET, failed_inv, good_inv2, GOOD_STEP, on_good]) {
        let c = closure("c", &lim, &jobs(&w, &list)).unwrap();
        let ctx = format!("{list:?}");
        assert_eq!(assert_consistent(&w, &list, &c, &ctx), 2, "{ctx}");
        let mut refused: Vec<&str> = c.refused.iter().map(|r| r.claim.as_str()).collect();
        refused.sort();
        assert_eq!(refused, [STEP, INV], "{ctx}");
        let why = c.refused.iter().find(|r| r.claim == STEP).unwrap();
        assert_eq!(why.failure.code(), Some(Code::Hw10), "{ctx}");
        assert!(
            why.failure.to_string().contains("did not pass (HW03)"),
            "{ctx}: {}",
            why.failure
        );
    }
}

// --------------------------------------------------- the environment rule (14.4) --

#[test]
fn a_citing_claim_under_a_stronger_environment_is_refused_even_though_it_would_be_sound() {
    // The invariant `q != 3` is 1-inductive with NO environment, so it holds under every
    // environment, in particular under the step claim's `Env = !rst`. Citing it would be
    // sound. The rule is exact digest equality (both absent, or equal), which is
    // conservative: it refuses this. VER18 14.4 records that the case split will need the
    // weaker form "the cited Env is a conjunct of the citing Env".
    let w = world();
    let lim = Limits::default();
    let stronger = J::Step {
        id: STEP,
        inv: INV,
        reset: RESET,
        p: P::Inductive,
        rst: Some(true),
        env: true,
    };
    let list = [GOOD_RESET, GOOD_INV, stronger];
    // The citing claim passes its own gates under its environment.
    let c = closure("c", &lim, &jobs(&w, &list)).unwrap();
    assert!(c.reports[2].is_some(), "the step claim itself holds");
    let ids: Vec<&str> = c.emitted.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, [RESET, "gate/c/inv/base", "gate/c/inv/step"]);
    assert_eq!(c.refused.len(), 1);
    assert_eq!(c.refused[0].claim, STEP);
    assert_eq!(c.refused[0].failure.code(), Some(Code::Hw10));
    let why = c.refused[0].failure.to_string();
    assert!(why.contains("env digest"), "{why}");
    let e = gen("c", &lim, &jobs(&w, &list)).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    // The same claim with no environment closes.
    let c = closure("c", &lim, &jobs(&w, &[GOOD_RESET, GOOD_INV, GOOD_STEP])).unwrap();
    assert!(c.refused.is_empty());
}

// ------------------------------------------------ the citing claim's own Rst --

#[test]
fn a_citing_claim_whose_rst_reads_a_state_bit_is_refused() {
    // `with_rst` on a citing claim is only compared, never asserted, so a wrong one cannot
    // make the claim's own miter vacuous; it is still a predicate over INPUT bits (VER18 5.3),
    // and one that reads the state is refused when the miter is built, before anything is
    // solved and whatever the cited claims say.
    let w = world();
    let lim = Limits::default();
    let reads_state = StateLow(0);
    let claim = || {
        Claim::step(STEP, "counter spec", &w.spec)
            .with_inv(INV, RESET, &w.not_three)
            .with_rst(&reads_state)
    };
    let e = prove(&claim(), &w.net, &lim).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string()
            .contains("the reset predicate reads a state bit"),
        "{e}"
    );
    // The same predicate over an input bit builds (and the claim then holds on its own).
    let honest = Claim::step(STEP, "counter spec", &w.spec)
        .with_inv(INV, RESET, &w.not_three)
        .with_rst(&w.rst);
    prove(&honest, &w.net, &lim).unwrap();
    // Through the job list: the citing claim is absent, the cited claims are emitted.
    let list = |c: Claim<'_>| -> Closure {
        let mut jobs = jobs(&w, &[GOOD_RESET, GOOD_INV]);
        jobs.push(Job {
            claim: c,
            net: &w.net,
        });
        closure("c", &lim, &jobs).unwrap()
    };
    let c = list(claim());
    assert_closed(&c.emitted, "rst reads state");
    assert_eq!(c.emitted.len(), 3);
    assert_eq!(c.refused.len(), 1);
    assert_eq!(c.refused[0].claim, STEP);
    assert!(
        c.reports[2].is_none(),
        "the claim never passed its own gates"
    );
    assert_eq!(c.refused[0].failure.to_string(), e.to_string());
}

// ---------------------------------------------------------- the property test --

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// A random small job list: up to two reset claims, two invariant claims, a bmc claim and two
/// citing claims, each right or wrong in one of several ways, in a random order.
fn random_list(rng: &mut Rng) -> Vec<J> {
    let mut list: Vec<J> = Vec::new();
    match rng.below(20) {
        0..=1 => {}
        2..=3 => list.push(J::Reset {
            id: RESET,
            right: false,
            other_net: false,
            narrow: false,
        }),
        // True, under a narrower reset predicate than anything that cites it states.
        4..=8 => list.push(J::Reset {
            id: RESET,
            right: true,
            other_net: false,
            narrow: true,
        }),
        _ => list.push(GOOD_RESET),
    }
    match rng.below(10) {
        0..=5 => {}
        6 => list.push(J::Reset {
            id: "gate/c/reset2",
            right: true,
            other_net: true,
            narrow: false,
        }),
        7 => list.push(J::Reset {
            id: "gate/c/reset2",
            right: true,
            other_net: false,
            narrow: true,
        }),
        _ => list.push(J::Reset {
            id: "gate/c/reset2",
            right: true,
            other_net: false,
            narrow: false,
        }),
    }
    match rng.below(20) {
        0..=1 => {}
        2..=3 => list.push(J::Invariant {
            id: INV,
            p: P::Unpreserved,
            env: false,
        }),
        4 => list.push(J::Invariant {
            id: INV,
            p: P::Inductive,
            env: true,
        }),
        _ => list.push(GOOD_INV),
    }
    match rng.below(10) {
        0..=4 => {}
        5..=7 => list.push(J::Invariant {
            id: "gate/c/inv2",
            p: P::SameAsMux,
            env: false,
        }),
        _ => list.push(J::Invariant {
            id: "gate/c/inv2",
            p: P::Inductive,
            env: false,
        }),
    }
    match rng.below(20) {
        0..=9 => {}
        10..=16 => list.push(J::Bmc { id: "gate/c/bmc" }),
        // The collisions: named like an invariant row, like a block row, like a reset row.
        17 => list.push(J::Bmc {
            id: "gate/c/inv/base",
        }),
        18 => list.push(J::Bmc {
            id: "gate/c/s1/miter",
        }),
        _ => list.push(J::Bmc {
            id: "gate/c/inv2/step",
        }),
    }
    for (id, chance) in [("gate/c/s1", 4), ("gate/c/s2", 2)] {
        if rng.below(5) >= chance {
            continue;
        }
        list.push(J::Step {
            id,
            inv: rng.pick(&[
                INV,
                INV,
                INV,
                INV,
                INV,
                INV,
                INV,
                "gate/c/inv2",
                "gate/c/inv2",
                RESET,
                "gate/c/bmc",
                "gate/c/none",
                id,
            ]),
            reset: rng.pick(&[
                RESET,
                RESET,
                RESET,
                RESET,
                RESET,
                RESET,
                RESET,
                "gate/c/reset2",
                "gate/c/reset2",
                INV,
                "gate/c/none",
            ]),
            p: rng.pick(&[
                P::Inductive,
                P::Inductive,
                P::Inductive,
                P::Inductive,
                P::Inductive,
                P::Inductive,
                P::SameAsMux,
                P::SameAsMux,
                P::Unpreserved,
            ]),
            rst: rng.pick(&[
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(false),
                None,
            ]),
            env: rng.below(10) == 0,
        });
    }
    // A step claim that cites nothing (and so may assume nothing).
    if rng.below(5) == 0 {
        list.push(J::Uncited {
            id: "gate/c/u",
            conjunct: rng.below(2) == 0,
            rst: rng.below(2) == 0,
        });
    }
    // A random order (Fisher-Yates).
    for i in (1..list.len()).rev() {
        list.swap(i, rng.below(i + 1));
    }
    list
}

/// Whether two jobs of the list could emit the same row id (this test's reading).
fn collides(list: &[J]) -> bool {
    let mut owner: BTreeMap<String, usize> = BTreeMap::new();
    list.iter().enumerate().any(|(k, j)| {
        j.row_ids()
            .into_iter()
            .any(|id| owner.insert(id, k).is_some_and(|other| other != k))
    })
}

/// Whether the citation of step job `j` closes, read from the list and the emitted rows with
/// this test's own rules: the cited claims are in the list, of the right kinds, emitted, on
/// the same module, with equal predicates.
fn citation_should_close(list: &[J], j: &J, c: &Closure, own: &[Row]) -> bool {
    let J::Step {
        inv, reset, rst, ..
    } = j
    else {
        return true;
    };
    let find = |id: &str| list.iter().find(|x| x.id() == id);
    let (Some(J::Invariant { .. }), Some(J::Reset { .. }), Some(_)) = (find(inv), find(reset), rst)
    else {
        return false;
    };
    let rows = |ids: Vec<String>| -> Vec<&Row> {
        c.emitted.iter().filter(|r| ids.contains(&r.id)).collect()
    };
    let inv_rows = rows(vec![format!("{inv}/base"), format!("{inv}/step")]);
    let reset_rows = rows(vec![reset.to_string()]);
    inv_rows.len() == 2
        && reset_rows.len() == 1
        && own.iter().all(|r| {
            inv_rows
                .iter()
                .all(|x| part(x, "inv") == part(r, "inv") && part(x, "inv").is_some())
                && inv_rows.iter().chain(&reset_rows).all(|x| {
                    x.module_sha == r.module_sha
                        && part(x, "rst") == part(r, "rst")
                        && part(x, "env") == part(r, "env")
                })
        })
}

#[derive(Default, Debug)]
struct Tally {
    lists: usize,
    list_errors: usize,
    all_emitted: usize,
    citing_rows: usize,
    citers_emitted: usize,
    citers_refused_own: usize,
    citers_refused_by_closure: usize,
    cited_failed: usize,
    /// Citing claims refused for the cited RESET row's `rst` digest alone: the invariant
    /// rows are emitted and agree on everything, the reset row is emitted, on the same
    /// module, and differs only in `rst`.
    refused_for_reset_rst: usize,
    /// Step claims that cite nothing: never emitted.
    uncited: usize,
}

/// Whether the one thing between step job `j` and a closed citation is the `rst` digest of
/// the cited reset row.
fn only_the_reset_rst_differs(j: &J, c: &Closure, own: &[Row]) -> bool {
    let J::Step { inv, reset, .. } = j else {
        return false;
    };
    let row = |id: String| c.emitted.iter().find(|r| r.id == id);
    let (Some(base), Some(step), Some(rr)) = (
        row(format!("{inv}/base")),
        row(format!("{inv}/step")),
        row(reset.to_string()),
    ) else {
        return false;
    };
    rr.kind == Some(RowKind::Reset)
        && own.iter().all(|r| {
            [base, step].iter().all(|x| {
                x.module_sha == r.module_sha
                    && ["inv", "rst", "env"]
                        .iter()
                        .all(|p| part(x, p) == part(r, p))
            }) && rr.module_sha == r.module_sha
                && part(rr, "env") == part(r, "env")
                && part(rr, "rst").is_some()
                && part(rr, "rst") != part(r, "rst")
        })
}

#[test]
fn on_random_job_lists_every_emitted_citation_closes_within_the_emitted_set() {
    let w = world();
    let lim = Limits::default();
    let mut rng = Rng(0xC10_5ED5_E7A1_1CE5);
    let mut t = Tally::default();
    for round in 0..400 {
        let list = random_list(&mut rng);
        if list.is_empty() {
            continue;
        }
        t.lists += 1;
        let ctx = format!("round {round}: {list:?}");
        let c = match closure("c", &lim, &jobs(&w, &list)) {
            Err(e) => {
                // The only list error this generator makes is a colliding row id, and it is
                // an error exactly when this test's own reading finds a collision.
                assert!(collides(&list), "{ctx}: {e}");
                assert_eq!(e.code(), Some(Code::Hw10), "{ctx}: {e}");
                assert!(gen("c", &lim, &jobs(&w, &list)).is_err(), "{ctx}");
                t.list_errors += 1;
                continue;
            }
            Ok(c) => c,
        };
        assert!(!collides(&list), "{ctx}: a colliding list returned rows");
        // THE INVARIANT, and the bookkeeping around it.
        t.citing_rows += assert_consistent(&w, &list, &c, &ctx);
        t.all_emitted += usize::from(c.refused.is_empty());
        // Completeness, so the invariant is not satisfied by emitting nothing: a job that
        // passed its own gates is emitted exactly when its citation closes.
        for (k, j) in list.iter().enumerate() {
            let has_rows = j
                .row_ids()
                .iter()
                .any(|id| c.emitted.iter().any(|r| &r.id == id));
            let citer = matches!(j, J::Step { .. });
            if matches!(j, J::Uncited { .. }) {
                // False without an assumption, and no public builder gives it one.
                assert!(c.reports[k].is_none() && !has_rows, "{ctx}: {j:?}");
                t.uncited += 1;
                continue;
            }
            match &c.reports[k] {
                None => {
                    assert!(!has_rows, "{ctx}: {j:?}");
                    t.citers_refused_own += usize::from(citer);
                    t.cited_failed += usize::from(!citer);
                }
                Some(rep) => {
                    let should = citation_should_close(&list, j, &c, &rep.rows);
                    assert_eq!(has_rows, should, "{ctx}: {j:?}");
                    t.citers_emitted += usize::from(citer && has_rows);
                    t.citers_refused_by_closure += usize::from(citer && !has_rows);
                    if citer && only_the_reset_rst_differs(j, &c, &rep.rows) {
                        assert!(!has_rows, "{ctx}: {j:?} emitted over another rst");
                        let why = c.refused.iter().find(|r| r.claim == j.id()).unwrap();
                        let why = why.failure.to_string();
                        assert!(why.contains("rst digest"), "{ctx}: {why}");
                        assert!(
                            why.contains(RESET) || why.contains("reset2"),
                            "{ctx}: {why}"
                        );
                        t.refused_for_reset_rst += 1;
                    }
                }
            }
        }
    }
    eprintln!("closure tally: {t:?}");
    // Lower bounds with slack (about half of what this seed gives), so every branch of the
    // property is exercised and a change of generator cannot silently hollow the test out.
    // Observed: lists 400, list_errors 37, all_emitted 43, citing_rows 74, citers_emitted 37,
    // citers_refused_own 318 (a citation that is malformed on its face counts as the claim's
    // own failure: it is never proved), citers_refused_by_closure 85, cited_failed 92,
    // refused_for_reset_rst 8, uncited 82.
    assert!(t.lists >= 250, "{t:?}");
    assert!(t.list_errors >= 18, "{t:?}");
    assert!(t.all_emitted >= 20, "{t:?}");
    assert!(t.citing_rows >= 36 && t.citers_emitted >= 18, "{t:?}");
    assert!(t.citers_refused_by_closure >= 40, "{t:?}");
    assert!(t.citers_refused_own >= 150 && t.cited_failed >= 45, "{t:?}");
    assert!(t.refused_for_reset_rst >= 4 && t.uncited >= 40, "{t:?}");
}
