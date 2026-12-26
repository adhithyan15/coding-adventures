//! # The plan: which obligations, which controls, and what each one's file is
//!
//! A [`Vote`] is one AIGER file with the verdict the in-repository solver gives it. The plan is
//! built from the **same jobs** `ingot4-proofs` checks (`ingot4_proofs::jobs`), through
//! `hw_proof::obligation_aigs`, so there is no second description of the obligations.
//!
//! ```text
//!   job (claim, netlist)  --obligation_aigs-->  (row id, AIG, roots)
//!        |                                              |
//!        |                                  replay the CNF: Tseitin of each root asserted true
//!        |                                  ours  = solve (in-repository solver, budgeted)
//!        |                                  cnf   = SHA-256 of its DIMACS = the receipt's `cnf` field
//!        |
//!        +--> the control: the first mutant (in `hw_proof::mutants` order) whose obligation
//!             with the same row id is SAT; its own AIGER file, its own `ours`
//! ```

use crate::aiger;
use crate::Failed;
use bit_blaster::aig::{Aig, Edge};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf};
use coding_adventures_sha256::sha256_hex;
use hnl_flat::FlatNetlist;
use hw_proof::solve::{solve_cnf, Verdict};
use hw_proof::{apply_mutant, mutants, obligation_aigs, Job};
use ingot4_proofs::{jobs, limits, Blocks, Specs};

/// The conflict budget of one solve here. The prover's route budget is 50 000; the controls are
/// found far below it.
pub const MAX_CONFLICTS: u64 = 50_000;

/// How many mutants are tried before a row is declared to have no control.
pub const MAX_CONTROL_TRIES: usize = 20_000;

/// What a file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The obligation as the prover solves it: expected UNSAT.
    Miter,
    /// The obligation of a sabotaged netlist (the mutant id): expected SAT.
    Control(String),
}

/// What the in-repository solver says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ours {
    /// No assignment makes every asserted edge true.
    Unsat,
    /// Some assignment does.
    Sat,
}

impl Ours {
    /// The receipt word.
    pub fn word(self) -> &'static str {
        match self {
            Ours::Unsat => "unsat",
            Ours::Sat => "sat",
        }
    }
}

/// One AIGER file and what is known about it.
#[derive(Clone, Debug)]
pub struct Vote {
    /// The index of the owning job in `ingot4_proofs::jobs`.
    pub job: usize,
    /// The row id of the obligation (`gate/ingot4/alu/miter`).
    pub id: String,
    /// Miter or control.
    pub kind: Kind,
    /// The file bytes.
    pub aiger: Vec<u8>,
    /// SHA-256 of the file.
    pub aiger_sha: String,
    /// Declared inputs.
    pub inputs: usize,
    /// Gates written.
    pub ands: usize,
    /// SHA-256 of the DIMACS of the replayed CNF (a miter's equals the committed receipt's `cnf`).
    pub cnf_sha: String,
    /// The in-repository solver's verdict on that CNF.
    pub ours: Ours,
}

impl Vote {
    /// The file name in a work directory: the id with `/` as `__`, plus `.aig` or `.control.aig`.
    pub fn file_name(&self) -> String {
        let stem = self.id.replace('/', "__");
        match self.kind {
            Kind::Miter => format!("{stem}.aig"),
            Kind::Control(_) => format!("{stem}.control.aig"),
        }
    }
}

/// A solver's model, accepted only if a plain re-evaluation says it satisfies `cnf` (the
/// solver's word is not taken for it).
pub fn accept_model(cnf: &Cnf, model: &[bool]) -> Result<Ours, Failed> {
    if hw_proof::solve::model_satisfies(cnf, model) {
        Ok(Ours::Sat)
    } else {
        Err(Failed(
            "the solver returned a model that does not satisfy its CNF".into(),
        ))
    }
}

/// Replay the encoder (each root asserted true, in order) and solve within `max_conflicts`.
/// `Ok(None)` is the one soft outcome: the solver gave no verdict in budget. A wrong model is an
/// error.
pub fn try_decide(
    aig: &Aig,
    roots: &[Edge],
    max_conflicts: u64,
) -> Result<Option<(Cnf, Ours)>, Failed> {
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    for &r in roots {
        t.assert_true(aig, r, &mut cnf);
    }
    let ours = match solve_cnf(&cnf, max_conflicts, false).verdict {
        Verdict::Unsat => Ours::Unsat,
        Verdict::Sat(m) => accept_model(&cnf, &m)?,
        Verdict::Unknown => return Ok(None),
    };
    Ok(Some((cnf, ours)))
}

/// [`try_decide`], with "no verdict in budget" an error.
pub fn decide_within(aig: &Aig, roots: &[Edge], max_conflicts: u64) -> Result<(Cnf, Ours), Failed> {
    try_decide(aig, roots, max_conflicts)?
        .ok_or_else(|| Failed(format!("no verdict within {max_conflicts} conflicts")))
}

