//! # Controls: a claim that cannot say "no" is not evidence (VER18 section 7)
//!
//! Every UNSAT obligation has a control: a deliberately broken variant of the *same*
//! obligation, built by the *same* code (the same miter builder, the same Tseitin encoding,
//! the same solver with proof logging, the same judge) that MUST be SAT. A control that is
//! UNSAT means the obligation proved nothing (the miter, the constraints or the property is
//! vacuous) and the run fails (`HW06`).
//!
//! ## The first-kill control (7.2 rules 1, 2, 3, 4)
//!
//! Candidates from [`catalogue`](crate::mutate::catalogue) are tried in order. A candidate:
//!
//! ```text
//!   UNSAT (DRAT accepted)  survivor: redundant logic or an under-specified claim; not a
//!                          failure, listed in the uncommitted report
//!   Unknown                HW05, never skipped (skipping on a budget would make the recorded
//!                          index depend on the solver)
//!   SAT                    must REPLAY, or the run fails (HW06):
//!        (a) the model satisfies the control's CNF (plain re-evaluation, judge)
//!        (b) the MUTANT netlist and the specification disagree at the model, and the
//!            constraints hold there (AIG evaluator + concrete specification)
//!        (d) the UNMUTATED netlist and the specification agree at the model: the
//!            disagreement is caused by the mutation, not by the harness
//! ```
//!
//! The control is the first candidate that is SAT; its index is recorded. If none of the first
//! `max_candidates` (256) is SAT, or there is no candidate at all, the run fails (`HW06`).
//! A UNSAT candidate's proof is checked too: a rejected proof is `HW04`.
//!
//! (b) and (d) are each replayed twice: on the AIG evaluator and on `hnl_flat::Machine`, the
//! cycle model that shares no code with `hnl-aig` (`eval::machine_confirms`). The two must see
//! the same disagreement or the run is an internal error. The `hardware-vm` simulator (rule
//! 4(c)) is a later slice.
//!
//! ## One reference for what the claim's code built
//!
//! Every control rebuilds the miter, so it re-runs the claim's code: the specification, `Env`,
//! `Inv` and `Rst`, each exactly once per build (a block miter is one clock, so no build needs
//! any of them twice). Each rebuild's digests are compared with **one** reference,
//! [`PredicateDigests`], taken by the caller from the build the proof itself used (`prove`
//! passes its own miter's; a caller of this module alone gets one from
//! [`predicate_digests`]). Claim code that is one thing for the proof and another for a
//! control is `HW10`: the control would not be a control of the obligation that was proved.
//! The specification is part of the reference: a symbolic form that compared nothing in the
//! proof and something in the controls would otherwise buy a vacuous proof its controls.
//!
//! ## Per-conjunct controls (7.2 rule 2, "MUST")
//!
//! Beyond the first kill, *each compared group* (each output port, and `next-state` for a
//! step claim) gets a spec-side control: negate the spec's bits of that group. The miter must
//! be SAT, the model must replay, and it must violate **that group and no other**. The receipt
//! records `conj-controls k/n` and the run fails unless `k = n`: one control proves only that
//! *something* is compared, not that *each* thing is.
//!
//! What this is evidence of: that the miter builder reads each group and that the replay
//! agrees, nothing more. Once the miter is UNSAT and its constraints are witnessed, a negated
//! group is satisfiable by logic alone, so `k = n` on every emitted row; the control that
//! could have come out the other way is the netlist mutation.

use crate::claim::Claim;
use crate::error::{echo, Code, Failure};
use crate::eval::{groups, machine_confirms, point_eval};
use crate::limits::Limits;
use crate::miter::Miter;
pub use crate::miter::PredicateDigests;
use crate::mutate::{apply, Mutation};
use crate::solve::{judge, solve_cnf, Judged};
use hnl_aig::{import, CutAig};
use hnl_flat::FlatNetlist;

/// The first-kill control that came back SAT.
#[derive(Clone, Debug)]
pub struct ControlOutcome {
    /// The candidate's index in the tried list.
    pub index: usize,
    /// The mutation.
    pub mutation: Mutation,
    /// The mutated netlist, imported (enumeration calibrates against it).
    pub mutant: CutAig,
    /// The replayed model's primary inputs.
    pub i: Vec<bool>,
    /// The replayed model's state.
    pub s: Vec<bool>,
    /// The candidates before it that stayed UNSAT.
    pub survivors: Vec<(usize, Mutation)>,
}

/// The result of the per-group spec-side controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConjOutcome {
    /// Groups whose control was SAT, replayed and violated only that group.
    pub killed: usize,
    /// Groups with at least one bit.
    pub total: usize,
}

/// A replayed model: the primary-input bits and the state bits.
type Point = (Vec<bool>, Vec<bool>);

fn hw06(msg: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw06, msg)
}

