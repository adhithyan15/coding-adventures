//! # Mutation adequacy: would the claim set notice a wrong gate? (VER18 section 7.6)
//!
//! Section 7.2 gives every UNSAT row a control: one edit that the same obligation must find
//! SAT. That shows the pipeline can fail. It does not show that the claims **taken together**
//! would notice a fault at an arbitrary gate. This module is that audit:
//!
//! ```text
//!   netlist --mutant::mutants--> every single-site edit, stable ids
//!                    |
//!        for each mutant:   dead cell? ------------------------------> equivalent (dead)
//!                    |
//!          tier 1 (concrete, no solver)     each claim, in receipt order:
//!                    |                         enumeration (conclusive) or a seeded sample
//!                    |  killed? --> first claim that kills, method enumerated / sampled
//!                    v
//!          tier 2 (SAT, conflict budget)    each claim not settled by tier 1, in order:
//!                    |                         miter SAT + replay, or the engine's own prove
//!                    |  killed? --> first claim that kills, method sat
//!                    |  budget ran out anywhere (and nothing killed) --> unknown
//!                    v
//!               survived by every claim --> justify: exhaustive / sat-equal / inv-equal
//!                                           none applies --> GAP (a finding, never relabelled)
//! ```
//!
//! ## What "killed" means, and why a kill is trustworthy
//!
//! A kill is a counterexample to a claim **on the mutant**. A SAT model is decoded and replayed
//! on the concrete specification and on the independent cycle model (`prove::replayed_counterexample`,
//! the same code that reports a counterexample to a real obligation); an enumeration or a sample
//! evaluates the claim's specification concretely on the mutant's AIG. Nothing here treats a
//! solver's word as a verdict, and **a mutant that only times out is `Unknown`, never killed**.
//!
//! ## Why the attribution is deterministic
//!
//! Tier 1 visits the claims in the order given and then tier 2 does; the first claim whose check
//! kills is the one recorded. Every check is a pure function of the mutant (the sample uses a
//! fixed seed; `cdcl-sat` is deterministic), so two runs attribute every mutant identically.
//!
//! ## Equivalent mutants
//!
//! A survivor is justified by the first of: **dead** (no path to an output or flop pin, decided
//! before any claim runs), **exhaustive** (every state and input: same outputs and next state),
//! **sat-equal** (the same, as a SAT miter of original against mutant with a checked DRAT), and
//! **inv-equal** (the same on every state that satisfies the established invariant, whose own
//! rows the receipt cites). If none applies the mutant is a **gap**: the claim set accepts a
//! design that is not equivalent to the original on reachable states. A gap is reported as such.

use crate::claim::{Claim, Kind, SpecIo};
use crate::domain::Symbolic;
use crate::enumerate::{enum_work, enumerate};
use crate::error::{echo, Failure};
use crate::eval::{lanes_eval, machine_confirms, point_eval};
use crate::limits::{Limits, MAX_ENUM_WORK};
use crate::miter::{cone_digest, predicate_edge, set_digest, Miter};
use crate::mutant::{apply, Mutant, Site};
use crate::mutate::cone_cells;
use crate::prove::{check_checker_size, replayed_counterexample};
use crate::solve::{judge, model_satisfies, solve_cnf, Judged, Verdict};
use bit_blaster::aig::{Aig, Edge, Node};
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::Cnf;
use coding_adventures_sha256::sha256_hex;
use hnl_aig::{import, CutAig};
use hnl_flat::FlatNetlist;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// How a claim killed a mutant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KillMethod {
    /// A full enumeration of the claim against the mutant found a failing pattern.
    Enumerated,
    /// A seeded sample of concrete patterns found one.
    Sampled,
    /// The obligation is SAT on the mutant and the model replays.
    Sat,
}

impl KillMethod {
    /// The spelling of a receipt.
    pub fn as_str(self) -> &'static str {
        match self {
            KillMethod::Enumerated => "enumerated",
            KillMethod::Sampled => "sampled",
            KillMethod::Sat => "sat",
        }
    }
}

/// What a claim's concrete check (no solver) said about a mutant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quick {
    /// A concrete counterexample: killed.
    Killed(KillMethod),
    /// An exhaustive check found none: the claim holds on the mutant (conclusive).
    Holds,
    /// No counterexample found, and the check is not exhaustive.
    Inconclusive,
    /// The check could not run (message).
    Failed(String),
}

/// What a claim's solver check said about a mutant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Full {
    /// SAT, and the model replays: killed.
    Killed,
    /// UNSAT: the claim still holds on the mutant.
    Holds,
    /// No verdict (budget, or an error): never a kill.
    Unknown(String),
}

/// One claim, as the driver sees it.
pub trait Detector {
    /// The claim id (what the receipt names as the killer).
    fn id(&self) -> &str;
    /// The cheap check, run for every claim before any solver call.
    fn quick(&self, mutant: &FlatNetlist) -> Quick;
    /// The solver check.
    fn full(&self, mutant: &FlatNetlist) -> Full;
}

/// How a claim's netlist is made from the netlist being mutated (the identity for most claims;
/// the `dbg` claim of the CPU runs on the netlist with its state cut).
pub type Prepare<'a> = Box<dyn Fn(&FlatNetlist) -> Result<FlatNetlist, String> + 'a>;

/// A [`Claim`] as a [`Detector`].
pub struct ClaimDetector<'a> {
    claim: Claim<'a>,
    limits: Limits,
    prepare: Option<Prepare<'a>>,
    sample_words: usize,
}

