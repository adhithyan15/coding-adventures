//! # The sweep: does the check have teeth on *every* single-cell edit of the design?
//!
//! ING05 sections 2.8 and 2.14 (conform row 5c). A claim that holds is not yet evidence that the
//! claim is any good: a claim that is too weak also holds. The sweep asks the other question.
//! Take the design, break **one cell at a time**, in every way the mutation catalogue
//! ([`crate::mutate`]) knows, and run the claims again on each broken copy (a *mutant*). Every
//! mutant must end up in exactly one of three bins.
//!
//! ```text
//!                        every single-cell mutation of the netlist
//!                                        |
//!                       run the brick's claims on the mutant
//!                         /                                \
//!            a claim says NO                        every claim says YES
//!            (a counterexample,                              |
//!             replayed on two engines)             is the mutant the SAME machine as the
//!                      |                           original, on the states and inputs the
//!                   KILLED                         claim is about?  (a miter, UNSAT, DRAT)
//!                                                     /                      \
//!                                                   yes                       no / unknown
//!                                                    |                          |
//!                                               EQUIVALENT                  SURVIVOR
//!                                          (an explained non-event)      (the gate fails)
//! ```
//!
//! ## What an "equivalent mutant" is
//!
//! A mutation edits the design; it does not always change what the design *does*. Replace the
//! `AND` of `a | (a & b)` by constant 0 and the circuit still computes `a`: the cell was
//! redundant, so the mutant is the same function as the original, and **no check could or should
//! fail on it**. A mutant like that is *equivalent*. Calling it a survivor and failing the
//! build over it would punish a design for having a redundant gate; ignoring it unexamined
//! would let a real hole hide behind the word "equivalent". So the sweep makes the claim
//! checkable: a miter between mutant and original (the same construction as the claims' own,
//! [`crate::miter`]) must be UNSAT, and the DRAT certificate of that UNSAT must be accepted by the
//! independent checker (`drat-check`). Only then is the mutant `equivalent`.
//!
//! ## Why "equivalent" is judged under the claim's `Env` and `Inv`, not in general
//!
//! A claim is not always about every input and every state. A sequential block is specified on
//! its **reachable** states (the invariant `Inv`) and on the inputs its environment allows
//! (`Env`): a two-bit counter that counts `0 -> 1 -> 2 -> 0` says nothing about what it does in
//! the unreachable state `3`. A mutant that changes only what happens in state 3 is
//! *indistinguishable by that claim*, and the claim's own predicates are the specification of
//! "same". Demanding equivalence over **all** states would fail the build on every such mutant
//! even though no behaviour the claim talks about has changed (too strict for a sequential
//! brick); using no predicates but also no proof would let anything through (too weak). So the
//! miter between mutant and original carries the claim's `Env` and `Inv` as constraints, exactly
//! as the claim's own miter does. The report says which case it was: [`Scope::Everywhere`] (the
//! mutant equals the original on every input and state: a redundant gate) or
//! [`Scope::UnderEnvInv`] (only under the claim's constraints: the claim is narrower than the
//! design, and a reader should know).
//!
//! ## Why a claim that holds on the original leaves no room for a *live* survivor
//!
//! If the original equals the specification under `Env` and `Inv`, and the mutant also equals it
//! there (that is what "every claim says YES" means), then the mutant equals the original there:
//! equality is transitive. So with the engine's own claims a survivor cannot occur, and the
//! equivalence miter is the **explicit, checkable form** of that argument, not an extra
//! assumption. A survivor can still occur, and fails the gate, in three honest ways:
//!
//! * a check that is weaker than the claim (the pluggable [`sweep_with`]: a hand-written
//!   check, or a spot check, as the old per-block sabotage tests used);
//! * a solver that gives no verdict inside the budget (`undecided`), on the check or on the
//!   miter: no verdict is never a pass;
//! * the engine disagreeing with itself (enumeration against SAT).
//!
//! ## The mutation score
//!
//! ```text
//!   score = killed / (total - equivalent)            per catalogue name, and overall
//! ```
//!
//! The catalogue names are those of [`Mutation::name`]: `Sibling`, `MuxSwap`, `FlopSibling`,
//! `ResetNetwork`, `Invert`, `Stuck` (`Identity` is the control the sweep starts with: the
//! unmutated design must pass; `SpecFlip` is a specification-side control, not a netlist
//! edit, and is not swept). The score is 100% exactly when there is no survivor. A sweep with no
//! mutant at all fails closed: nothing was tested.
//!
//! ## Honest ceiling
//!
//! A killed mutant is evidence about the claim, `checked` at best (a SAT counterexample replayed
//! on two engines); an equivalent one is `checked` (a DRAT certificate accepted by `drat-check`).
//! Nothing here says more, and a sweep covers the catalogue's edits, not every conceivable design
//! bug.
//!
//! ## The enumeration cross-check
//!
//! Where a claim is small enough to enumerate (within the claim's work cap, see
//! [`SweepConfig::enum_work_cap`]), the same claim is also enumerated on each mutant and must
//! agree with the SAT verdict, exactly as [`crate::prove`] requires of the original (VER18 7.4).
//! A disagreement is an engine fault (`HW08`), reported as a survivor, never absorbed.

