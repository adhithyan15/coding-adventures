//! # `prove`: one claim, one netlist, the whole pipeline (VER18 sections 5.1, 5.2, 6, 7)
//!
//! ```text
//!   FlatNetlist --hnl_aig::import--> CutAig                                   HW01 on refusal
//!        |
//!        +--> shape checks (comb has no flops, step has some)                  HW10
//!        +--> Miter::build  (env/inv cones checked: HW10)                      HW01 if too big
//!        +--> non-vacuity: CNF of Env and Inv alone is SAT, model replayed     HW07, HW05
//!        +--> CNF = Env, Inv, Bad (one CNF, no assumptions)
//!        +--> solve (conflict budget) -> judge:
//!                 UNSAT + accepted DRAT  -> holds
//!                 SAT                    -> decode, REPLAY -> HW03 (or internal error)
//!                 Unknown / over budget  -> HW05          rejected DRAT -> HW04
//!        +--> enumeration, if n <= enum_bits: must agree with SAT              HW08
//!        +--> first-kill control (netlist mutation) must be SAT and replay     HW06
//!        |       and, if enumerable, enumeration must agree on it too          HW08
//!        +--> per-group spec-side controls: all must be killed                 HW06
//!        v
//!   Report { rows (one per obligation), uncommitted evidence }
//! ```
//!
//! A `reset`, `invariant` or `bmc` claim takes the same road through `induct::prove_transition`
//! (one obligation per row, each with its own CNF, controls and replays) and returns several
//! rows in `Report::rows`.
//!
//! **The only `Ok` is "every gate above passed".** There is no path that returns rows after a
//! SAT, an `Unknown`, a rejected proof, an unsatisfiable constraint set or a failed control.
//!
//! ## Row identities
//!
//! A claim with id `X` produces `X/miter` (method `sat-drat`) and, when the block is small
//! enough to enumerate, `X/exhaustive` (method `enumerated`), per VER18 8.5. `module-sha` is
//! the digest of the HNLF the claim ran on: a claim that runs directly on its block's own
//! HNLF file has `module-sha` equal to `netlist`.
//!
//! ## What "calibrated" means (VER18 7.4)
//!
//! Where both enumeration and SAT can run they must agree, on the original (both say "holds")
//! and on the chosen control (both say "fails", and the SAT model is among the failing
//! patterns enumeration found). [`calibrate`] is this check on its own.

use crate::claim::{Claim, Kind};
use crate::enumerate::{enum_work, enumerate, EnumResult};
use crate::error::{echo, Code, Counterexample, Failure};
use crate::eval::{machine_confirms, point_eval};
use crate::labels::{
    label_sat_collapsed, CollapseReason, LABEL_ENUM_FULL, LABEL_ENUM_RESTRICTED, LABEL_SAT_DRAT,
};
use crate::limits::{Limits, MAX_ENUM_WORK};
use crate::miter::{group_names, Encoded, Miter};
use crate::mutate::{catalogue, Mutation};
use crate::receipt::{Collapsed, ControlKind, Method, Row, RowKind, RowVerdict};
use crate::solve::{
    judge, model_satisfies, propagation_refutes, solve_cnf, Evidence, Judged, Verdict,
};
use crate::system::TransitionSystem;
use bit_blaster::aig::{Aig, Edge};
use cdcl_sat::{write_dimacs, Cnf};
use coding_adventures_sha256::sha256_hex;
use hnl_aig::{import, CutAig};
use hnl_flat::FlatNetlist;

/// What a run learned that is **not committed** (VER18 8.1): printed, gated, never compared.
#[derive(Clone, Debug)]
pub struct Uncommitted {
    /// The solve's evidence: conflicts, `check_work`, certificate id. For a claim with
    /// several rows (an invariant), the first row's; see `rows`.
    pub evidence: Evidence,
    /// The first-kill control: its catalogue id and a description.
    pub control: String,
    /// Candidates before the control that stayed UNSAT (redundant logic).
    pub survivors: Vec<String>,
    /// Replay notes (which engines confirmed what).
    pub notes: Vec<String>,
    /// The same three things for **every** obligation of a transition claim (`reset`,
    /// `invariant`, `bmc`), in row order. Empty for `comb-equiv` and `step-equiv`.
    pub rows: Vec<RowEvidence>,
}