/// The words (of 64 patterns each) of the seeded sample of a claim that is not enumerable.
pub const DEFAULT_SAMPLE_WORDS: usize = 64;

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// A seed that depends on the claim, so two claims do not draw the same patterns.
fn seed_of(id: &str) -> u64 {
    let h = sha256_hex(id.as_bytes());
    u64::from_str_radix(&h[..16], 16).unwrap_or(1) | 1
}

impl<'a> ClaimDetector<'a> {
    /// A detector for `claim` under `limits`, run on the mutated netlist itself.
    pub fn new(claim: Claim<'a>, limits: Limits) -> ClaimDetector<'a> {
        ClaimDetector {
            claim,
            limits,
            prepare: None,
            sample_words: DEFAULT_SAMPLE_WORDS,
        }
    }

    /// Run the claim on `prepare(mutant)` instead of the mutant.
    pub fn on_prepared(mut self, prepare: Prepare<'a>) -> ClaimDetector<'a> {
        self.prepare = Some(prepare);
        self
    }

    /// Draw `words` words of 64 patterns in the sampled check.
    pub fn with_sample_words(mut self, words: usize) -> ClaimDetector<'a> {
        self.sample_words = words;
        self
    }

    /// The digest the rows of this claim print in their `spec` column, derived without proving
    /// (VER18 7.6.5: the audit names the specification of every claim it ran, so a weakened
    /// specification under an unchanged id changes the receipt). `net` is the netlist the claim
    /// runs on.
    pub fn spec_digest(&self, net: &FlatNetlist) -> Result<String, String> {
        match self.claim.kind {
            Kind::Comb | Kind::Step => Ok(sha256_hex(&self.claim.spec_source)),
            Kind::Reset | Kind::Invariant | Kind::Bmc => {
                Ok(crate::induct::spec_digest(&self.claim))
            }
            Kind::Refine | Kind::ResetSecondForm => {
                let net = self.netlist(net)?;
                crate::refine_prove::claim_spec_digest(&self.claim, &net, &self.limits)
                    .map_err(|e| e.to_string())
            }
        }
    }

    fn netlist(&self, mutant: &FlatNetlist) -> Result<FlatNetlist, String> {
        match &self.prepare {
            Some(p) => p(mutant),
            None => Ok(mutant.clone()),
        }
    }

    fn cut_of(&self, net: &FlatNetlist) -> Result<CutAig, String> {
        import(net).map_err(|e| format!("the mutant cannot be imported: {}", echo(&e.to_string())))
    }

    fn enumerable(&self, cut: &CutAig) -> bool {
        cut.i.len() + cut.s.len() <= self.limits.enum_bits as usize
            && enum_work(cut, self.claim.has_native()) <= MAX_ENUM_WORK
    }

    /// A concrete counterexample, replayed: the claim's specification disagrees with the mutant's
    /// AIG at `(i, s)` **and** the cycle model (which shares no code with the AIG) sees the same
    /// disagreement. A point that does not replay is an internal error, never a kill.
    fn confirm(
        &self,
        net: &FlatNetlist,
        cut: &CutAig,
        (i, s): (&[bool], &[bool]),
    ) -> Result<bool, Failure> {
        let p = point_eval(&self.claim, cut, i, s, None)?;
        if !p.ok || !p.any_bad() {
            return Err(Failure::Internal(
                "a concrete counterexample does not replay on the specification".to_string(),
            ));
        }
        machine_confirms(
            "a mutation counterexample",
            &self.claim,
            net,
            cut,
            (i, s),
            None,
            &p,
        )?;
        Ok(true)
    }

    fn quick_block(&self, net: &FlatNetlist, cut: &CutAig) -> Result<Quick, Failure> {
        let (n_i, n_s) = (cut.i.len(), cut.s.len());
        if self.enumerable(cut) {
            let r = enumerate(&self.claim, cut, self.limits.enum_bits, None, None)?;
            let Some(p) = r.first_failing else {
                return Ok(Quick::Holds);
            };
            let bit = |k: usize| (p >> k) & 1 == 1;
            let i: Vec<bool> = (0..n_i).map(bit).collect();
            let s: Vec<bool> = (n_i..n_i + n_s).map(bit).collect();
            self.confirm(net, cut, (&i, &s))?;
            return Ok(Quick::Killed(KillMethod::Enumerated));
        }
        let mut rng = XorShift(seed_of(&self.claim.id));
        for w in 0..self.sample_words {
            // Word 0 is the corner pair (half the lanes all-zero, half all-one); the rest are
            // random.
            let draw = |rng: &mut XorShift| {
                if w == 0 {
                    0xFFFF_FFFF_0000_0000
                } else {
                    rng.next()
                }
            };
            let i: Vec<u64> = (0..n_i).map(|_| draw(&mut rng)).collect();
            let s: Vec<u64> = (0..n_s).map(|_| draw(&mut rng)).collect();
            let e = lanes_eval(&self.claim, cut, &i, &s, None)?;
            let bad = e.bad.iter().fold(0u64, |a, &b| a | b) & e.ok;
            if bad != 0 {
                let l = bad.trailing_zeros();
                let ib: Vec<bool> = i.iter().map(|x| (x >> l) & 1 == 1).collect();
                let sb: Vec<bool> = s.iter().map(|x| (x >> l) & 1 == 1).collect();
                self.confirm(net, cut, (&ib, &sb))?;
                return Ok(Quick::Killed(KillMethod::Sampled));
            }
        }
        Ok(Quick::Inconclusive)
    }

    /// The kind of the claim.
    pub fn kind(&self) -> Kind {
        self.claim.kind
    }
}

impl Detector for ClaimDetector<'_> {
    fn id(&self) -> &str {
        &self.claim.id
    }