use crate::claim::{Claim, Kind, SpecIo};
use crate::domain::{BvDomain, DomainFault, Symbolic};
use crate::enumerate::{enum_work, enumerate};
use crate::error::{echo, Code, Failure};
use crate::eval::broadcast;
use crate::induct::instantiate_both;
use crate::limits::Limits;
use crate::miter::{cone_reach, ensure_same_domain, predicate_edge, Miter};
use crate::mutate::{apply, catalogue, reset_network_candidates, Mutation};
use crate::prove::{check_checker_size, check_nonvacuity, check_shape, replayed_counterexample};
use crate::solve::{judge, solve_cnf, Evidence, Judged};
use bit_blaster::aig::Edge;
use bit_blaster::bv::BitVec;
use cdcl_sat::write_dimacs;
use hnl_aig::{import, CutAig};
use hnl_flat::FlatNetlist;
use std::fmt::Write as _;

/// The most mutants one sweep will make: a bigger catalogue is refused (`HW01`), because a sweep
/// that silently covered only a prefix would report a score about something else. A design this
/// big is **not swept**, and the caller says so.
pub const MAX_MUTANTS: usize = 1 << 16;

/// The default cap on the work of one enumeration cross-check (see [`enum_work`]): 2^20 units,
/// about a millisecond per enumeration in a release build.
///
/// It is small on purpose. A sweep runs every claim on every mutant, so an enumeration costs its
/// work *times the number of mutants times the number of claims*, and the SAT miter, which is the
/// evidence on a real instance, takes a fraction of a millisecond. Measured on the real 640 x 480
/// `vga-timing` instance (21 AIG input bits, 524 mutants): enumerating at a 2^24 cap took 69 s in
/// a release build; the SAT solves of the whole sweep took half a second. So the small twin
/// instances (ING05 2.8: the twin carries the enumerated sweep) are enumerated and the real
/// instance is swept by SAT alone.
pub const DEFAULT_ENUM_WORK_CAP: u64 = 1 << 20;

/// What a sweep runs with.
#[derive(Clone, Debug)]
pub struct SweepConfig {
    /// The solver and checker budgets of every miter in the sweep (the route budget).
    pub limits: Limits,
    /// Enumerate a claim on a mutant as well as solve it, when the enumeration costs at most this
    /// much work ([`enum_work`]); `0` never enumerates. The cap is a deterministic work count,
    /// not a clock.
    pub enum_work_cap: u64,
}

impl Default for SweepConfig {
    fn default() -> SweepConfig {
        SweepConfig {
            limits: Limits::default(),
            enum_work_cap: DEFAULT_ENUM_WORK_CAP,
        }
    }
}

/// How far an equivalence extends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The mutant equals the original on **every** input and state: a redundant edit.
    Everywhere,
    /// The mutant equals the original only where the claim's `Env` and `Inv` hold: it differs
    /// somewhere the claim says nothing about.
    UnderEnvInv,
}

/// A miter between mutant and original that was UNSAT with an accepted DRAT certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquivProof {
    /// The id of the claim whose `Env` and `Inv` were the constraints of the miter.
    pub claim: String,
    /// The solve's evidence (conflicts, checker work, the certificate id).
    pub evidence: Evidence,
}

/// What became of one mutant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// A claim failed on the mutant, with a counterexample that replayed on two engines.
    Killed {
        /// The claim that failed.
        claim: String,
        /// The compared groups that disagreed at the counterexample.
        groups: Vec<String>,
    },
    /// Every claim held, and the mutant is the same machine as the original under the claim's
    /// `Env` and `Inv` (the miter is UNSAT, its DRAT certificate accepted).
    Equivalent {
        /// How far the equivalence extends.
        scope: Scope,
        /// One entry per constraint set checked.
        proofs: Vec<EquivProof>,
    },
    /// Not killed and not shown equivalent: the gate fails.
    Survivor {
        /// Why, in one line (`differs: ...` with a witness, or `undecided: ...`).
        reason: String,
    },
}