/// What one obligation of a transition claim learned that is not committed.
#[derive(Clone, Debug)]
pub struct RowEvidence {
    /// The row id.
    pub id: String,
    /// The solve's evidence.
    pub evidence: Evidence,
    /// The first-kill control.
    pub control: String,
    /// Candidates before the control that stayed UNSAT.
    pub survivors: Vec<String>,
}

/// Enumeration and SAT agreed (VER18 7.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calibration {
    /// Patterns enumerated.
    pub cases: u64,
    /// Patterns on which the control failed (at least 1, and it contains the SAT model).
    pub control_failing: u64,
}

/// The result of a successful run.
#[derive(Clone, Debug)]
pub struct Report {
    /// One row per obligation: `<id>/miter`, then `<id>/exhaustive` when enumerable.
    pub rows: Vec<Row>,
    /// The uncommitted evidence.
    pub uncommitted: Uncommitted,
    /// Present exactly when the block was small enough to enumerate.
    pub calibration: Option<Calibration>,
}

fn hw(code: Code, m: impl Into<String>) -> Failure {
    Failure::finding(code, m)
}

/// The variable cap of the *stricter* of the two checkers (`drat-check` and `lrat-check`
/// each have their own default; today they are equal, and if one is ever lowered this follows
/// it, so a CNF is refused up front whenever either checker would reject it).
///
/// Only the variable cap is combined. `lrat-check` also caps formula clauses (2^24) and
/// `drat-check` does not, but that cap is unreachable here: the CNF of an AIG gets at most
/// about three clauses per variable (an AND gate is three clauses; inputs and latches add
/// none), so 2^20 variables give about 3 * 2^20 clauses, far below 2^24. Should the encoding
/// ever change that, `lrat-check` rejects the formula, so the run fails closed.
pub(crate) const CHECKER_MAX_VARS: usize =
    if drat_check::DEFAULT_MAX_VARS < lrat_check::DEFAULT_MAX_VARS {
        drat_check::DEFAULT_MAX_VARS
    } else {
        lrat_check::DEFAULT_MAX_VARS
    };

/// Refuse a CNF the checkers' default `max_vars` would reject: the obligation is too big for
/// this encoding and there is no point solving it (`HW04`: a checker limit, VER18 6.5).
pub(crate) fn check_checker_size(cnf: &Cnf) -> Result<(), Failure> {
    if cnf.num_vars > CHECKER_MAX_VARS {
        return Err(hw(
            Code::Hw04,
            format!(
                "the CNF has {} variables, above the checker's default limit {}, so no proof of it can be checked; the remedy is a better encoding",
                cnf.num_vars, CHECKER_MAX_VARS
            ),
        ));
    }
    Ok(())
}

/// Decode a SAT model of the claim's miter and replay it: the disagreement must reproduce on
/// the concrete side. A model that does not replay is an **internal error**, never a pass.
pub(crate) fn replayed_counterexample(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &CutAig,
    miter: &Miter,
    enc: &Encoded,
    model: &[bool],
) -> Failure {
    let (i, s) = miter.decode(enc, model);
    match point_eval(claim, cut, &i, &s, None) {
        Err(e) => e,
        Ok(p) if !p.ok => Failure::Internal(
            "SAT model violates the claim's own constraints when replayed".to_string(),
        ),
        Ok(p) if !p.any_bad() => Failure::Internal(
            "the solver found a counterexample that does not replay: the netlist and the specification agree at the decoded point"
                .to_string(),
        ),
        Ok(p) => {
            // The disagreement must also reproduce on the independent cycle model.
            if let Err(e) =
                machine_confirms("the counterexample", claim, net, cut, (&i, &s), None, &p)
            {
                return e;
            }
            let names = group_names(cut, claim);
            let groups = p
                .bad
                .iter()
                .enumerate()
                .filter(|(_, &b)| b)
                .map(|(k, _)| names[k].clone())
                .collect();
            Failure::Counterexample(Box::new(Counterexample {
                claim: claim.id.clone(),
                i,
                s,
                groups,
            }))
        }
    }
}