    fn quick(&self, mutant: &FlatNetlist) -> Quick {
        if self.claim.kind.is_transition() {
            return Quick::Inconclusive;
        }
        let net = match self.netlist(mutant) {
            Ok(n) => n,
            Err(e) => return Quick::Failed(e),
        };
        let cut = match self.cut_of(&net) {
            Ok(c) => c,
            Err(e) => return Quick::Failed(e),
        };
        match self.quick_block(&net, &cut) {
            Ok(q) => q,
            Err(e) => Quick::Failed(e.to_string()),
        }
    }

    fn full(&self, mutant: &FlatNetlist) -> Full {
        let net = match self.netlist(mutant) {
            Ok(n) => n,
            Err(e) => return Full::Unknown(e),
        };
        if self.claim.kind.is_transition() {
            // The solver-only form of the claim's own obligations: no proof, no controls (a
            // control is a *further* check of a row that only exists when the claim holds).
            return match self.claim.kind {
                Kind::Refine | Kind::ResetSecondForm => {
                    crate::refine_prove::light_refine(&self.claim, &net, &self.limits)
                }
                _ => crate::induct::light_transition(&self.claim, &net, &self.limits),
            };
        }
        let cut = match self.cut_of(&net) {
            Ok(c) => c,
            Err(e) => return Full::Unknown(e),
        };
        let miter = match Miter::build(&self.claim, &cut, None, &self.limits) {
            Ok(m) => m,
            Err(e) => return Full::Unknown(e.to_string()),
        };
        let enc = miter.encode(true);
        if let Err(e) = check_checker_size(&enc.cnf) {
            return Full::Unknown(e.to_string());
        }
        match solve_cnf(&enc.cnf, self.limits.max_conflicts, false).verdict {
            Verdict::Unsat => Full::Holds,
            Verdict::Unknown => Full::Unknown("the conflict budget ran out".to_string()),
            Verdict::Sat(model) => {
                match replayed_counterexample(&self.claim, &net, &cut, &miter, &enc, &model) {
                    Failure::Counterexample(_) => Full::Killed,
                    other => Full::Unknown(other.to_string()),
                }
            }
        }
    }
}

/// Why a survivor is equivalent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Justification {
    /// The edited cell has no path to an output bit or a flop pin.
    Dead,
    /// Every state and input: same outputs and next state (patterns visited).
    Exhaustive(u64),
    /// The same, as a DRAT-checked SAT miter of the original against the mutant.
    SatEqual,
    /// The same on every state and input where the invariant claim of this id holds or its
    /// reset predicate is asserted (`Inv(s) OR Rst(i)`), DRAT-checked. `inv` and `rst` are the
    /// per-predicate digests **the invariant claim's own rows print** in their `iface` field
    /// (`inv=<hex>`, `rst=<hex>`), so a reader matches the two receipts by eye.
    InvEqual {
        /// The invariant claim's id, as the receipt cites it.
        id: String,
        /// The digest of the invariant's conjunct set (`iface inv=`).
        inv: String,
        /// The digest of the reset predicate (`iface rst=`), or `none`.
        rst: String,
    },
    /// The mutant satisfies every claim of the set (so it refines the specification exactly as
    /// the original does) and a seeded lockstep run of original and mutant from the reset image
    /// found no difference in any output or in any flop that is not declared a don't-care
    /// (`clocks` clocks compared; `ignored` differences seen in the don't-care flops). **Tested,
    /// not checked**: the run is a sample.
    AbsEqual {
        /// Clocks compared.
        clocks: usize,
        /// Differences seen in the declared don't-care flops.
        ignored: usize,
        /// Distinct states the original visited (a run that never moves says little).
        distinct: usize,
        /// Clocks on which the drawn input asserted reset (no draw avoided it).
        resets: usize,
    },
}

impl Justification {
    /// The form name of the receipt.
    pub fn form(&self) -> &'static str {
        match self {
            Justification::Dead => "dead",
            Justification::Exhaustive(_) => "exhaustive",
            Justification::SatEqual => "sat-equal",
            Justification::InvEqual { .. } => "inv-equal",
            Justification::AbsEqual { .. } => "abs-equal",
        }
    }

    /// The detail field of the receipt.
    pub fn detail(&self) -> String {
        match self {
            Justification::Dead => "no-path-to-output-or-flop".to_string(),
            Justification::Exhaustive(n) => format!("patterns={n}"),
            Justification::SatEqual => "drat-checked".to_string(),
            Justification::InvEqual { id, inv, rst } => format!("under={id},inv={inv},rst={rst}"),
            Justification::AbsEqual {
                clocks,
                ignored,
                distinct,
                resets,
            } => {
                format!(
                    "lockstep-clocks={clocks},distinct-states={distinct},resets={resets},dont-care-diffs={ignored}"
                )
            }
        }
    }

    /// The rung of the justification (VER18 7.6.5): `exhaustive` for every state and input
    /// enumerated, `checked` for a structural or DRAT-checked fact, `tested` for a sample.
    pub fn rung(&self) -> &'static str {
        match self {
            Justification::Exhaustive(_) => "exhaustive",
            Justification::Dead | Justification::SatEqual | Justification::InvEqual { .. } => {
                "checked"
            }
            Justification::AbsEqual { .. } => "tested",
        }
    }

    /// Whether the justification is structural, exhaustive or DRAT-checked (every form but the
    /// sampled lockstep run).
    pub fn is_checked(&self) -> bool {
        !matches!(self, Justification::AbsEqual { .. })
    }
}

