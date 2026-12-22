//! # Vacuity checks: can the claim fail at all? (VER18 section 7.6.4)
//!
//! A claim stated under an invariant, a start set or a reset predicate says nothing if that
//! constraint is unsatisfiable, always true, or never reached. The engine already refuses to
//! write a row in the first case (`HW07`, section 6.4). This module **reports** the facts so a
//! receipt can state them, and adds the two that no row implies:
//!
//! | Check | Statement | Method |
//! |---|---|---|
//! | satisfiable | `Inv` alone has a model | SAT, the model replayed on the concrete predicate |
//! | falsifiable | `NOT conjunct` has a model for **each** conjunct: none is the constant true inside the conjunction | SAT, replayed |
//! | reset image | one clock with `Rst` asserted from the all-zero state reaches a state where `Inv` holds | cycle model and AIG evaluator (both must agree), then the concrete predicate |
//! | walk | `Inv` holds at every state of a seeded random walk from the reset image; the walk's distinct-state count is recorded so a walk that never moves is visible | cycle model; `tested` |
//! | `Rst` | the reset predicate has a model | SAT, replayed |
//! | start set | every non-vacuity witness of a `refine` claim has a model | `refine_prove::start_set` |
//!
//! The walk is **not** a reachability proof; it is the evidence that the invariant is true of
//! states a real run visits, which is what "reachable from reset" can mean without a model
//! checker. The inductive proof of the invariant is the claim's own `base` and `step` rows.

use crate::adequacy::LockstepCfg;
use crate::claim::{Claim, Kind, SpecIo};
use crate::domain::Symbolic;
use crate::error::{Code, Failure};
use crate::eval::port_map;
use crate::induct::{eval_pred, run_clocks};
use crate::limits::Limits;
use crate::miter::predicate_edge;
use crate::prove::check_checker_size;
use crate::solve::{model_satisfies, solve_cnf, Verdict};
use bit_blaster::aig::Edge;
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::Cnf;
use hnl_aig::{import, CutAig};
use hnl_flat::FlatNetlist;
use std::collections::HashSet;

/// What the vacuity checks of one invariant (or reset) claim found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvariantVacuity {
    /// `Inv` alone has a model (`None`: the claim has no invariant conjunct).
    pub satisfiable: Option<bool>,
    /// **Every conjunct** of `Inv` is falsifiable: `NOT conjunct` has a model for each, so no
    /// conjunct is the constant true hiding inside a larger conjunction (`None`: no invariant).
    pub falsifiable: Option<bool>,
    /// The conjuncts of the invariant.
    pub conjuncts: usize,
    /// `Rst` (with the environment) has a model (`None`: the claim has no reset predicate).
    pub rst_satisfiable: Option<bool>,
    /// `Inv` holds at the reset image (`None`: no invariant, or no reset predicate to reach it).
    pub reset_image_holds: Option<bool>,
    /// Clocks walked from the reset image.
    pub walk_clocks: usize,
    /// Distinct states visited, the reset image included.
    pub walk_distinct: usize,
    /// States of the walk where `Inv` failed (0 for a sound invariant).
    pub walk_violations: usize,
    /// Clocks the walk could not take because [`WALK_TRIES`] draws found no input
    /// with `Rst` false and the environment true: the walk stays inside the environment, so
    /// such a clock is skipped and counted, never run on a violating input.
    pub walk_skipped: usize,
    /// Deliberate resets the walk applied (an input satisfying `Rst` and the environment): after
    /// [`WALK_STALL`] clocks in which the state did not change (a machine that halted and sits
    /// idle), and every [`WALK_RESET_EVERY`] clocks. They keep the walk exploring; the invariant
    /// is checked after each of them like after any other clock.
    pub walk_resets: usize,
}

/// Consecutive clocks with an unchanged state after which the walk resets the machine.
pub const WALK_STALL: usize = 4;

/// The walk also resets the machine every this many clocks.
pub const WALK_RESET_EVERY: usize = 512;

/// Draws of the walk's and the lockstep run's input tried before giving up on a clock.
pub const WALK_TRIES: usize = 64;

/// The fewest distinct states a walk that ran must have visited for [`InvariantVacuity::passes`]
/// (capped at one more than the clocks walked): a walk that never leaves the reset image is no
/// evidence that the invariant holds of states a real run visits.
pub const MIN_WALK_DISTINCT: usize = 2;

impl InvariantVacuity {
    /// Whether every check that ran passed.
    pub fn passes(&self) -> bool {
        self.passes_with_floor(MIN_WALK_DISTINCT)
    }