/// One mutant and its class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutantResult {
    /// The edit.
    pub mutation: Mutation,
    /// The catalogue name of the edit ([`Mutation::name`]).
    pub name: &'static str,
    /// The class.
    pub class: Class,
}

/// A count per catalogue name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    /// The catalogue name (`Stuck`, ...); `all` for the total row.
    pub name: &'static str,
    /// Mutants of this name.
    pub total: usize,
    /// Killed.
    pub killed: usize,
    /// Equivalent (checked).
    pub equivalent: usize,
    /// Survivors.
    pub survivors: usize,
}

impl Score {
    /// `killed / (total - equivalent)` in tenths of a percent (`1000` is 100.0%), or `None` when
    /// nothing is left to kill (every mutant of this name was equivalent, or there is none).
    pub fn per_mille(&self) -> Option<u32> {
        let live = self.total - self.equivalent;
        (live > 0).then(|| (self.killed * 1000 / live) as u32)
    }
}

/// The finished sweep of one netlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SweepReport {
    /// The module swept.
    pub module: String,
    /// The ids of the claims the mutants were run against.
    pub claims: Vec<String>,
    /// Claims given to the sweep that it cannot run (a kind that is not a miter, with the
    /// reason): the sweep says so instead of dropping them silently.
    pub skipped: Vec<(String, String)>,
    /// Every mutant, in catalogue order.
    pub mutants: Vec<MutantResult>,
}

/// The catalogue names a sweep reports, in order.
pub const NAMES: [&str; 6] = [
    "Sibling",
    "MuxSwap",
    "FlopSibling",
    "ResetNetwork",
    "Invert",
    "Stuck",
];

impl SweepReport {
    /// The score of one catalogue name, `all` for the total.
    pub fn score(&self, name: &str) -> Score {
        let mut s = Score {
            name: NAMES.iter().copied().find(|n| *n == name).unwrap_or("all"),
            total: 0,
            killed: 0,
            equivalent: 0,
            survivors: 0,
        };
        for m in self
            .mutants
            .iter()
            .filter(|m| s.name == "all" || m.name == s.name)
        {
            s.total += 1;
            match m.class {
                Class::Killed { .. } => s.killed += 1,
                Class::Equivalent { .. } => s.equivalent += 1,
                Class::Survivor { .. } => s.survivors += 1,
            }
        }
        s
    }

    /// The score of every catalogue name that occurs, then the total.
    pub fn scores(&self) -> Vec<Score> {
        let mut out: Vec<Score> = NAMES
            .iter()
            .map(|n| self.score(n))
            .filter(|s| s.total > 0)
            .collect();
        out.push(self.score("all"));
        out
    }

    /// The survivors, as `(description, reason)`.
    pub fn survivors(&self) -> Vec<(String, String)> {
        self.mutants
            .iter()
            .filter_map(|m| match &m.class {
                Class::Survivor { reason } => Some((format!("{:?}", m.mutation), reason.clone())),
                _ => None,
            })
            .collect()
    }

    /// How many equivalent mutants are equivalent only under the claim's `Env` and `Inv`.
    pub fn equivalent_under_constraints_only(&self) -> usize {
        self.mutants
            .iter()
            .filter(|m| {
                matches!(
                    m.class,
                    Class::Equivalent {
                        scope: Scope::UnderEnvInv,
                        ..
                    }
                )
            })
            .count()
    }

    /// The gate: at least one mutant, every one killed or equivalent. A sweep with nothing to
    /// sweep does not pass.
    pub fn passes(&self) -> bool {
        !self.mutants.is_empty()
            && self
                .mutants
                .iter()
                .all(|m| !matches!(m.class, Class::Survivor { .. }))
    }