/// What became of one mutant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Killed by `claim`, by `method`.
    Killed {
        /// The first claim that kills it.
        claim: String,
        /// How.
        method: KillMethod,
    },
    /// Survived every claim and is justified equivalent.
    Equivalent(Justification),
    /// Survived every claim and no justification applies: a gap in the claim set.
    Gap(String),
    /// No verdict within the budget: not a kill.
    Unknown(String),
}

/// A mutant and its outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutantResult {
    /// The stable id.
    pub id: String,
    /// Whether the mutant is a `const0`/`const1` tie of an observed bit.
    pub tie: bool,
    /// What became of it.
    pub outcome: Outcome,
}

/// Copy the nodes of `src` into `dst`, sharing `inputs` (one `dst` edge per `src` input).
/// Returns the `dst` edge of every `src` node, as a positive edge.
fn embed(dst: &mut Aig, src: &Aig, inputs: &[Edge]) -> Vec<Edge> {
    let mut map: Vec<Edge> = Vec::with_capacity(src.num_nodes());
    for n in 0..src.num_nodes() {
        let e = match src.node(n) {
            Node::False => Edge::FALSE,
            Node::Input(k) => inputs.get(k).copied().unwrap_or(Edge::FALSE),
            Node::And(a, b) => {
                let (ea, eb) = (lift(&map, a), lift(&map, b));
                dst.and(ea, eb)
            }
        };
        map.push(e);
    }
    map
}

fn lift(map: &[Edge], e: Edge) -> Edge {
    let base = map.get(e.node()).copied().unwrap_or(Edge::FALSE);
    if e.is_complemented() {
        !base
    } else {
        base
    }
}

/// What [`product_check`] found.
struct Product {
    /// A difference (`Some`), or `None` for "equal on everything asserted".
    witness: Option<String>,
    /// With an invariant: why it cannot be leaned on (it has no model), if so.
    unusable: Option<String>,
}

/// The outputs and next-state bits of both cuts must line up before they are zipped.
fn same_shape(orig: &CutAig, mutant: &CutAig) -> Result<(), Failure> {
    if orig.i.len() != mutant.i.len()
        || orig.s.len() != mutant.s.len()
        || orig.o.len() != mutant.o.len()
        || orig.d.len() != mutant.d.len()
    {
        return Err(Failure::Internal(
            "the mutant has a different interface from the original".to_string(),
        ));
    }
    Ok(())
}

/// Is `mutant` equal to `orig` on every output bit and next-state bit, for every state and
/// input (optionally only where `inv` holds **or its reset predicate is asserted**: a state
/// outside the invariant is allowed exactly when the input asserts reset)?
fn product_check(
    orig: &CutAig,
    mutant: &CutAig,
    inv: Option<&Claim<'_>>,
    limits: &Limits,
) -> Result<Product, Failure> {
    same_shape(orig, mutant)?;
    let mut dst = Aig::new();
    let ins: Vec<Edge> = (0..orig.i.len() + orig.s.len())
        .map(|_| dst.input())
        .collect();
    let ma = embed(&mut dst, &orig.aig, &ins);
    let mb = embed(&mut dst, &mutant.aig, &ins);
    let mut diffs = Vec::new();
    for (&a, &b) in orig
        .o
        .iter()
        .zip(&mutant.o)
        .chain(orig.d.iter().zip(&mutant.d))
    {
        let (x, y) = (lift(&ma, a), lift(&mb, b));
        diffs.push(dst.xor(x, y));
    }
    let diff = dst.or_all(&diffs);
    let mut sym = Symbolic::new(dst, limits.max_ands);
    let sym_id = sym.id();
    let mut inv_edges = Vec::new();
    let mut rst_edge: Option<Edge> = None;
    if let Some(c) = inv {
        let io = SpecIo {
            inputs: orig
                .input_ports
                .iter()
                .map(|p| BitVec {
                    bits: p.bits.bits.iter().map(|&e| lift(&ma, e)).collect(),
                })
                .collect::<Vec<BitVec>>(),
            state: BitVec {
                bits: orig.s.iter().map(|&e| lift(&ma, e)).collect(),
            },
        };
        for k in &c.invs {
            if let Some(e) = predicate_edge(&mut sym, sym_id, Some(&k.sym), &io, "invariant")? {
                inv_edges.push(e);
            }
        }
        rst_edge = predicate_edge(
            &mut sym,
            sym_id,
            c.rst.as_ref().map(|k| &k.sym),
            &io,
            "reset",
        )?;
    }
    let mut aig = sym.into_aig();
    // `Inv(s) OR Rst(i)`: the state may violate the invariant only where the input asserts
    // reset. With no `Rst` it is `Inv(s)`.
    let guard: Option<Edge> = if inv.is_some() {
        let all = aig.and_all(&inv_edges);
        Some(match rst_edge {
            Some(r) => aig.or(all, r),
            None => all,
        })
    } else {
        None
    };
    let mut unusable: Option<String> = None;
    if inv.is_some() && guard.is_some() {
        // The invariant must have a model, or the comparison below is vacuously equal. It is
        // the invariant itself, not `Inv OR Rst`: a satisfiable `Rst` would excuse an empty one.
        let mut c0 = Cnf::new(0);
        let mut t0 = Tseitin::new();
        let only_inv = aig.and_all(&inv_edges);
        t0.assert_true(&aig, only_inv, &mut c0);
        check_checker_size(&c0)?;
        unusable = match solve_cnf(&c0, limits.max_conflicts, false).verdict {
            Verdict::Sat(model) => {
                // The model is replayed, as every other model here is: the formula agrees and
                // so does the graph evaluated on the decoded point.
                let point: Vec<bool> = (0..aig.num_inputs())
                    .map(|k| t0.input_value(&aig, k, &model).unwrap_or(false))
                    .collect();
                if !model_satisfies(&c0, &model) || !aig.eval(only_inv, &point) {
                    return Err(Failure::Internal(
                        "the model of the invariant does not replay".to_string(),
                    ));
                }
                None
            }
            Verdict::Unsat => Some("the invariant has no model".to_string()),
            Verdict::Unknown => Some("no verdict on whether the invariant has a model".to_string()),
        };
    }
    if unusable.is_some() {
        return Ok(Product {
            witness: None,
            unusable: unusable.take(),
        });
    }
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    if let Some(g) = guard {
        t.assert_true(&aig, g, &mut cnf);
    }
    t.assert_true(&aig, diff, &mut cnf);
    check_checker_size(&cnf)?;
    let out = solve_cnf(&cnf, limits.max_conflicts, true);
    let done = |witness| Product {
        witness,
        unusable: None,
    };
    match judge(&cnf, &out, limits)? {
        Judged::Holds(_) => Ok(done(None)),
        Judged::Model(model) => {
            let val = |k: usize| t.input_value(&aig, k, &model).unwrap_or(false);
            let i: String = (0..orig.i.len())
                .map(|k| if val(k) { '1' } else { '0' })
                .collect();
            let s: String = (orig.i.len()..orig.i.len() + orig.s.len())
                .map(|k| if val(k) { '1' } else { '0' })
                .collect();
            Ok(done(Some(format!(
                "differs at input {} state {}",
                clip(&i),
                clip(&s)
            ))))
        }
    }
}