/// One candidate: `Ok(None)` for a survivor (UNSAT, proof accepted), `Ok(Some((i, s)))` for a
/// SAT model that replayed.
fn attempt(
    claim: &Claim<'_>,
    (original_net, original): (&FlatNetlist, &CutAig),
    (mutant_net, mutant): (&FlatNetlist, &CutAig),
    flip: Option<usize>,
    reference: &PredicateDigests,
    limits: &Limits,
) -> Result<Option<Point>, Failure> {
    let miter = Miter::build(claim, mutant, flip, limits)?;
    if miter.predicates() != *reference {
        return Err(Failure::finding(
            Code::Hw10,
            "the specification, or the environment, invariant or reset predicate, changed between two builds of the same claim: the build of a control does not reproduce what the proof was about",
        ));
    }
    let enc = miter.encode(true);
    crate::prove::check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, limits.max_conflicts, true);
    match judge(&enc.cnf, &out, limits)? {
        Judged::Holds(_) => Ok(None),
        Judged::Model(model) => {
            let (i, s) = miter.decode(&enc, &model);
            // (b) the mutant (or the flipped spec) disagrees, constraints hold.
            let at_mutant = point_eval(claim, mutant, &i, &s, flip)?;
            if !at_mutant.ok {
                return Err(hw06("the control's model violates the constraints"));
            }
            if !at_mutant.any_bad() {
                return Err(hw06(
                    "the control is SAT but its model does not replay: the mutant and the specification agree there",
                ));
            }
            // The same disagreement must show on the independent cycle model.
            machine_confirms(
                "the control's model on the sabotaged side",
                claim,
                mutant_net,
                mutant,
                (&i, &s),
                flip,
                &at_mutant,
            )?;
            // (d) the unmutated netlist against the unflipped spec agrees.
            let at_original = point_eval(claim, original, &i, &s, None)?;
            machine_confirms(
                "the control's model on the unmutated netlist",
                claim,
                original_net,
                original,
                (&i, &s),
                None,
                &at_original,
            )?;
            if at_original.any_bad() {
                return Err(hw06(
                    "the unmutated netlist also disagrees at the control's model: the mutation did not cause it",
                ));
            }
            // For a spec flip, (b) and (d) together say the model violates exactly the flipped
            // group: the unflipped spec agrees everywhere, the flip changes only that group.
            Ok(Some((i, s)))
        }
    }
}

/// The predicate digests of `claim` built against `cut`: the reference a caller of
/// [`first_kill`] or [`conj_controls`] hands in when it has no proof build of its own.
/// (`prove` does not call this: it passes the digests of the miter it solved.)
pub fn predicate_digests(
    claim: &Claim<'_>,
    cut: &CutAig,
    limits: &Limits,
) -> Result<PredicateDigests, Failure> {
    Ok(Miter::build(claim, cut, None, limits)?.predicates())
}

/// Run the candidates in order and return the first that is SAT and replays. `reference` is
/// the predicate digests every candidate's miter must reproduce (see the module docs).
pub fn first_kill(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    original: &CutAig,
    candidates: &[Mutation],
    reference: &PredicateDigests,
    limits: &Limits,
) -> Result<ControlOutcome, Failure> {
    let mut survivors = Vec::new();
    for (index, m) in candidates.iter().enumerate().take(limits.max_candidates) {
        let Some(mutant_net) = apply(net, m) else {
            // A candidate with no netlist edit is a mistake of the caller (a spec flip given
            // to the netlist control), not something to skip silently.
            return Err(hw06(format!(
                "candidate {index} ({}) is not a netlist edit",
                m.id()
            )));
        };
        let mutant = import(&mutant_net).map_err(|e| {
            hw06(format!(
                "candidate {index} ({}) is not a valid netlist: {}",
                m.id(),
                echo(&e.to_string())
            ))
        })?;
        if mutant.i.len() != original.i.len() || mutant.s.len() != original.s.len() {
            return Err(hw06(format!(
                "candidate {index} ({}) changed the interface",
                m.id()
            )));
        }
        let found = attempt(
            claim,
            (net, original),
            (&mutant_net, &mutant),
            None,
            reference,
            limits,
        )?;
        if let Some((i, s)) = found {
            return Ok(ControlOutcome {
                index,
                mutation: m.clone(),
                mutant,
                i,
                s,
                survivors,
            });
        }
        survivors.push((index, m.clone()));
    }
    Err(hw06(format!(
        "no control: none of the {} candidate mutations in the cone of the compared bits made the miter SAT",
        candidates.len().min(limits.max_candidates)
    )))
}

/// The per-group spec-side controls. Fails (`HW06`) on the first group whose control is not
/// SAT-and-replayed, so a returned `killed` always equals `total`; the struct is what the
/// receipt prints. `reference` is as for [`first_kill`].
pub fn conj_controls(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &CutAig,
    reference: &PredicateDigests,
    limits: &Limits,
) -> Result<ConjOutcome, Failure> {
    let g = groups(cut, claim.kind);
    let mut killed = 0;
    let mut total = 0;
    for (k, (name, width)) in g.iter().enumerate() {
        if *width == 0 {
            continue;
        }
        total += 1;
        match attempt(claim, (net, cut), (net, cut), Some(k), reference, limits)? {
            Some(_) => killed += 1,
            None => {
                return Err(hw06(format!(
                    "the control for compared group {} is UNSAT: that group is not really compared (vacuous miter)",
                    echo(name)
                )))
            }
        }
    }
    Ok(ConjOutcome { killed, total })
}