    /// The lines a report prints: the total, then one line per catalogue name, then the survivors.
    /// No wall-clock figure (a sweep's result does not depend on one).
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let all = self.score("all");
        out.push(format!(
            "sweep {}: {} mutants against {} claim(s): {} killed, {} equivalent ({} only under Env/Inv), {} survivors, score {}",
            self.module,
            all.total,
            self.claims.len(),
            all.killed,
            all.equivalent,
            self.equivalent_under_constraints_only(),
            all.survivors,
            percent(&all)
        ));
        for s in self.scores() {
            if s.name != "all" {
                out.push(format!(
                    "  {:<13} {:>5} mutants {:>5} killed {:>4} equivalent {:>3} survivors  score {}",
                    s.name,
                    s.total,
                    s.killed,
                    s.equivalent,
                    s.survivors,
                    percent(&s)
                ));
            }
        }
        for (claim, why) in &self.skipped {
            out.push(format!("  not swept: claim {claim}: {why}"));
        }
        for (m, why) in self.survivors() {
            out.push(format!("  SURVIVOR {m}: {why}"));
        }
        out
    }
}

/// `k/n (xx.x%)`-style score text; `n/a` when nothing is left to kill.
fn percent(s: &Score) -> String {
    match s.per_mille() {
        Some(p) => format!(
            "{}/{} ({}.{}%)",
            s.killed,
            s.total - s.equivalent,
            p / 10,
            p % 10
        ),
        None => "n/a (nothing to kill)".to_string(),
    }
}

/// What a check made of one mutant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detected {
    /// A claim failed.
    Killed {
        /// The claim.
        claim: String,
        /// The groups that disagreed.
        groups: Vec<String>,
    },
    /// Every claim held.
    Passed,
}

fn hw(code: Code, message: impl Into<String>) -> Failure {
    Failure::finding(code, message)
}

/// The answer of one claim on one netlist.
enum Outcome {
    Holds,
    Fails(Vec<String>),
}

/// Run one claim on a (mutant) netlist: the claim's obligation is one CNF, solved under the
/// budget; UNSAT must carry an accepted DRAT, SAT must replay. Enumerated as well, where the
/// work is under the cap, and the two must agree. This is [`crate::prove`] without the controls
/// and without a row: a mutant is not a design anyone cites.
fn run_claim(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &CutAig,
    cfg: &SweepConfig,
) -> Result<Outcome, Failure> {
    check_shape(claim, cut, &cfg.limits)?;
    let miter = Miter::build(claim, cut, None, &cfg.limits)?;
    let enc = miter.encode(true);
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, cfg.limits.max_conflicts, true);
    let outcome = match judge(&enc.cnf, &out, &cfg.limits)? {
        Judged::Holds(_) => Outcome::Holds,
        Judged::Model(model) => {
            match replayed_counterexample(claim, net, cut, &miter, &enc, &model) {
                Failure::Counterexample(c) => Outcome::Fails(c.groups),
                other => return Err(other),
            }
        }
    };
    let bits = cut.i.len() + cut.s.len();
    let enumerable = bits <= cfg.limits.enum_bits as usize
        && enum_work(cut, claim.native.is_some()) <= cfg.enum_work_cap;
    if enumerable {
        let r = enumerate(claim, cut, cfg.limits.enum_bits, None, None)?;
        let sat_fails = matches!(outcome, Outcome::Fails(_));
        if sat_fails != (r.failing != 0) {
            return Err(hw(
                Code::Hw08,
                format!(
                    "the SAT miter says {} and the enumeration found {} failing patterns of {}: the engine disagrees with itself",
                    if sat_fails { "fails" } else { "holds" },
                    r.failing,
                    r.cases
                ),
            ));
        }
    }
    Ok(outcome)
}