/// The digests an invariant claim's own rows print in their `iface` field: `inv=` is
/// [`set_digest`] of the structural digest of each conjunct built over `cut`, `rst=` the digest
/// of the reset predicate (`none` when the claim has none). Same functions, same graph, so the
/// values equal the ones in the committed receipt of the claim.
fn invariant_digests(
    claim: &Claim<'_>,
    cut: &CutAig,
    limits: &Limits,
) -> Result<(String, String), Failure> {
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
    let mut parts = Vec::new();
    let mut edges = Vec::new();
    for k in &claim.invs {
        if let Some(e) = predicate_edge(&mut sym, sym_id, Some(&k.sym), &io, "invariant")? {
            edges.push(e);
        }
    }
    let rst = predicate_edge(
        &mut sym,
        sym_id,
        claim.rst.as_ref().map(|k| &k.sym),
        &io,
        "reset",
    )?;
    let aig = sym.into_aig();
    for e in edges {
        parts.push(cone_digest(&aig, e));
    }
    Ok((
        set_digest(&parts),
        rst.map_or_else(|| "none".to_string(), |e| cone_digest(&aig, e)),
    ))
}

fn clip(s: &str) -> String {
    if s.len() > 64 {
        format!("{}...", &s[..64])
    } else {
        s.to_string()
    }
}

/// Exhaustive comparison of two cuts, 64 patterns a word. `Ok(None)` is "equal everywhere".
fn exhaustive_check(orig: &CutAig, mutant: &CutAig) -> Result<Option<u64>, Failure> {
    same_shape(orig, mutant)?;
    let (n_i, n_s) = (orig.i.len(), orig.s.len());
    let n = n_i + n_s;
    let total: u64 = 1 << n;
    let words = total.div_ceil(64);
    const LANE: [u64; 6] = [
        0xAAAA_AAAA_AAAA_AAAA,
        0xCCCC_CCCC_CCCC_CCCC,
        0xF0F0_F0F0_F0F0_F0F0,
        0xFF00_FF00_FF00_FF00,
        0xFFFF_0000_FFFF_0000,
        0xFFFF_FFFF_0000_0000,
    ];
    for w in 0..words {
        let base = w * 64;
        let valid: u64 = if total - base >= 64 {
            !0
        } else {
            (1u64 << (total - base)) - 1
        };
        let all: Vec<u64> = (0..n)
            .map(|k| {
                if k < 6 {
                    LANE[k]
                } else if (base >> k) & 1 == 1 {
                    !0
                } else {
                    0
                }
            })
            .collect();
        let (iw, sw) = all.split_at(n_i);
        let a = orig
            .step64(iw, sw)
            .map_err(|e| Failure::Internal(format!("step64: {e}")))?;
        let b = mutant
            .step64(iw, sw)
            .map_err(|e| Failure::Internal(format!("step64: {e}")))?;
        let diff =
            a.o.iter()
                .zip(&b.o)
                .chain(a.d.iter().zip(&b.d))
                .fold(0u64, |acc, (x, y)| acc | (x ^ y));
        if diff & valid != 0 {
            return Ok(Some(base + u64::from((diff & valid).trailing_zeros())));
        }
    }
    Ok(None)
}

/// The lockstep run that backs the last justification: where to start, what to ignore, how long.
#[derive(Clone, Copy)]
pub struct LockstepCfg<'c, 'a> {
    /// A claim whose reset predicate says how to assert reset (the reset image is one such
    /// clock from the all-zero state).
    pub rst: &'c Claim<'a>,
    /// The flops (by index) whose differences are tolerated and counted: the don't-care state of
    /// the specification's abstraction.
    pub dont_care: &'c [usize],
    /// Clocks to run after the reset image.
    pub clocks: usize,
    /// The seed of the inputs.
    pub seed: u64,
}