/// Non-vacuity (VER18 6.4): the CNF of the constraints alone must be SAT, and its model must
/// satisfy both predicates when replayed (the concrete domain *and* `Aig::eval`).
pub(crate) fn check_nonvacuity(
    claim: &Claim<'_>,
    cut: &CutAig,
    miter: &Miter,
    limits: &Limits,
) -> Result<(), Failure> {
    let enc = miter.encode(false);
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, limits.max_conflicts, false);
    match out.verdict {
        Verdict::Unknown => Err(hw(
            Code::Hw05,
            "no verdict: the conflict budget ran out checking that the constraints are satisfiable",
        )),
        Verdict::Unsat => Err(hw(
            Code::Hw07,
            "the constraints (environment and invariant) are unsatisfiable: every claim under them would hold vacuously",
        )),
        Verdict::Sat(model) => {
            if !model_satisfies(&enc.cnf, &model) {
                return Err(Failure::Internal(
                    "the non-vacuity model violates its own formula".to_string(),
                ));
            }
            let (i, s) = miter.decode(&enc, &model);
            replay_nonvacuity(claim, cut, miter, &i, &s)
        }
    }
}

/// The replay of a non-vacuity model (VER18 6.4): both predicates must hold at the decoded
/// point on the concrete side **and** on the miter's own graph (`Aig::eval`). A model that
/// satisfies the CNF but not the graph it was encoded from would be an encoder fault.
fn replay_nonvacuity(
    claim: &Claim<'_>,
    cut: &CutAig,
    miter: &Miter,
    i: &[bool],
    s: &[bool],
) -> Result<(), Failure> {
    let p = point_eval(claim, cut, i, s, None)?;
    let all: Vec<bool> = i.iter().chain(s).copied().collect();
    let edges_hold = [miter.env, miter.inv]
        .into_iter()
        .flatten()
        .all(|e| miter.aig.eval(e, &all));
    if !p.ok || !edges_hold {
        return Err(Failure::Internal(
            "the non-vacuity model does not satisfy the constraints when replayed".to_string(),
        ));
    }
    Ok(())
}

/// The calibration of the control (VER18 7.4): enumeration over the mutant must find failing
/// patterns, and the SAT model the control was killed with must be among them.
fn check_control_calibration(em: &EnumResult) -> Result<(), Failure> {
    if em.failing == 0 || em.probe_failing != Some(true) {
        return Err(hw(
            Code::Hw08,
            "calibration: the control is SAT with a replayed model, but enumeration does not list that model among the failing patterns",
        ));
    }
    Ok(())
}

/// The slice 2 `kind` of a block row: only a claim stated under an invariant has one.
fn citing_kind(claim: &Claim<'_>) -> Option<RowKind> {
    (claim.inv_id.is_some() || claim.reset.is_some()).then_some(RowKind::StepEquiv)
}

fn pattern_of(i: &[bool], s: &[bool]) -> u64 {
    i.iter()
        .chain(s)
        .enumerate()
        .fold(0u64, |acc, (k, &b)| acc | (u64::from(b) << k))
}

fn describe(m: &Mutation) -> String {
    format!("{} {:?}", m.id(), m)
}

/// The `iface` field: structural digests of the constraint cones (VER18 8.2), or `None`:
/// `K=1`, then `env`, `inv` (the digest of the conjunct **set**) and `rst`, each if present.
fn iface(miter: &Miter) -> Option<String> {
    let d = miter.predicates();
    let mut parts = vec!["K=1".to_string()];
    if let Some(e) = d.env {
        parts.push(format!("env={e}"));
    }
    if let Some(e) = d.inv {
        parts.push(format!("inv={e}"));
    }
    if let Some(e) = d.rst {
        parts.push(format!("rst={e}"));
    }
    (parts.len() > 1).then(|| parts.join(","))
}

/// An assumption needs a citation (VER18 8.8): a block claim (comb or step) whose miter would
/// assume a state predicate must name the `invariant` claim that proves it.
///
/// ```text
///   invs      inv_id     the miter assumes     the row says            verdict
///   empty     none       nothing               nothing                 fine
///   P         some(id)   P                     inv=<digest>, cites     fine (gen checks the citation)
///   P         none       P                     NOTHING                 refused here
/// ```
///
/// The third shape is a claim about fewer states than its row admits to. The public builders
/// cannot produce it ([`crate::PredicateClaim`] is the only type with a conjunct builder, and
/// [`Claim::with_inv`] always records the citation); this check does not rely on that.
pub(crate) fn check_assumptions(claim: &Claim<'_>) -> Result<(), Failure> {
    if !claim.kind.is_transition() && !claim.invs.is_empty() && claim.inv_id.is_none() {
        return Err(hw(
            Code::Hw10,
            "the claim assumes a state predicate without citing the invariant claim that establishes it: a block claim is stated under an invariant only through with_inv",
        ));
    }
    Ok(())
}