/// The engine's own check of a netlist against `claims`: every `comb-equiv` and `step-equiv`
/// claim is run on it (SAT miter, DRAT checked, counterexample replayed, enumeration
/// cross-checked where small); the first claim that fails kills it. This is what [`sweep`] calls on
/// each mutant, public so a caller of [`sweep_with`] can wrap it (a check that is blind to one
/// edit, a check with an extra condition). Claims of another kind are not run.
pub fn check_claims(
    claims: &[&Claim<'_>],
    net: &FlatNetlist,
    cfg: &SweepConfig,
) -> Result<Detected, Failure> {
    let cut = import_net(net)?;
    for claim in claims
        .iter()
        .filter(|c| matches!(c.kind, Kind::Comb | Kind::Step))
    {
        if let Outcome::Fails(groups) = run_claim(claim, net, &cut, cfg)? {
            return Ok(Detected::Killed {
                claim: claim.id.clone(),
                groups,
            });
        }
    }
    Ok(Detected::Passed)
}

/// The claims a sweep can run, and the ones it cannot (with the reason). A miter claim is a
/// `comb-equiv` or a `step-equiv`; a `reset`, `invariant`, `bmc` or `refine` claim is a different
/// obligation (about the transition function, not a comparison with a specification), and the
/// claims that matter for a mutant (the step claims, which compare every output and every
/// next-state bit) already cover what those say about it.
fn sweepable<'c, 'a>(claims: &'c [&'c Claim<'a>]) -> (Vec<&'c Claim<'a>>, Vec<(String, String)>) {
    let mut run = Vec::new();
    let mut skipped = Vec::new();
    for c in claims {
        if matches!(c.kind, Kind::Comb | Kind::Step) {
            run.push(*c);
        } else {
            skipped.push((
                c.id.clone(),
                format!(
                    "a {:?} claim is not a miter against a specification; the sweep runs comb-equiv and step-equiv claims",
                    c.kind
                ),
            ));
        }
    }
    (run, skipped)
}

/// Whether a claim states no constraint at all (no `Env`, no `Inv`).
fn unconstrained(c: &Claim<'_>) -> bool {
    c.env.is_none() && c.invs.is_empty()
}

/// The claims whose `Env` and `Inv` the equivalence miters are built under, deduplicated by the
/// constraint ids; an unconstrained claim stands for them all (equal everywhere implies equal
/// under any constraint).
fn constraint_sets<'c, 'a>(claims: &[&'c Claim<'a>]) -> Vec<&'c Claim<'a>> {
    if let Some(c) = claims.iter().find(|c| unconstrained(c)) {
        return vec![*c];
    }
    let key = |c: &Claim<'_>| {
        (
            c.env.as_ref().map(|e| e.id.clone()),
            c.invs.iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
        )
    };
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for c in claims {
        let k = key(c);
        if !seen.contains(&k) {
            seen.push(k);
            out.push(*c);
        }
    }
    out
}

/// Whether two cuts have the same shape: the same primary inputs, state, outputs and next-state
/// bits, so one can be read as an edit of the other.
fn same_shape(a: &CutAig, b: &CutAig) -> bool {
    a.i.len() == b.i.len()
        && a.s.len() == b.s.len()
        && a.o.len() == b.o.len()
        && a.d.len() == b.d.len()
        && a.input_ports.len() == b.input_ports.len()
}

/// The miter of `mutant` against `original`, under the `Env` and `Inv` of `claim`.
///
/// ```text
///   inputs i, state s   (the mutant cut's AIG inputs, shared)
///        |
///        +--> mutant cut     o(s,i), d(s,i)   ---\
///        |                                         XOR bitwise, OR all --> Bad
///        +--> original cut, copied into the same graph on the same i and s   ---/
///
///   CNF = Env(i) and Inv(s) and Bad          (the claim's own predicates, as constraints)
/// ```
///
/// Both outputs and **every** next-state bit are compared, so equivalence here is the same
/// machine, not only the same pins. The predicates are the claim's, run against this graph
/// exactly as the claim's own miter runs them (cone checks included).
fn equivalence_miter(
    original: &CutAig,
    mutant: &CutAig,
    claim: &Claim<'_>,
    limits: &Limits,
) -> Result<Miter, Failure> {
    if !same_shape(original, mutant) {
        return Err(hw(
            Code::Hw10,
            "the mutant and the original do not have the same ports and state: not an edit of it",
        ));
    }
    let (n_i, n_s) = (mutant.i.len(), mutant.s.len());
    let mut sym = Symbolic::new(mutant.aig.clone(), limits.max_ands);
    let sym_id = sym.id();
    let (o_orig, d_orig) = instantiate_both(sym.aig_mut(), original, &mutant.i, &mutant.s);
    let io = SpecIo {
        inputs: mutant
            .input_ports
            .iter()
            .map(|p| p.bits.clone())
            .collect::<Vec<BitVec>>(),
        state: BitVec {
            bits: mutant.s.clone(),
        },
    };
    let env = predicate_edge(
        &mut sym,
        sym_id,
        claim.env.as_ref().map(|c| &c.sym),
        &io,
        "environment",
    )?;
    let mut inv_parts: Vec<Edge> = Vec::new();
    for c in &claim.invs {
        if let Some(e) = predicate_edge(&mut sym, sym_id, Some(&c.sym), &io, "invariant")? {
            inv_parts.push(e);
        }
    }
    let inv = (!inv_parts.is_empty()).then(|| sym.aig_mut().and_all(&inv_parts));
    if let Some(f) = sym.fault() {
        return Err(match f {
            DomainFault::TooLarge { .. } => hw(
                Code::Hw01,
                format!("the equivalence miter is over its size budget: {f}"),
            ),
            _ => hw(
                Code::Hw10,
                format!("a predicate misused a bit-vector operation: {f}"),
            ),
        });
    }
    if let Some(e) = env {
        if cone_reach(sym.aig(), e, n_i).1 {
            return Err(hw(
                Code::Hw10,
                "the environment predicate reads a state bit; a state constraint enters only through an established invariant",
            ));
        }
    }
    for &e in &inv_parts {
        if cone_reach(sym.aig(), e, n_i).0 {
            return Err(hw(
                Code::Hw10,
                "the invariant predicate reads a primary input bit; an input constraint belongs to the environment",
            ));
        }
    }
    let mut diffs: Vec<Edge> = Vec::new();
    for (&a, &b) in mutant.o.iter().zip(&o_orig) {
        diffs.push(sym.aig_mut().xor(a, b));
    }
    for (&a, &b) in mutant.d.iter().zip(&d_orig) {
        diffs.push(sym.aig_mut().xor(a, b));
    }
    let bad = sym.aig_mut().or_all(&diffs);
    ensure_same_domain(&sym, sym_id)?;
    let aig = sym.into_aig();
    if aig.num_ands() > limits.max_ands {
        return Err(hw(
            Code::Hw01,
            format!(
                "the equivalence miter has {} AND nodes, over the budget {}",
                aig.num_ands(),
                limits.max_ands
            ),
        ));
    }
    Ok(Miter {
        aig,
        bad,
        env,
        inv,
        inv_parts,
        rst: None,
        spec: Vec::new(),
        n_i,
        n_s,
    })
}