/// What a survivor may lean on, beyond the unrestricted comparisons.
#[derive(Clone, Copy, Default)]
pub struct JustifyCtx<'c, 'a> {
    /// The invariant claims the survivors may lean on, each with the id the receipt cites for
    /// it, tried in order (the first under which the mutant is equal is cited).
    pub invs: &'c [(&'c Claim<'a>, &'c str)],
    /// The lockstep run.
    pub lockstep: Option<LockstepCfg<'c, 'a>>,
}

/// Justify a survivor, or say why none applies. `Ok(Err(why))` is a gap.
///
/// The forms are tried in order of strength (module documentation): exhaustive, sat-equal,
/// inv-equal, then the sampled lockstep (`abs-equal`). The last is reached only when the
/// DRAT-checked comparisons found a difference, and it is **only** as strong as a sample.
pub fn justify(
    orig: &FlatNetlist,
    mutant: &FlatNetlist,
    ctx: &JustifyCtx<'_, '_>,
    limits: &Limits,
) -> Result<Result<Justification, String>, Failure> {
    let oc = import(orig).map_err(|e| Failure::Internal(format!("original: {e}")))?;
    let mc = import(mutant).map_err(|e| Failure::Internal(format!("mutant: {e}")))?;
    let n = oc.i.len() + oc.s.len();
    // The unrestricted comparison: exhaustive when small, else the product miter. A difference
    // is not yet a gap: it may be confined to states the invariant excludes or the run never
    // reaches, so the restricted forms below still get their turn.
    let mut why = if n <= limits.enum_bits as usize && n <= 26 {
        match exhaustive_check(&oc, &mc)? {
            None => return Ok(Ok(Justification::Exhaustive(1u64 << n))),
            Some(p) => format!("differs at pattern {p}"),
        }
    } else {
        match product_check(&oc, &mc, None, limits)?.witness {
            None => return Ok(Ok(Justification::SatEqual)),
            Some(w) => w,
        }
    };
    for (claim, id) in ctx.invs {
        let p = product_check(&oc, &mc, Some(claim), limits)?;
        if let Some(u) = p.unusable {
            why.push_str(&format!("; invariant {id} is unusable: {u}"));
        } else if p.witness.is_none() {
            let (inv, rst) = invariant_digests(claim, &oc, limits)?;
            return Ok(Ok(Justification::InvEqual {
                id: (*id).to_string(),
                inv,
                rst,
            }));
        } else {
            why.push_str(&format!("; also under the invariant {id}"));
        }
    }
    if let Some(l) = &ctx.lockstep {
        let r = crate::vacuity::lockstep(orig, mutant, l, limits)?;
        if let Some(d) = r.core_difference {
            why.push_str(&format!("; lockstep difference: {d}"));
        } else {
            return Ok(Ok(Justification::AbsEqual {
                clocks: r.clocks,
                ignored: r.ignored_differences,
                distinct: r.distinct_states,
                resets: r.resets_applied,
            }));
        }
    }
    Ok(Err(why))
}

/// Run one mutant against the claim set and say what became of it.
///
/// `dets` are the claims of the netlist's claim set in receipt order. Tier 1 runs every claim's
/// concrete check first; tier 2 runs the solver checks of the claims tier 1 did not settle.
pub fn judge_mutant(
    orig: &FlatNetlist,
    m: &Mutant,
    in_cone: &[bool],
    dets: &[&dyn Detector],
    ctx: &JustifyCtx<'_, '_>,
    limits: &Limits,
) -> MutantResult {
    let tie = m.is_tie();
    let done = |outcome| MutantResult {
        id: m.id.clone(),
        tie,
        outcome,
    };
    if let Site::Cell(j) = m.site {
        if !in_cone.get(j).copied().unwrap_or(true) {
            return done(Outcome::Equivalent(Justification::Dead));
        }
    }
    let Some(mutant) = apply(orig, m) else {
        return done(Outcome::Unknown("the edit does not apply".to_string()));
    };
    let mut pending: Vec<&dyn Detector> = Vec::new();
    let mut unknown: Option<String> = None;
    for d in dets {
        match d.quick(&mutant) {
            Quick::Killed(method) => {
                return done(Outcome::Killed {
                    claim: d.id().to_string(),
                    method,
                })
            }
            Quick::Holds => {}
            Quick::Inconclusive => pending.push(*d),
            Quick::Failed(e) => {
                unknown.get_or_insert(format!("{}: {e}", d.id()));
            }
        }
    }
    for d in pending {
        match d.full(&mutant) {
            Full::Killed => {
                return done(Outcome::Killed {
                    claim: d.id().to_string(),
                    method: KillMethod::Sat,
                })
            }
            Full::Holds => {}
            Full::Unknown(e) => {
                unknown.get_or_insert(format!("{}: {e}", d.id()));
            }
        }
    }
    if let Some(e) = unknown {
        return done(Outcome::Unknown(e));
    }
    match justify(orig, &mutant, ctx, limits) {
        Ok(Ok(j)) => done(Outcome::Equivalent(j)),
        Ok(Err(why)) => done(Outcome::Gap(why)),
        Err(e) => done(Outcome::Unknown(format!("justification: {e}"))),
    }
}

/// The cone of `orig`, as [`judge_mutant`] wants it.
pub fn cone_of(orig: &FlatNetlist) -> Vec<bool> {
    cone_cells(orig)
}

/// The counts of a target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Mutants.
    pub mutants: usize,
    /// Killed by a claim.
    pub killed: usize,
    /// Justified equivalent.
    pub equivalent: usize,
    /// No verdict.
    pub unknown: usize,
    /// Survivors with no justification.
    pub gaps: usize,
}