/// Build the [`Vote`] of one obligation; `Ok(None)` when the solver has no verdict in budget. An
/// export that does not round-trip is an error, never a skip.
pub fn try_vote(
    job: usize,
    id: &str,
    kind: Kind,
    aig: &Aig,
    roots: &[Edge],
) -> Result<Option<Vote>, Failed> {
    let (aiger, ands) = aiger::export_checked(aig, roots)
        .map_err(|e| Failed(format!("{id}: the AIGER export does not round-trip: {e}")))?;
    let Some((cnf, ours)) =
        try_decide(aig, roots, MAX_CONFLICTS).map_err(|e| Failed(format!("{id}: {e}")))?
    else {
        return Ok(None);
    };
    Ok(Some(Vote {
        job,
        id: id.to_string(),
        kind,
        aiger_sha: sha256_hex(&aiger),
        aiger,
        inputs: aig.num_inputs(),
        ands,
        cnf_sha: sha256_hex(write_dimacs(&cnf).as_bytes()),
        ours,
    }))
}

/// Build the [`Vote`] of one obligation.
pub fn vote_of(
    job: usize,
    id: &str,
    kind: Kind,
    aig: &Aig,
    roots: &[Edge],
) -> Result<Vote, Failed> {
    try_vote(job, id, kind, aig, roots)?
        .ok_or_else(|| Failed(format!("{id}: no verdict within {MAX_CONFLICTS} conflicts")))
}

/// Every obligation of the committed receipt, with `ours` computed, no control yet.
pub fn miter_votes(blocks: &Blocks, specs: &Specs) -> Result<Vec<Vote>, Failed> {
    let lim = limits();
    let mut out = Vec::new();
    for (k, job) in jobs(blocks, specs).iter().enumerate() {
        let obs = obligation_aigs(&job.claim, job.net, &lim)
            .map_err(|e| Failed(format!("{}: {e}", job.claim.id())))?;
        for ob in obs {
            out.push(vote_of(k, &ob.id, Kind::Miter, &ob.aig, &ob.roots)?);
        }
    }
    Ok(out)
}

/// The id of the whole-reset-network sabotage (every reset and set pin inverted at once). The
/// prover offers it too for the obligations that start from the reset image: a base row can be
/// robust to any single wrong reset value (VER18 7.2).
pub const RESET_NETWORK: &str = "reset-network";

/// The netlist edited by control `mutant_id`: a `hw_proof::mutants` id, or [`RESET_NETWORK`].
fn mutated(net: &FlatNetlist, mutant_id: &str) -> Option<FlatNetlist> {
    if mutant_id == RESET_NETWORK {
        return hw_proof::mutate::apply(net, &hw_proof::Mutation::ResetNetwork);
    }
    let m = mutants(net).into_iter().find(|m| m.id == mutant_id)?;
    apply_mutant(net, &m)
}

/// The control of row `id` built from mutant `mutant_id` (`None`: no such mutant or no such row).
pub fn control_of(
    all: &[Job<'_>],
    job: usize,
    id: &str,
    mutant_id: &str,
) -> Result<Option<Vote>, Failed> {
    let jx = job;
    let Some(job) = all.get(job) else {
        return Ok(None);
    };
    let Some(net) = mutated(job.net, mutant_id) else {
        return Ok(None);
    };
    control_vote(job, jx, &net, id, mutant_id)
}

fn control_vote(
    job: &Job<'_>,
    jx: usize,
    net: &FlatNetlist,
    id: &str,
    mutant_id: &str,
) -> Result<Option<Vote>, Failed> {
    // A mutant may break the claim's shape (`HW10`) or the import (`obligation_aigs` refuses),
    // or leave the solver without a verdict in budget: then it is no control, and the search goes
    // on. Anything else (an export that does not round-trip, a wrong model) is an error.
    let Ok(obs) = obligation_aigs(&job.claim, net, &limits()) else {
        return Ok(None);
    };
    let Some(ob) = obs.into_iter().find(|o| o.id == id) else {
        return Ok(None);
    };
    try_vote(
        jx,
        id,
        Kind::Control(mutant_id.to_string()),
        &ob.aig,
        &ob.roots,
    )
}

/// The first mutant whose obligation `id` is SAT: in `hw_proof::mutants` order for a miter row;
/// for a reset or invariant row (an obligation that starts from the reset image or from a
/// state), the flip-flop edits (`f<k>/...`) first, then the whole reset network, then the rest.
pub fn find_control(all: &[Job<'_>], job: usize, id: &str) -> Result<Vote, Failed> {
    let net = all
        .get(job)
        .ok_or_else(|| Failed(format!("{id}: no job {job}")))?
        .net;
    let mut order: Vec<String> = mutants(net).into_iter().map(|m| m.id).collect();
    if !id.ends_with("/miter") {
        order.sort_by_key(|m| !m.starts_with('f')); // stable: false (flop edits) sorts first
        let after_flops = order.iter().take_while(|m| m.starts_with('f')).count();
        order.insert(after_flops, RESET_NETWORK.to_string());
    }
    for m in order.into_iter().take(MAX_CONTROL_TRIES) {
        if let Some(v) = control_of(all, job, id, &m)? {
            if v.ours == Ours::Sat {
                return Ok(v);
            }
        }
    }
    Err(Failed(format!(
        "{id}: none of the first {MAX_CONTROL_TRIES} mutants makes the obligation satisfiable"
    )))
}