/// A point at which a mutant and the original differ (inside the claim's `Env` and `Inv`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The primary input bits.
    pub i: Vec<bool>,
    /// The state bits.
    pub s: Vec<bool>,
    /// Whether some output pin differs there.
    pub outputs: bool,
    /// Whether some next-state bit differs there.
    pub next_state: bool,
}

/// The answer of [`equivalent_under`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Equivalence {
    /// UNSAT, the DRAT certificate accepted: the same machine under the claim's `Env` and `Inv`.
    Equivalent(Evidence),
    /// SAT: they differ at a point inside the claim's constraints, replayed on both cuts.
    Differs(Difference),
}

/// Are `mutant` and `original` the same machine on the inputs and states `claim` is about?
///
/// The miter carries the claim's `Env` and `Inv`; UNSAT must come with a DRAT certificate the
/// independent checker accepts ([`Equivalence::Equivalent`]); SAT is replayed on both netlists'
/// cuts and must really differ there, inside the constraints ([`Equivalence::Differs`]). No
/// verdict inside the budget, a rejected certificate, a mismatched shape: an `Err`, never a pass.
/// A claim with no constraint asks for equivalence everywhere.
pub fn equivalent_under(
    original: &FlatNetlist,
    mutant: &FlatNetlist,
    claim: &Claim<'_>,
    limits: &Limits,
) -> Result<Equivalence, Failure> {
    limits.validate()?;
    equivalent_cuts(&import_net(original)?, &import_net(mutant)?, claim, limits)
}

fn import_net(net: &FlatNetlist) -> Result<CutAig, Failure> {
    import(net).map_err(|e| {
        hw(
            Code::Hw01,
            format!("the netlist cannot be imported: {}", echo(&e.to_string())),
        )
    })
}

/// The text of an accepted equivalence certificate: the CNF in DIMACS and the DRAT proof, so an
/// independent run of `drat-check` can re-check them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// The CNF of the equivalence miter (`Env`, `Inv`, `Bad`), DIMACS.
    pub dimacs: String,
    /// The DRAT proof of its unsatisfiability.
    pub drat: String,
}

/// What the equivalence solve found, with the certificate text when it was UNSAT.
enum Solved {
    Equal(Evidence, Certificate),
    Differs(Difference),
}