/// Everything the receipt says about one netlist.
#[derive(Clone, Debug)]
pub struct TargetReport {
    /// The name the receipt gives it (`gate/ingot4/cpu-w8`).
    pub target: String,
    /// The module name.
    pub module: String,
    /// The HNLF identity of the original.
    pub netlist: String,
    /// Cells and flops of the original.
    pub cells: usize,
    /// Flops of the original.
    pub flops: usize,
    /// The claim ids of the set, in receipt order.
    pub claims: Vec<String>,
    /// The `spec` digest of each claim, parallel to `claims` (what the rows of the claim print
    /// in their `spec` column); empty when the caller gives none. The receipt prints
    /// `id@digest`, so a weakened specification under an unchanged id changes the receipt.
    pub specs: Vec<String>,
    /// One result per mutant of the run, in mutant-list order.
    pub results: Vec<MutantResult>,
}

impl TargetReport {
    /// The counts.
    pub fn counts(&self) -> Counts {
        let mut c = Counts {
            mutants: self.results.len(),
            ..Counts::default()
        };
        for r in &self.results {
            match r.outcome {
                Outcome::Killed { .. } => c.killed += 1,
                Outcome::Equivalent(_) => c.equivalent += 1,
                Outcome::Unknown(_) => c.unknown += 1,
                Outcome::Gap(_) => c.gaps += 1,
            }
        }
        c
    }