    /// [`InvariantVacuity::passes`] with the walk's floor of distinct states chosen by the
    /// caller (capped at one more than the clocks walked), for a design whose walk is known to
    /// visit many more states than [`MIN_WALK_DISTINCT`].
    pub fn passes_with_floor(&self, floor: usize) -> bool {
        self.satisfiable != Some(false)
            && self.falsifiable != Some(false)
            && self.rst_satisfiable != Some(false)
            && self.reset_image_holds != Some(false)
            && self.walk_violations == 0
            && (self.walk_clocks == 0 || self.walk_distinct >= floor.min(self.walk_clocks + 1))
    }
}

struct Xs(u64);

impl Xs {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// A model: the input bits and the state bits.
type Point = (Vec<bool>, Vec<bool>);

/// SAT of `edges` all asserted: the model as `(i, s)`, or `None` for UNSAT.
fn sat_point(
    aig: &bit_blaster::aig::Aig,
    edges: &[Edge],
    (n_i, n_s): (usize, usize),
    limits: &Limits,
) -> Result<Option<Point>, Failure> {
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    for &e in edges {
        t.assert_true(aig, e, &mut cnf);
    }
    check_checker_size(&cnf)?;
    match solve_cnf(&cnf, limits.max_conflicts, false).verdict {
        Verdict::Unsat => Ok(None),
        Verdict::Unknown => Err(Failure::finding(
            Code::Hw05,
            "no verdict: the conflict budget ran out in a vacuity check",
        )),
        Verdict::Sat(model) => {
            if !model_satisfies(&cnf, &model) {
                return Err(Failure::Internal(
                    "a vacuity model violates its own formula".to_string(),
                ));
            }
            let val = |k: usize| t.input_value(aig, k, &model).unwrap_or(false);
            let i: Vec<bool> = (0..n_i).map(val).collect();
            let s: Vec<bool> = (n_i..n_i + n_s).map(val).collect();
            let all: Vec<bool> = i.iter().chain(&s).copied().collect();
            if !edges.iter().all(|&e| aig.eval(e, &all)) {
                return Err(Failure::Internal(
                    "a vacuity model does not satisfy its constraints on the graph".to_string(),
                ));
            }
            Ok(Some((i, s)))
        }
    }
}

fn holds_all(claim: &Claim<'_>, cut: &CutAig, i: &[bool], s: &[bool]) -> Result<bool, Failure> {
    for c in &claim.invs {
        if !eval_pred(c, cut, i, s, "invariant")? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Run the vacuity checks of `claim` (an `invariant`, `bmc` or `reset` claim; any claim with
/// constraints) on `net`. The walk is `walk_clocks` clocks from the reset image with inputs
/// drawn from `seed`.
pub fn invariant_vacuity(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
    walk_clocks: usize,
    seed: u64,
) -> Result<InvariantVacuity, Failure> {
    limits.validate()?;
    let cut = import(net).map_err(|e| {
        Failure::finding(Code::Hw01, format!("the netlist cannot be imported: {e}"))
    })?;
    let (n_i, n_s) = (cut.i.len(), cut.s.len());
    let mut sym = Symbolic::new(cut.aig.clone(), limits.max_ands);
    let sym_id = sym.id();
    let io = SpecIo {
        inputs: cut
            .input_ports
            .iter()
            .map(|p| p.bits.clone())
            .collect::<Vec<BitVec>>(),
        state: BitVec {
            bits: cut.s.clone(),
        },
    };
    let mut inv_parts = Vec::new();
    for c in &claim.invs {
        if let Some(e) = predicate_edge(&mut sym, sym_id, Some(&c.sym), &io, "invariant")? {
            inv_parts.push(e);
        }
    }
    let env = predicate_edge(
        &mut sym,
        sym_id,
        claim.env.as_ref().map(|c| &c.sym),
        &io,
        "environment",
    )?;
    let rst = predicate_edge(
        &mut sym,
        sym_id,
        claim.rst.as_ref().map(|c| &c.sym),
        &io,
        "reset",
    )?;
    let inv = (!inv_parts.is_empty()).then(|| sym.aig_mut().and_all(&inv_parts));
    let aig = sym.into_aig();

    let mut out = InvariantVacuity {
        satisfiable: None,
        falsifiable: None,
        conjuncts: inv_parts.len(),
        rst_satisfiable: None,
        reset_image_holds: None,
        walk_clocks: 0,
        walk_distinct: 0,
        walk_violations: 0,
        walk_skipped: 0,
        walk_resets: 0,
    };
    let dims = (n_i, n_s);
    if let Some(inv) = inv {
        out.satisfiable = Some(sat_point(&aig, &[inv], dims, limits)?.is_some());
        let mut every = true;
        for &c in &inv_parts {
            every &= sat_point(&aig, &[!c], dims, limits)?.is_some();
        }
        out.falsifiable = Some(every);
    }
    let Some(rst) = rst else { return Ok(out) };
    let mut rst_edges = vec![rst];
    rst_edges.extend(env);
    let Some((i0, _)) = sat_point(&aig, &rst_edges, dims, limits)? else {
        out.rst_satisfiable = Some(false);
        return Ok(out);
    };
    out.rst_satisfiable = Some(true);
    if claim.invs.is_empty() {
        return Ok(out);
    }
    // The reset image: one clock with `Rst` asserted, from the all-zero state.
    let zero = vec![false; n_s];
    let image = run_clocks(net, &cut, &zero, std::slice::from_ref(&i0))?
        .pop()
        .ok_or_else(|| Failure::Internal("a clock produced no state".to_string()))?;
    out.reset_image_holds = Some(holds_all(claim, &cut, &i0, &image)?);
    // The walk: random inputs, `Rst` deasserted when it can be, from the reset image.
    let map = port_map(&cut)?;
    debug_assert!(!map.is_empty() || n_i == 0);
    let mut rng = Xs(seed | 1);
    let mut s = image;
    let mut seen: HashSet<Vec<bool>> = HashSet::new();
    seen.insert(s.clone());
    let mut stall = 0usize;
    for tick in 0..walk_clocks {
        let mut chosen: Option<Vec<bool>> = None;
        let deliberate = stall >= WALK_STALL || (tick > 0 && tick % WALK_RESET_EVERY == 0);
        if deliberate {
            // `i0` satisfies `Rst` and the environment (it was found for the reset image).
            chosen = Some(i0.clone());
            out.walk_resets += 1;
            stall = 0;
        }
        for _try in 0..WALK_TRIES {
            if chosen.is_some() {
                break;
            }
            let i: Vec<bool> = (0..n_i).map(|_| rng.next() >> 33 & 1 == 1).collect();
            let rst_on = match &claim.rst {
                Some(c) => eval_pred(c, &cut, &i, &s, "reset")?,
                None => false,
            };
            let env_ok = match &claim.env {
                Some(c) => eval_pred(c, &cut, &i, &s, "environment")?,
                None => true,
            };
            if !rst_on && env_ok {
                chosen = Some(i);
                break;
            }
        }
        let Some(i) = chosen else {
            out.walk_skipped += 1;
            continue;
        };
        let next = run_clocks(net, &cut, &s, std::slice::from_ref(&i))?
            .pop()
            .ok_or_else(|| Failure::Internal("a clock produced no state".to_string()))?;
        stall = if next == s { stall + 1 } else { 0 };
        s = next;
        out.walk_clocks += 1;
        if !holds_all(claim, &cut, &i, &s)? {
            out.walk_violations += 1;
        }
        seen.insert(s.clone());
    }
    out.walk_distinct = seen.len();
    Ok(out)
}

/// The start-set witnesses of a `refine` claim, by name, each satisfiable or not (VER18 7.6.4).
pub fn start_set(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<Vec<(String, bool)>, Failure> {
    limits.validate()?;
    if !matches!(claim.kind, Kind::Refine | Kind::ResetSecondForm) {
        return Err(Failure::finding(
            Code::Hw10,
            "start_set reports the witnesses of a refine claim (or the second form of reset)",
        ));
    }
    crate::refine_prove::start_set(claim, net, limits)
}

/// What a lockstep run found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockstepResult {
    /// Clocks compared after the reset image.
    pub clocks: usize,
    /// Clocks on which the drawn input asserted the reset predicate (no draw of [`WALK_TRIES`]
    /// avoided it): the run applied the reset to both machines, and says so.
    pub resets_applied: usize,
    /// Distinct states the original visited, the reset image included.
    pub distinct_states: usize,
    /// Differences in the declared don't-care flops (counted, tolerated).
    pub ignored_differences: usize,
    /// The first difference in any output or in any other flop, if there is one.
    pub core_difference: Option<String>,
}

/// Run `orig` and `mutant` side by side from the reset image on the same seeded inputs and
/// compare every output bit and every flop each clock (VER18 7.6.3 `abs-equal`).
///
/// The reset image is one clock with an input that satisfies the reset predicate of
/// `cfg.rst`, from the all-zero state. After it the inputs are random, with the reset
/// predicate held false when a draw allows it ([`WALK_TRIES`] tries; if none does the reset is
/// applied and counted in `resets_applied`, so the run never silently leaves what it claims). Both machines are `hnl_flat::Machine`, the cycle model that shares no
/// code with the AIG. Differences in the flops of `cfg.dont_care` are counted and tolerated; a
/// difference anywhere else ends the run and is returned.
pub fn lockstep(
    orig: &FlatNetlist,
    mutant: &FlatNetlist,
    cfg: &LockstepCfg<'_, '_>,
    limits: &Limits,
) -> Result<LockstepResult, Failure> {
    use hnl_flat::Machine;
    let cut = import(orig).map_err(|e| {
        Failure::finding(Code::Hw01, format!("the netlist cannot be imported: {e}"))
    })?;
    let (n_i, n_s) = (cut.i.len(), cut.s.len());
    let mut sym = Symbolic::new(cut.aig.clone(), limits.max_ands);
    let sym_id = sym.id();
    let io = SpecIo {
        inputs: cut
            .input_ports
            .iter()
            .map(|p| p.bits.clone())
            .collect::<Vec<BitVec>>(),
        state: BitVec {
            bits: cut.s.clone(),
        },
    };
    let rst = predicate_edge(
        &mut sym,
        sym_id,
        cfg.rst.rst.as_ref().map(|c| &c.sym),
        &io,
        "reset",
    )?
    .ok_or_else(|| Failure::finding(Code::Hw10, "the lockstep run needs a reset predicate"))?;
    let aig = sym.into_aig();
    let Some((i0, _)) = sat_point(&aig, &[rst], (n_i, n_s), limits)? else {
        return Err(Failure::finding(
            Code::Hw07,
            "the reset predicate is unsatisfiable: there is no reset image to start from",
        ));
    };
    let map = port_map(&cut)?;
    let to_u = |i: &[bool]| -> Vec<bool> {
        map.iter()
            .flat_map(|row| row.iter().map(|b| b.is_some_and(|k| i[k])))
            .collect()
    };
    let refused = |e: hnl_flat::HnlfError| {
        Failure::Internal(format!("the cycle model refused a netlist: {e}"))
    };
    let (mut a, mut b) = (
        Machine::new(orig).map_err(refused)?,
        Machine::new(mutant).map_err(refused)?,
    );
    let step = |m: &mut Machine<'_>, u: &[bool]| {
        m.step(u)
            .map_err(|e| Failure::Internal(format!("the cycle model failed: {e}")))
    };
    step(&mut a, &to_u(&i0))?;
    step(&mut b, &to_u(&i0))?;
    let dont_care = |k: usize| cfg.dont_care.contains(&k);
    let mut rng = Xs(cfg.seed | 1);
    let mut seen: HashSet<Vec<bool>> = HashSet::new();
    seen.insert(a.state().to_vec());
    let mut out = LockstepResult {
        resets_applied: 0,
        distinct_states: 1,
        clocks: 0,
        ignored_differences: 0,
        core_difference: None,
    };
    for clock in 0..cfg.clocks {
        let mut i: Vec<bool> = Vec::new();
        let mut reset_drawn = true;
        for _try in 0..WALK_TRIES {
            i = (0..n_i).map(|_| rng.next() >> 33 & 1 == 1).collect();
            let s = a.state().to_vec();
            reset_drawn = eval_pred(
                cfg.rst
                    .rst
                    .as_ref()
                    .ok_or_else(|| Failure::Internal("reset predicate vanished".to_string()))?,
                &cut,
                &i,
                &s,
                "reset",
            )?;
            if !reset_drawn {
                break;
            }
        }
        if reset_drawn {
            out.resets_applied += 1;
        }
        let u = to_u(&i);
        let (oa, ob) = (step(&mut a, &u)?, step(&mut b, &u)?);
        out.clocks += 1;
        seen.insert(a.state().to_vec());
        out.distinct_states = seen.len();
        if let Some(k) = (0..oa.len()).find(|&k| oa[k] != ob[k]) {
            out.core_difference = Some(format!("output bit {k} at clock {clock}"));
            return Ok(out);
        }
        for k in 0..a.state().len().min(b.state().len()) {
            if a.state()[k] != b.state()[k] {
                if dont_care(k) {
                    out.ignored_differences += 1;
                } else {
                    out.core_difference = Some(format!("flop {k} at clock {clock}"));
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}