fn solve_equivalence(
    original: &CutAig,
    mutant: &CutAig,
    claim: &Claim<'_>,
    limits: &Limits,
) -> Result<Solved, Failure> {
    let miter = equivalence_miter(original, mutant, claim, limits)?;
    let enc = miter.encode(true);
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, limits.max_conflicts, true);
    match judge(&enc.cnf, &out, limits)? {
        Judged::Holds(ev) => {
            let cert = Certificate {
                dimacs: write_dimacs(&enc.cnf),
                drat: out.drat.clone().unwrap_or_default(),
            };
            Ok(Solved::Equal(ev, cert))
        }
        Judged::Model(model) => {
            let (i, s) = miter.decode(&enc, &model);
            // The model must satisfy the constraints on the graph it was encoded from, and the
            // two cuts, run on their own, must disagree there.
            let all: Vec<bool> = i.iter().chain(&s).copied().collect();
            let constrained = [miter.env, miter.inv]
                .into_iter()
                .flatten()
                .all(|e| miter.aig.eval(e, &all));
            let step = |c: &CutAig| c.step64(&broadcast(&i), &broadcast(&s));
            let (a, b) = (
                step(original).map_err(|e| Failure::Internal(format!("{e:?}")))?,
                step(mutant).map_err(|e| Failure::Internal(format!("{e:?}")))?,
            );
            let outputs = a.o.iter().zip(&b.o).any(|(x, y)| (x ^ y) & 1 == 1);
            let next_state = a.d.iter().zip(&b.d).any(|(x, y)| (x ^ y) & 1 == 1);
            if !constrained || !(outputs || next_state) {
                return Err(Failure::Internal(
                    "the equivalence miter's counterexample does not replay: the cuts agree at the decoded point, or it violates the claim's constraints"
                        .to_string(),
                ));
            }
            Ok(Solved::Differs(Difference {
                i,
                s,
                outputs,
                next_state,
            }))
        }
    }
}

fn equivalent_cuts(
    original: &CutAig,
    mutant: &CutAig,
    claim: &Claim<'_>,
    limits: &Limits,
) -> Result<Equivalence, Failure> {
    Ok(match solve_equivalence(original, mutant, claim, limits)? {
        Solved::Equal(ev, _) => Equivalence::Equivalent(ev),
        Solved::Differs(d) => Equivalence::Differs(d),
    })
}

/// The certificate behind an [`Equivalence::Equivalent`] answer, as text: `Ok(Some(..))` when
/// `mutant` is equivalent to `original` under `claim`'s `Env` and `Inv` (the engine has already
/// run `drat-check` on it; a caller can run it again, independently), `Ok(None)` when they
/// differ. Same refusals as [`equivalent_under`].
pub fn equivalence_certificate(
    original: &FlatNetlist,
    mutant: &FlatNetlist,
    claim: &Claim<'_>,
    limits: &Limits,
) -> Result<Option<Certificate>, Failure> {
    limits.validate()?;
    let (o, m) = (import_net(original)?, import_net(mutant)?);
    Ok(match solve_equivalence(&o, &m, claim, limits)? {
        Solved::Equal(_, cert) => Some(cert),
        Solved::Differs(_) => None,
    })
}