/// The shape rule of VER18 5.1 and 5.2: a combinational claim has no flip-flops, a step claim
/// has some. And no assumption without a citation ([`check_assumptions`]).
///
/// The number of invariant conjuncts a claim is stated under is bounded here too, by
/// `limits.max_conjuncts`: every conjunct costs a cone digest per predicate build (the proof,
/// each candidate control, each group control) and a concrete call per enumerated word, so
/// [`prove`] bounds it itself instead of relying on `gen`'s job-list check.
pub(crate) fn check_shape(claim: &Claim<'_>, cut: &CutAig, limits: &Limits) -> Result<(), Failure> {
    check_assumptions(claim)?;
    if claim.invs.len() > limits.max_conjuncts {
        return Err(hw(
            Code::Hw01,
            format!(
                "the claim is stated under {} invariant conjuncts, over the limit {}",
                claim.invs.len(),
                limits.max_conjuncts
            ),
        ));
    }
    match (claim.kind, cut.s.is_empty()) {
        (Kind::Comb, false) => Err(hw(
            Code::Hw10,
            "a comb-equiv claim needs a purely combinational module; a module with flip-flops is step-equiv",
        )),
        (Kind::Step, true) => Err(hw(
            Code::Hw10,
            "a step-equiv claim needs at least one flip-flop; a module without state is comb-equiv",
        )),
        _ => Ok(()),
    }
}