    /// The `claims` field of the `mutation` line: ids, each followed by `@<spec digest>` when
    /// the report has the digests.
    pub fn claims_field(&self) -> String {
        self.claims
            .iter()
            .enumerate()
            .map(|(k, c)| match self.specs.get(k) {
                Some(d) => format!("{c}@{d}"),
                None => c.clone(),
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// One tab-separated line per mutant.
    fn table_line(r: &MutantResult) -> String {
        match &r.outcome {
            Outcome::Killed { claim, method } => {
                format!("{}\tkilled\t{claim}\t{}", r.id, method.as_str())
            }
            Outcome::Equivalent(j) => format!("{}\tequivalent\t{}\t{}", r.id, j.form(), j.detail()),
            Outcome::Gap(w) => format!("{}\tgap\t-\t{}", r.id, echo(w)),
            Outcome::Unknown(w) => format!("{}\tunknown\t-\t{}", r.id, echo(w)),
        }
    }

    /// The SHA-256 of the whole per-mutant table, **sorted** (so one changed verdict changes the
    /// receipt, and the order the mutants were listed or run in does not).
    pub fn table_digest(&self) -> String {
        let mut lines: Vec<String> = self.results.iter().map(Self::table_line).collect();
        lines.sort();
        let mut t = String::new();
        for l in &lines {
            t.push_str(l);
            t.push('\n');
        }
        sha256_hex(t.as_bytes())
    }

    /// Whether every equivalent is structural, exhaustive or DRAT-checked.
    pub fn all_checked(&self) -> bool {
        self.results.iter().all(|r| match &r.outcome {
            Outcome::Equivalent(j) => j.is_checked(),
            _ => true,
        })
    }

    /// Kills per claim, then per method: `(claim, enumerated, sampled, sat)` in claim order.
    pub fn kills_by_claim(&self) -> Vec<(String, [usize; 3])> {
        let mut by: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
        for r in &self.results {
            if let Outcome::Killed { claim, method } = &r.outcome {
                let slot = match method {
                    KillMethod::Enumerated => 0,
                    KillMethod::Sampled => 1,
                    KillMethod::Sat => 2,
                };
                by.entry(claim.as_str()).or_default()[slot] += 1;
            }
        }
        self.claims
            .iter()
            .filter_map(|c| by.get(c.as_str()).map(|v| (c.clone(), *v)))
            .collect()
    }

    /// The receipt lines of this target: `mutation`, then one `kill` per killing claim, then
    /// one `equivalent` per equivalent mutant, then a `gap` or `unknown` line for each of those.
    pub fn render(&self, label: &str) -> String {
        let c = self.counts();
        let mut out = String::new();
        let _ = writeln!(
            out,
            "mutation {} module {} netlist {} cells {} flops {} claims {} mutants {} killed {} equivalent {} unknown {} gaps {} table {} label {}",
            self.target,
            self.module,
            self.netlist,
            self.cells,
            self.flops,
            self.claims_field(),
            c.mutants,
            c.killed,
            c.equivalent,
            c.unknown,
            c.gaps,
            self.table_digest(),
            crate::labels::label_token(label),
        );
        for (claim, [e, s, q]) in self.kills_by_claim() {
            let _ = writeln!(
                out,
                "kill {} {claim} killed {} enumerated {e} sampled {s} sat {q}",
                self.target,
                e + s + q
            );
        }
        for r in &self.results {
            match &r.outcome {
                Outcome::Equivalent(j) => {
                    let _ = writeln!(
                        out,
                        "equivalent {} {} form {} rung {} detail {}",
                        self.target,
                        r.id,
                        j.form(),
                        j.rung(),
                        j.detail()
                    );
                }
                Outcome::Gap(w) => {
                    let _ = writeln!(out, "gap {} {} detail {}", self.target, r.id, token(w));
                }
                Outcome::Unknown(w) => {
                    let _ = writeln!(out, "unknown {} {} detail {}", self.target, r.id, token(w));
                }
                Outcome::Killed { .. } => {}
            }
        }
        out
    }
}

/// A free text as one receipt token (no space, tab or newline).
fn token(text: &str) -> String {
    echo(text).replace(' ', "_")
}

/// The seeded, deterministic sample of a mutant list: every `stride`-th mutant starting at
/// `offset` (`stride` 1 is the whole list). A pure function of the list.
pub fn sample(all: &[Mutant], stride: usize, offset: usize) -> Vec<Mutant> {
    let stride = stride.max(1);
    all.iter()
        .enumerate()
        .filter(|(k, _)| k % stride == offset % stride)
        .map(|(_, m)| m.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::{forbidden_word_in, LABEL_MUTATION, LABEL_MUTATION_TESTED, LABEL_VACUITY};

    #[test]
    fn the_new_labels_use_no_forbidden_word() {
        for l in [LABEL_MUTATION, LABEL_MUTATION_TESTED, LABEL_VACUITY] {
            assert_eq!(forbidden_word_in(l), None, "{l}");
        }
    }

    #[test]
    fn a_sample_label_never_claims_every_mutant() {
        use crate::labels::{is_full_mutation_label, label_token, mutation_label};
        assert_eq!(mutation_label(1, true), LABEL_MUTATION);
        assert_eq!(mutation_label(0, false), LABEL_MUTATION_TESTED);
        for checked in [true, false] {
            let l = mutation_label(16, checked);
            assert!(l.contains("every sampled mutant (1 in 16)"), "{l}");
            assert!(!l.contains("every single-site mutant"), "{l}");
            assert_eq!(forbidden_word_in(&l), None);
            assert!(!is_full_mutation_label(&label_token(&l)));
        }
        assert!(is_full_mutation_label(&label_token(LABEL_MUTATION)));
        assert!(is_full_mutation_label(&label_token(LABEL_MUTATION_TESTED)));
    }

    #[test]
    fn a_stride_one_sample_is_the_whole_list_and_others_partition_it() {
        let all: Vec<Mutant> = (0..10)
            .map(|k| Mutant {
                id: format!("c{k}/x"),
                site: Site::Cell(k),
                edit: crate::mutant::Edit::MuxSwap,
            })
            .collect();
        assert_eq!(sample(&all, 1, 0), all);
        let mut seen: Vec<String> = (0..3)
            .flat_map(|o| sample(&all, 3, o))
            .map(|m| m.id)
            .collect();
        seen.sort();
        let mut want: Vec<String> = all.iter().map(|m| m.id.clone()).collect();
        want.sort();
        assert_eq!(seen, want);
        assert_eq!(sample(&all, 0, 0), all, "stride 0 is read as 1");
    }

    #[test]
    fn a_justification_names_its_form_and_detail() {
        assert_eq!(Justification::Dead.form(), "dead");
        assert_eq!(Justification::Exhaustive(8).detail(), "patterns=8");
        assert_eq!(Justification::SatEqual.form(), "sat-equal");
        let inv = Justification::InvEqual {
            id: "x".into(),
            inv: "d".into(),
            rst: "r".into(),
        };
        assert_eq!(inv.detail(), "under=x,inv=d,rst=r");
        assert_eq!(inv.rung(), "checked");
        assert_eq!(Justification::Exhaustive(1).rung(), "exhaustive");
        assert_eq!(
            Justification::AbsEqual {
                clocks: 1,
                ignored: 0,
                distinct: 1,
                resets: 0
            }
            .rung(),
            "tested"
        );
        assert!(Justification::Dead.is_checked());
        assert_eq!(KillMethod::Sat.as_str(), "sat");
        assert_eq!(KillMethod::Enumerated.as_str(), "enumerated");
        assert_eq!(KillMethod::Sampled.as_str(), "sampled");
    }

    fn report(results: Vec<MutantResult>) -> TargetReport {
        TargetReport {
            target: "t".into(),
            module: "m".into(),
            netlist: "n".into(),
            cells: 1,
            flops: 0,
            claims: vec!["a".into(), "b".into()],
            specs: Vec::new(),
            results,
        }
    }

    fn r(id: &str, outcome: Outcome) -> MutantResult {
        MutantResult {
            id: id.into(),
            tie: false,
            outcome,
        }
    }

    #[test]
    fn counts_kills_and_digest_follow_the_results() {
        let rep = report(vec![
            r(
                "c0/x",
                Outcome::Killed {
                    claim: "b".into(),
                    method: KillMethod::Sat,
                },
            ),
            r(
                "c1/x",
                Outcome::Killed {
                    claim: "a".into(),
                    method: KillMethod::Enumerated,
                },
            ),
            r("c2/x", Outcome::Equivalent(Justification::Dead)),
            r("c3/x", Outcome::Gap("why".into())),
            r("c4/x", Outcome::Unknown("slow".into())),
        ]);
        let c = rep.counts();
        assert_eq!(
            c,
            Counts {
                mutants: 5,
                killed: 2,
                equivalent: 1,
                unknown: 1,
                gaps: 1
            }
        );
        // Kills come out in claim order, not killer-name order.
        assert_eq!(
            rep.kills_by_claim(),
            vec![("a".to_string(), [1, 0, 0]), ("b".to_string(), [0, 0, 1])]
        );
        let text = rep.render("L");
        assert!(text.starts_with("mutation t module m netlist n cells 1 flops 0 claims a,b mutants 5 killed 2 equivalent 1 unknown 1 gaps 1 table "));
        assert!(text.contains("kill t a killed 1 enumerated 1 sampled 0 sat 0\n"));
        assert!(text.contains(
            "equivalent t c2/x form dead rung checked detail no-path-to-output-or-flop\n"
        ));
        assert!(text.contains("gap t c3/x detail why\n"));
        assert!(text.contains("unknown t c4/x detail slow\n"));
        // One changed verdict changes the digest.
        let mut other = rep.clone();
        other.results[2].outcome = Outcome::Equivalent(Justification::SatEqual);
        assert_ne!(rep.table_digest(), other.table_digest());
        assert!(rep.all_checked());
    }
}