/// Sweep `net` against `claims` with the engine's own check: each mutant is run through every
/// `comb-equiv` and `step-equiv` claim ([`check_claims`] is [`crate::prove`] without controls).
/// See the module documentation for the classes and the gate.
///
/// `Err` means the sweep could not be run honestly: no sweepable claim, a claim that does not
/// hold on the unmutated netlist, a constraint set that is vacuous (`HW07`), a catalogue over
/// [`MAX_MUTANTS`] (`HW01`). Those are never reported as a clean sweep.
pub fn sweep(
    net: &FlatNetlist,
    claims: &[&Claim<'_>],
    cfg: &SweepConfig,
) -> Result<SweepReport, Failure> {
    let (run, _) = sweepable(claims);
    sweep_with(net, claims, cfg, |n, _| check_claims(&run, n, cfg))
}

/// [`sweep`] with a caller-supplied check in place of the engine's own: the old per-block
/// sabotage tests were exactly this, a function from a netlist to "caught or not". `check` is
/// called on the unmutated netlist first (the `Identity` control: it must say [`Detected::Passed`])
/// and then once per mutant. The `claims` give the sweep their `Env` and `Inv` for the equivalence
/// miters and must contain at least one sweepable claim.
pub fn sweep_with<F>(
    net: &FlatNetlist,
    claims: &[&Claim<'_>],
    cfg: &SweepConfig,
    mut check: F,
) -> Result<SweepReport, Failure>
where
    F: FnMut(&FlatNetlist, &Mutation) -> Result<Detected, Failure>,
{
    cfg.limits.validate()?;
    let (run, skipped) = sweepable(claims);
    if run.is_empty() {
        return Err(hw(
            Code::Hw10,
            "there is no comb-equiv or step-equiv claim to sweep: a sweep with nothing to run is not a clean sweep",
        ));
    }
    // The control: the unmutated design passes, or there is nothing to compare mutants with.
    match check(net, &Mutation::Identity)? {
        Detected::Passed => {}
        Detected::Killed { claim, .. } => {
            return Err(hw(
                Code::Hw10,
                format!("claim {claim} does not hold on the unmutated netlist: a sweep of a design that fails its own claim says nothing"),
            ))
        }
    }
    let original = import_net(net)?;
    // An equivalence under a constraint nobody can satisfy is true of everything.
    let sets = constraint_sets(&run);
    for c in sets.iter().filter(|c| !unconstrained(c)) {
        let m = Miter::build(c, &original, None, &cfg.limits)?;
        check_nonvacuity(c, &original, &m, &cfg.limits)?;
    }
    let mut mutations = catalogue(net, MAX_MUTANTS);
    if mutations.len() >= MAX_MUTANTS {
        return Err(hw(
            Code::Hw01,
            format!(
                "the catalogue has at least {MAX_MUTANTS} edits: too many to sweep, so this netlist is not swept"
            ),
        ));
    }
    let all_flops = vec![true; net.flops.len()];
    mutations.extend(reset_network_candidates(net, &all_flops));
    let mut mutants = Vec::with_capacity(mutations.len());
    for mutation in mutations {
        let class = classify(net, &original, &mutation, &sets, cfg, &mut check);
        mutants.push(MutantResult {
            name: mutation.name(),
            mutation,
            class,
        });
    }
    Ok(SweepReport {
        module: net.top.clone(),
        claims: run.iter().map(|c| c.id.clone()).collect(),
        skipped,
        mutants,
    })
}

/// Make the mutant, check it, and if it passed, look for the equivalence.
fn classify<F>(
    net: &FlatNetlist,
    original: &CutAig,
    mutation: &Mutation,
    sets: &[&Claim<'_>],
    cfg: &SweepConfig,
    check: &mut F,
) -> Class
where
    F: FnMut(&FlatNetlist, &Mutation) -> Result<Detected, Failure>,
{
    let undecided = |what: &str, f: Failure| Class::Survivor {
        reason: format!("undecided: {what}: {}", echo(&f.to_string())),
    };
    let Some(mutant) = apply(net, mutation) else {
        return Class::Survivor {
            reason: "undecided: the catalogue offered an edit that cannot be applied".to_string(),
        };
    };
    match check(&mutant, mutation) {
        Err(f) => return undecided("the check", f),
        Ok(Detected::Killed { claim, groups }) => return Class::Killed { claim, groups },
        Ok(Detected::Passed) => {}
    }
    let cut = match import(&mutant) {
        Ok(c) => c,
        Err(e) => {
            return Class::Survivor {
                reason: format!(
                    "undecided: the mutant cannot be imported: {}",
                    echo(&e.to_string())
                ),
            }
        }
    };
    let mut proofs = Vec::new();
    for claim in sets {
        match equivalent_cuts(original, &cut, claim, &cfg.limits) {
            Ok(Equivalence::Equivalent(evidence)) => proofs.push(EquivProof {
                claim: claim.id.clone(),
                evidence,
            }),
            Ok(Equivalence::Differs(d)) => {
                let mut why = String::from("differs from the original inside the claim's Env/Inv");
                let _ = write!(
                    why,
                    " (claim {}: outputs {}, next state {}; the claims did not catch it)",
                    claim.id, d.outputs, d.next_state
                );
                return Class::Survivor { reason: why };
            }
            Err(f) => return undecided("the equivalence miter", f),
        }
    }
    let scope = if sets.iter().all(|c| unconstrained(c)) {
        Scope::Everywhere
    } else {
        Scope::UnderEnvInv
    };
    Class::Equivalent { scope, proofs }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(total: usize, killed: usize, equivalent: usize) -> Score {
        Score {
            name: "Stuck",
            total,
            killed,
            equivalent,
            survivors: total - killed - equivalent,
        }
    }

    #[test]
    fn a_score_is_killed_over_what_is_left_to_kill() {
        assert_eq!(score(10, 8, 2).per_mille(), Some(1000));
        assert_eq!(score(10, 6, 2).per_mille(), Some(750));
        assert_eq!(score(3, 0, 3).per_mille(), None);
        assert_eq!(score(0, 0, 0).per_mille(), None);
        assert_eq!(percent(&score(10, 6, 2)), "6/8 (75.0%)");
        assert_eq!(percent(&score(3, 0, 3)), "n/a (nothing to kill)");
    }
}