/// The CNF of the claim's obligation on `net` (`Env`, `Inv`, `Bad`; one CNF, no assumptions),
/// exactly what [`prove`] solves. Exposed so a caller can write DIMACS, and so a test can hand
/// the solver path a tampered proof.
pub fn obligation_cnf(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<Cnf, Failure> {
    limits.validate()?;
    if matches!(claim.kind, Kind::Refine | Kind::ResetSecondForm) {
        // A refine obligation is built from the edges of a `Refinement` and several graphs (the
        // proof, the controls, the witnesses); there is no one CNF that is "the" obligation to
        // hand out. Refused, not answered with some other claim's CNF.
        return Err(hw(
            Code::Hw10,
            "obligation_cnf has no form for a refine or second-form reset claim: its CNF is built by prove",
        ));
    }
    let cut = import(net).map_err(|e| {
        hw(
            Code::Hw01,
            format!("the netlist cannot be imported: {}", echo(&e.to_string())),
        )
    })?;
    check_shape(claim, &cut, limits)?;
    let miter = Miter::build(claim, &cut, None, limits)?;
    Ok(miter.encode(true).cnf)
}

/// One obligation of a claim as an AIG, before Tseitin (VER18 6.7, 6.8): the graph, and the
/// edges the CNF asserts as unit clauses, in the order it asserts them.
///
/// `roots` is `Env`, `Inv` (those the claim has) and then `Bad`, for a `comb-equiv` or
/// `step-equiv` claim; for a transition claim, its constraints and then `Bad`. The CNF of the
/// obligation is the Tseitin encoding of the cones of `roots`, each asserted true, in that
/// order. A model of that CNF exists exactly when some input makes **every** root true, so the
/// obligation holds exactly when the single edge `AND(roots)` is the constant 0 as a function of
/// the inputs: the question an independent tool (ABC) can be asked about the AIG alone.
#[derive(Clone)]
pub struct ObligationAig {
    /// The row id the obligation's evidence carries (`<claim>/miter`, `<claim>/base`, ...).
    pub id: String,
    /// The graph: the netlist's cut plus the specification, the constraints and the XORs.
    pub aig: Aig,
    /// The asserted edges, in assertion order.
    pub roots: Vec<Edge>,
}

/// The obligations of `claim` on `net` as AIGs, one per row that has a SAT obligation (a
/// `comb-equiv` or `step-equiv` claim has one, a `reset` claim one, an invariant two per
/// conjunct). `refine` claims are refused (`HW10`): their obligation is built from several
/// graphs, as for [`obligation_cnf`].
pub fn obligation_aigs(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<Vec<ObligationAig>, Failure> {
    limits.validate()?;
    if matches!(claim.kind, Kind::Refine | Kind::ResetSecondForm) {
        return Err(hw(
            Code::Hw10,
            "obligation_aigs has no form for a refine or second-form reset claim: its graph is built by prove",
        ));
    }
    if claim.kind.is_transition() {
        return Ok(crate::induct::obligation_graphs(claim, net, limits)?
            .into_iter()
            .map(|(id, aig, roots)| ObligationAig { id, aig, roots })
            .collect());
    }
    let cut = import(net).map_err(|e| {
        hw(
            Code::Hw01,
            format!("the netlist cannot be imported: {}", echo(&e.to_string())),
        )
    })?;
    check_shape(claim, &cut, limits)?;
    let miter = Miter::build(claim, &cut, None, limits)?;
    // The order `Miter::encode(true)` asserts them in.
    let roots = [miter.env, miter.inv, Some(miter.bad)]
        .into_iter()
        .flatten()
        .collect();
    Ok(vec![ObligationAig {
        id: format!("{}/miter", claim.id),
        aig: miter.aig,
        roots,
    }])
}

/// Run every gate for a `refine` claim over any [`TransitionSystem`] (VER04y 7.2): the
/// generalised driver. A netlist system is the path [`prove`] takes; a system with no reset
/// pin gets an `init` row, then the `refine` row that cites it. The miter, the CNF, the
/// solver, the checker and the row text are the same code in both.
pub fn prove_system(
    claim: &Claim<'_>,
    system: &dyn TransitionSystem,
    limits: &Limits,
) -> Result<Report, Failure> {
    crate::receipt::id_token("a claim id", &claim.id)?;
    limits.validate()?;
    if !matches!(claim.kind, Kind::Refine | Kind::ResetSecondForm) {
        return Err(hw(
            Code::Hw10,
            "prove_system runs refine claims (and the second form of reset) only",
        ));
    }
    crate::refine_prove::prove_over(claim, system, limits)
}

/// Run every gate for `claim` on `net`. See the module documentation.
pub fn prove(claim: &Claim<'_>, net: &FlatNetlist, limits: &Limits) -> Result<Report, Failure> {
    // The claim id is caller text that every message and row will carry: validate it first.
    crate::receipt::id_token("a claim id", &claim.id)?;
    limits.validate()?;
    if matches!(claim.kind, Kind::Refine | Kind::ResetSecondForm) {
        return crate::refine_prove::prove_refine(claim, net, limits);
    }
    if claim.kind.is_transition() {
        return crate::induct::prove_transition(claim, net, limits);
    }
    // `write` validates the value and gives the bytes the identity is the hash of.
    let hnlf = hnl_flat::write(net).map_err(|e| {
        hw(
            Code::Hw01,
            format!(
                "the netlist is not a valid HNLF value: {}",
                echo(&e.to_string())
            ),
        )
    })?;
    let netlist_id = hnl_flat::identity(&hnlf);
    let cut = import(net).map_err(|e| {
        hw(
            Code::Hw01,
            format!("the netlist cannot be imported: {}", echo(&e.to_string())),
        )
    })?;

    check_shape(claim, &cut, limits)?;

    // A claim whose forms are only compared by enumeration cannot be accepted where it cannot
    // be enumerated (VER18 7.5): above `enum_bits` nothing would ever compare them.
    // A block within `enum_bits` but over the enumeration work budget is treated exactly like
    // one above `enum_bits`: SAT only, and a claim that needs enumeration is refused.
    let n_bits = cut.i.len() + cut.s.len();
    let work = enum_work(&cut, claim.native.is_some());
    let enumerable = n_bits <= limits.enum_bits as usize && work <= MAX_ENUM_WORK;
    if !enumerable && claim.needs_enumeration() {
        return Err(hw(
            Code::Hw10,
            format!(
                "the claim has separately written or native forms, which only enumeration compares, and the block has {n_bits} AIG input bits (enumeration limit {}) and {work} units of enumeration work (limit {MAX_ENUM_WORK})",
                limits.enum_bits
            ),
        ));
    }

    let miter = Miter::build(claim, &cut, None, limits)?;
    let witnessed = miter.has_constraints();
    if witnessed {
        check_nonvacuity(claim, &cut, &miter, limits)?;
    }

    // The obligation: one CNF, no assumptions.
    let enc = miter.encode(true);
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, limits.max_conflicts, true);
    let evidence = match judge(&enc.cnf, &out, limits)? {
        Judged::Holds(ev) => ev,
        Judged::Model(model) => {
            return Err(replayed_counterexample(
                claim, net, &cut, &miter, &enc, &model,
            ))
        }
    };
    let dimacs = write_dimacs(&enc.cnf);

    let collapse = if miter.bad == bit_blaster::aig::Edge::FALSE {
        Some(CollapseReason::ConstantFold)
    } else if propagation_refutes(&enc.cnf) {
        Some(CollapseReason::PropagationOnly)
    } else {
        None
    };

    // Calibration of the original (VER18 7.4): enumeration must also say "holds".
    let enum_original = if enumerable {
        let r = enumerate(claim, &cut, limits.enum_bits, None, None)?;
        if r.failing != 0 {
            return Err(hw(
                Code::Hw08,
                format!(
                    "calibration: the DRAT-checked SAT miter is UNSAT but enumeration found {} failing patterns (first {}); neither is trusted",
                    r.failing,
                    r.first_failing.unwrap_or(0)
                ),
            ));
        }
        Some(r)
    } else {
        None
    };

    // The mandatory control: a netlist mutation that must be SAT and replay.
    let candidates = catalogue(net, limits.max_candidates);
    // Every control rebuilds the miter and so re-runs `Env` and `Inv`; each rebuild must
    // reproduce the predicates of THIS miter, the one that was solved (HW10 otherwise).
    let reference = miter.predicates();
    let ctl = crate::control::first_kill(claim, net, &cut, &candidates, &reference, limits)?;
    let conj = crate::control::conj_controls(claim, net, &cut, &reference, limits)?;
    if conj.killed != conj.total {
        return Err(hw(Code::Hw06, "a per-group control survived"));
    }

    // Calibration of the control: enumeration must fail on it and contain the SAT model.
    let calibration = match &enum_original {
        Some(r) => {
            let probe = pattern_of(&ctl.i, &ctl.s);
            let em: EnumResult =
                enumerate(claim, &ctl.mutant, limits.enum_bits, None, Some(probe))?;
            check_control_calibration(&em)?;
            Some(Calibration {
                cases: r.cases,
                control_failing: em.failing,
            })
        }
        None => None,
    };

    let spec_sha = sha256_hex(&claim.spec_source);
    let iface = iface(&miter);
    let env_id = claim.env.as_ref().map(|c| c.id.clone());
    let inv_id = claim.inv_id.clone();
    let label = collapse.map_or_else(|| LABEL_SAT_DRAT.to_string(), label_sat_collapsed);
    let collapsed = collapse.map_or(Collapsed::No, Collapsed::Reason);
    let module = net.top.clone();

    let mut rows = vec![Row {
        id: format!("{}/miter", claim.id),
        netlist: netlist_id.clone(),
        module: module.clone(),
        module_sha: netlist_id.clone(),
        method: Method::SatDrat,
        k: None,
        domain: "-".to_string(),
        cases: None,
        ands: Some(miter.aig.num_ands()),
        vars: Some(enc.cnf.num_vars),
        clauses: Some(enc.cnf.clauses.len()),
        cnf: Some(sha256_hex(dimacs.as_bytes())),
        spec: spec_sha.clone(),
        abs: None,
        iface: iface.clone(),
        inv: inv_id.clone(),
        reset: claim.reset.clone(),
        env: env_id.clone(),
        verdict: RowVerdict::Unsat,
        collapsed,
        control: ControlKind::Sat,
        control_index: Some(ctl.index),
        conj_controls: Some((conj.killed, conj.total)),
        witness: witnessed,
        diff_start: None,
        label,
        kind: citing_kind(claim),
        bounded: None,
        cites: Vec::new(),
        brick: None,
    }];

    // A row is emitted for an enumeration only when it supports its own label. The `full`
    // label says "specification checked against a native function" (VER18 7.5), so a full
    // row needs the claim's native form; without one the enumeration was only calibration
    // and the `/miter` row stands alone. A restricted row's label makes no native claim.
    let emit_enum = claim.has_native() || claim.has_constraints();
    if let Some(r) = enum_original.as_ref().filter(|_| emit_enum) {
        // `domain: full` only if no constraint removed a pattern (VER18 2.2 condition 2).
        let domain = if claim.has_constraints() {
            let ids: Vec<&str> = [env_id.as_deref(), inv_id.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            format!("restricted:{}", ids.join("+"))
        } else {
            "full".to_string()
        };
        let label = if claim.has_constraints() {
            LABEL_ENUM_RESTRICTED
        } else {
            LABEL_ENUM_FULL
        };
        rows.push(Row {
            id: format!("{}/exhaustive", claim.id),
            netlist: netlist_id.clone(),
            module,
            module_sha: netlist_id,
            method: Method::Enumerated,
            k: None,
            domain,
            cases: Some(r.cases),
            ands: None,
            vars: None,
            clauses: None,
            cnf: None,
            spec: spec_sha,
            abs: None,
            iface,
            inv: inv_id,
            reset: claim.reset.clone(),
            env: env_id,
            verdict: RowVerdict::EnumeratedEqual,
            collapsed: Collapsed::NotApplicable,
            control: ControlKind::Killed,
            control_index: Some(ctl.index),
            conj_controls: None,
            witness: witnessed,
            diff_start: None,
            label: label.to_string(),
            kind: citing_kind(claim),
            bounded: None,
            cites: Vec::new(),
            brick: None,
        });
    }

    Ok(Report {
        rows,
        uncommitted: Uncommitted {
            evidence,
            control: describe(&ctl.mutation),
            survivors: ctl.survivors.iter().map(|(k, m)| format!("{k}: {}", describe(m))).collect(),
            notes: vec![
                "control and counterexample models replayed on the AIG evaluator, the concrete specification and hnl_flat::Machine (the hardware-vm simulator is a later slice)"
                    .to_string(),
            ],
            rows: Vec::new(),
        },
        calibration,
    })
}

/// The calibration of VER18 7.4 on its own: both enumeration and SAT are run on the original
/// and on the control and must agree. Refuses (`HW01`) a block too big to enumerate.
pub fn calibrate(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<Calibration, Failure> {
    let report = prove(claim, net, limits)?;
    report.calibration.ok_or_else(|| {
        hw(
            Code::Hw01,
            "the block has more AIG input bits than the enumeration limit, so there is nothing to calibrate against",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cnf_above_the_checker_variable_limit_is_hw04() {
        assert!(check_checker_size(&Cnf::new(CHECKER_MAX_VARS)).is_ok());
        assert_eq!(
            CHECKER_MAX_VARS,
            drat_check::DEFAULT_MAX_VARS.min(lrat_check::DEFAULT_MAX_VARS)
        );
        let e = check_checker_size(&Cnf::new(CHECKER_MAX_VARS + 1)).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw04));
        assert!(e.to_string().contains("variables"));
    }

    use crate::claim::{Kind, SpecOut};
    use crate::domain::BvDomain;
    use hnl_flat::{Cell, CellKind, InputPort, OutputPort};

    fn and_net() -> FlatNetlist {
        FlatNetlist {
            top: "and".into(),
            inputs: vec![InputPort {
                name: "a".into(),
                width: 2,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: vec![4],
            }],
            flops: vec![],
            cells: vec![Cell {
                kind: CellKind::And2,
                ins: vec![2, 3],
            }],
            symbols: vec![],
        }
    }

    /// `y = a0 & a1`, with an environment whose symbolic form is `!a0` and whose concrete form
    /// is the constant true: the two disagree wherever `a0 = 1`.
    fn drifting_claim() -> Claim<'static> {
        Claim::from_parts(
            Kind::Comb,
            "gate/t/and",
            "s",
            |d, io| {
                let a0 = d.bit(&io.inputs[0], 0);
                let a1 = d.bit(&io.inputs[0], 1);
                SpecOut {
                    outputs: vec![d.and(&a0, &a1)],
                    next: None,
                }
            },
            |d, io| {
                let a0 = d.bit(&io.inputs[0], 0);
                let a1 = d.bit(&io.inputs[0], 1);
                SpecOut {
                    outputs: vec![d.and(&a0, &a1)],
                    next: None,
                }
            },
        )
        .with_env_parts(
            "gate/t/env",
            |d, io| {
                let a0 = d.bit(&io.inputs[0], 0);
                d.not(&a0)
            },
            |d, _| d.constant(1, 1),
        )
    }

    #[test]
    fn the_non_vacuity_replay_also_checks_the_miters_own_graph() {
        // (VER18 6.4) The concrete form holds at a0 = 1; the graph's edge does not. Only the
        // `Aig::eval` half of the replay can see that, so dropping it would pass this point.
        let net = and_net();
        let cut = import(&net).unwrap();
        let claim = drifting_claim();
        let miter = Miter::build(&claim, &cut, None, &Limits::ROUTE).unwrap();
        assert!(replay_nonvacuity(&claim, &cut, &miter, &[false, true], &[]).is_ok());
        let e = replay_nonvacuity(&claim, &cut, &miter, &[true, true], &[]).unwrap_err();
        assert!(matches!(e, Failure::Internal(_)), "{e}");
    }

    #[test]
    fn the_control_calibration_needs_failing_patterns_that_include_the_model() {
        // (VER18 7.4) The failing set must contain the SAT model the control was killed with.
        let ok = |failing, probe_failing| EnumResult {
            cases: 8,
            patterns: 8,
            failing,
            first_failing: None,
            probe_failing,
        };
        assert!(check_control_calibration(&ok(3, Some(true))).is_ok());
        for bad in [ok(0, Some(true)), ok(3, Some(false)), ok(3, None)] {
            assert_eq!(
                check_control_calibration(&bad).unwrap_err().code(),
                Some(Code::Hw08)
            );
        }
    }

    #[test]
    fn a_counterexample_is_replayed_on_the_cycle_model_of_the_netlist() {
        // The claim "y = a0 | a1" about the AND netlist is false; the SAT model replays on the
        // AIG evaluator, and then on `hnl_flat::Machine` run on the *netlist*. Hand the replay
        // a netlist that is not the one the cut came from (an OR cell: it agrees with the
        // claim everywhere) and the cycle model contradicts the AIG: an internal error.
        let or_claim = || {
            Claim::from_parts(
                Kind::Comb,
                "gate/t/and",
                "s",
                |d, io| {
                    let (a0, a1) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
                    SpecOut {
                        outputs: vec![d.or(&a0, &a1)],
                        next: None,
                    }
                },
                |d, io| {
                    let (a0, a1) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
                    SpecOut {
                        outputs: vec![d.or(&a0, &a1)],
                        next: None,
                    }
                },
            )
        };
        let net = and_net();
        let cut = import(&net).unwrap();
        let claim = or_claim();
        let miter = Miter::build(&claim, &cut, None, &Limits::ROUTE).unwrap();
        let enc = miter.encode(true);
        let out = solve_cnf(&enc.cnf, 1000, true);
        let Ok(Judged::Model(model)) = judge(&enc.cnf, &out, &Limits::ROUTE) else {
            panic!("the false claim has a counterexample")
        };
        let honest = replayed_counterexample(&claim, &net, &cut, &miter, &enc, &model);
        assert!(matches!(honest, Failure::Counterexample(_)), "{honest}");
        let mut other = net.clone();
        other.cells[0].kind = CellKind::Or2;
        let e = replayed_counterexample(&claim, &other, &cut, &miter, &enc, &model);
        assert!(matches!(e, Failure::Internal(_)), "{e}");
        assert!(
            e.to_string()
                .contains("cycle-model replay of the counterexample"),
            "{e}"
        );
    }

    #[test]
    fn a_non_vacuity_solve_that_runs_out_of_conflicts_is_hw05_not_a_pass() {
        // `check_nonvacuity` on its own (the main solve would hit the same budget in `prove`,
        // which is why only a direct call can tell a refusal here from one there).
        let net = and_net();
        let cut = import(&net).unwrap();
        let claim = drifting_claim();
        let miter = Miter::build(&claim, &cut, None, &Limits::ROUTE).unwrap();
        let none = Limits {
            max_conflicts: 0,
            ..Limits::ROUTE
        };
        match check_nonvacuity(&claim, &cut, &miter, &none) {
            Err(e) => assert_eq!(e.code(), Some(Code::Hw05), "{e}"),
            // A solver that finds the model with no conflict at all has not run out: then the
            // budget-zero case cannot be reached with this formula, and the next one must.
            Ok(()) => panic!("a zero conflict budget did not give Unknown on the constraints"),
        }
        assert!(check_nonvacuity(&claim, &cut, &miter, &Limits::ROUTE).is_ok());
    }
}
