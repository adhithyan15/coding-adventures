//! # The miter: "is there an input on which the netlist and the specification differ?"
//!
//! VER18 section 6.1. Both sides are built over the **same AIG inputs**: the cut AIG of the
//! netlist already reads them, and the specification, run in the [`Symbolic`] domain, is handed
//! the very same edges. The miter is one edge `Bad`, true exactly when they can disagree:
//!
//! ```text
//!   inputs i, state s (shared AIG inputs)
//!      |
//!      +--> netlist cut  o(s,i), d(s,i)  ---\
//!      |                                     XOR bitwise, OR all --> Bad
//!      +--> specification (BvDomain)     ---/
//!
//!   CNF  =  Tseitin( Env )  and  Tseitin( Inv )  and  Tseitin( Bad )      one CNF, every
//!           clause a unit assertion, NO solver assumptions (VER18 6.3)    constraint a unit
//! ```
//!
//! ## The negated property is derived (VER18 6.2)
//!
//! The lesson `a-sat-miter-must-derive-its-negated-invariant-from-the-transition`: a miter
//! that *fixes* a variable to the value the property wants, excludes the bad region, and then
//! asks whether the bad region is reachable is UNSAT for free. Here `Bad` is computed from the
//! netlist's own output and **next-state edges** (`cut.o`, `cut.d`), compared bit by bit with
//! the specification, while `Env` and `Inv` are separate constraints on the free variables.
//! Nothing is fixed to a "should be" value, so a transition that breaks the specification is
//! itself the satisfying assignment. The controls (section 7) check this on every run.
//!
//! ## Structural checks (VER18 5.4)
//!
//! * `Env` is a predicate over **input bits only**. The AIG cone of its edge is walked; if it
//!   reaches a state input the claim is refused with `HW10`. A state constraint smuggled in as
//!   an environment is an unproved assumption.
//! * `Inv` is a predicate over **state bits only** (`P(s)`): a cone that reaches a primary
//!   input is refused too, so an input constraint cannot enter as an invariant.
//!
//! The cone walk is iterative (an explicit stack) and visits each node once.
//!
//! ## Digests of cones
//!
//! [`cone_digest`] hashes the canonical sub-AIG of an edge (node indices are canonical because
//! construction is deterministic), so the receipt's `iface` field binds the row to the exact
//! predicates its CNF was built from.

use crate::claim::{Claim, SpecIo, SpecOut};
use crate::domain::{BvDomain, Symbolic};
use crate::error::{Code, Failure};
use crate::eval::{check_out_shape, groups};
use crate::limits::Limits;
use bit_blaster::aig::{Aig, Edge, Node};
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::Cnf;
use coding_adventures_sha256::Sha256Hasher;
use hnl_aig::CutAig;

/// The miter of one claim against one cut, before encoding.
pub(crate) struct Miter {
    /// The graph: the cut AIG plus the specification, the constraints and the XORs.
    pub aig: Aig,
    /// `Bad`: true exactly where a compared bit differs.
    pub bad: Edge,
    /// The environment predicate's edge, if the claim has one.
    pub env: Option<Edge>,
    /// The invariant predicate's edge, if the claim has one.
    pub inv: Option<Edge>,
    /// Primary input bits (AIG inputs `0..n_i`).
    pub n_i: usize,
    /// State bits (AIG inputs `n_i..n_i+n_s`).
    pub n_s: usize,
}

/// A CNF and the encoder that made it (the encoder maps AIG inputs back from a model).
pub(crate) struct Encoded {
    pub cnf: Cnf,
    pub tseitin: Tseitin,
}

fn hw10(what: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw10, what)
}

/// What an edge's cone reaches: `(primary input, state input)`.
pub(crate) fn cone_reach(aig: &Aig, root: Edge, n_i: usize) -> (bool, bool) {
    let mut seen = vec![false; aig.num_nodes()];
    let mut stack = vec![root.node()];
    let (mut reaches_i, mut reaches_s) = (false, false);
    while let Some(n) = stack.pop() {
        if seen[n] {
            continue;
        }
        seen[n] = true;
        match aig.node(n) {
            Node::False => {}
            Node::Input(k) => {
                if k < n_i {
                    reaches_i = true;
                } else {
                    reaches_s = true;
                }
            }
            Node::And(a, b) => {
                stack.push(a.node());
                stack.push(b.node());
            }
        }
    }
    (reaches_i, reaches_s)
}

/// SHA-256 (hex) of the canonical sub-AIG of `root`: every node of its cone in index order,
/// as `tag, operand edges`, then the root edge itself. Nodes are named by their **rank within
/// the cone**, not by their index in the whole graph, so the same predicate built over a
/// different netlist (a mutant, say) has the same digest; that is what makes a drift between
/// two builds of the predicate detectable ([`Miter::predicates`]).
pub(crate) fn cone_digest(aig: &Aig, root: Edge) -> String {
    let mut seen = vec![false; aig.num_nodes()];
    let mut stack = vec![root.node()];
    while let Some(n) = stack.pop() {
        if seen[n] {
            continue;
        }
        seen[n] = true;
        if let Node::And(a, b) = aig.node(n) {
            stack.push(a.node());
            stack.push(b.node());
        }
    }
    let mut rank = vec![0u32; seen.len()];
    for (r, n) in (0..seen.len()).filter(|&n| seen[n]).enumerate() {
        rank[n] = r as u32;
    }
    let raw = |e: Edge| (rank[e.node()] << 1) | u32::from(e.is_complemented());
    let mut h = Sha256Hasher::new();
    for n in (0..seen.len()).filter(|&n| seen[n]) {
        h.update(&rank[n].to_be_bytes());
        match aig.node(n) {
            Node::False => h.update(&[0]),
            Node::Input(k) => {
                h.update(&[1]);
                h.update(&(k as u32).to_be_bytes());
            }
            Node::And(a, b) => {
                h.update(&[2]);
                h.update(&raw(a).to_be_bytes());
                h.update(&raw(b).to_be_bytes());
            }
        }
    }
    h.update(&raw(root).to_be_bytes());
    h.hex_digest()
}

/// The digests of a miter's constraint cones: `(env, inv)`.
pub(crate) type PredicateDigests = (Option<String>, Option<String>);

impl Miter {
    /// Build the miter of `claim` against `cut`. `flip = Some(g)` negates the specification's
    /// bits of group `g` (the spec-side control).
    pub fn build(
        claim: &Claim<'_>,
        cut: &CutAig,
        flip: Option<usize>,
        limits: &Limits,
    ) -> Result<Miter, Failure> {
        let (n_i, n_s) = (cut.i.len(), cut.s.len());
        let mut sym = Symbolic::new(cut.aig.clone(), limits.max_ands);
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
        let SpecOut { outputs, next } = (claim.sym)(&mut sym, &io);
        let env = predicate_edge(
            &mut sym,
            claim.env.as_ref().map(|c| &c.sym),
            &io,
            "environment",
        )?;
        let inv = predicate_edge(
            &mut sym,
            claim.inv.as_ref().map(|c| &c.sym),
            &io,
            "invariant",
        )?;
        if let Some(f) = sym.fault() {
            return Err(match f {
                crate::domain::DomainFault::TooLarge { .. } => Failure::finding(
                    Code::Hw01,
                    format!("the miter is over its size budget: {f}"),
                ),
                _ => hw10(format!(
                    "the specification misused a bit-vector operation: {f}"
                )),
            });
        }
        let widths: Vec<usize> = outputs.iter().map(BitVec::width).collect();
        check_out_shape(&widths, next.as_ref().map(BitVec::width), cut, claim.kind)?;

        // Every edge the claim handed back must name a node of *this* graph. A claim that
        // smuggles in an edge of some other `Aig` would index past the node table when the
        // XORs or the Tseitin encoder read it; refuse it as a misuse instead.
        let nodes = sym.aig().num_nodes();
        let foreign = outputs
            .iter()
            .chain(next.iter())
            .flat_map(|g| g.bits.iter())
            .chain(env.iter())
            .chain(inv.iter())
            .any(|e| e.node() >= nodes);
        if foreign {
            return Err(hw10(
                "the claim returned an edge that is not a node of the miter's graph (an edge of a foreign AIG?)",
            ));
        }

        // Structural checks of section 5.4: the cones, walked iteratively.
        if let Some(e) = env {
            if cone_reach(sym.aig(), e, n_i).1 {
                return Err(hw10(
                    "the environment predicate reads a state bit; a state constraint enters only through an established invariant",
                ));
            }
        }
        if let Some(e) = inv {
            if cone_reach(sym.aig(), e, n_i).0 {
                return Err(hw10(
                    "the invariant predicate reads a primary input bit; an input constraint belongs to the environment",
                ));
            }
        }

        // Bad = OR over every compared bit of (impl XOR spec): derived from the cut's own
        // output and next-state edges, never restated (VER18 6.2).
        let mut spec_groups: Vec<BitVec> = outputs;
        if let Some(n) = next {
            spec_groups.push(n);
        }
        let mut diffs: Vec<Edge> = Vec::new();
        for (g, spec) in spec_groups.iter().enumerate() {
            let imp: &[Edge] = if g < cut.output_ports.len() {
                &cut.output_ports[g].bits.bits
            } else {
                &cut.d
            };
            for (&a, &b) in imp.iter().zip(&spec.bits) {
                let b = if flip == Some(g) { !b } else { b };
                diffs.push(sym.aig_mut().xor(a, b));
            }
        }
        let bad = sym.aig_mut().or_all(&diffs);
        let aig = sym.into_aig();
        if aig.num_ands() > limits.max_ands {
            return Err(Failure::finding(
                Code::Hw01,
                format!(
                    "the miter has {} AND nodes, over the budget {}",
                    aig.num_ands(),
                    limits.max_ands
                ),
            ));
        }
        if aig.num_inputs() != n_i + n_s {
            return Err(hw10(format!(
                "the miter has {} free variables, expected {} primary-input and state bits",
                aig.num_inputs(),
                n_i + n_s
            )));
        }
        Ok(Miter {
            aig,
            bad,
            env,
            inv,
            n_i,
            n_s,
        })
    }

    /// The digests of the `Env` and `Inv` cones. Two builds of one claim must agree: a
    /// predicate whose symbolic form changes from build to build (hidden state, a counter)
    /// would let the receipt's `iface` digest the first build while a control or the
    /// proof ran on another.
    pub fn predicates(&self) -> PredicateDigests {
        (
            self.env.map(|e| cone_digest(&self.aig, e)),
            self.inv.map(|e| cone_digest(&self.aig, e)),
        )
    }

    /// Whether the claim has any constraint edge.
    pub fn has_constraints(&self) -> bool {
        self.env.is_some() || self.inv.is_some()
    }

    /// Encode to **one assumption-free CNF**: `Env`, `Inv` and (if `with_bad`) `Bad`, each
    /// asserted as a unit clause, in that order (the order fixes the variable numbering and so
    /// the digest).
    pub fn encode(&self, with_bad: bool) -> Encoded {
        let mut cnf = Cnf::new(0);
        let mut t = Tseitin::new();
        for e in [self.env, self.inv].into_iter().flatten() {
            t.assert_true(&self.aig, e, &mut cnf);
        }
        if with_bad {
            t.assert_true(&self.aig, self.bad, &mut cnf);
        }
        Encoded { cnf, tseitin: t }
    }

    /// Read a model back as `(i, s)`: one value per primary input and state bit. An AIG input
    /// outside every asserted cone is unconstrained and reads `false`.
    pub fn decode(&self, enc: &Encoded, model: &[bool]) -> (Vec<bool>, Vec<bool>) {
        let val = |k: usize| {
            enc.tseitin
                .input_value(&self.aig, k, model)
                .unwrap_or(false)
        };
        let i = (0..self.n_i).map(val).collect();
        let s = (self.n_i..self.n_i + self.n_s).map(val).collect();
        (i, s)
    }
}

fn predicate_edge(
    sym: &mut Symbolic,
    f: Option<&crate::claim::SymPred<'_>>,
    io: &SpecIo<BitVec>,
    what: &str,
) -> Result<Option<Edge>, Failure> {
    let Some(f) = f else { return Ok(None) };
    let v = f(sym, io);
    if let Some(fault) = sym.fault() {
        // A TooLarge fault is reported by the caller; everything else is the predicate's.
        if !matches!(fault, crate::domain::DomainFault::TooLarge { .. }) {
            return Err(hw10(format!(
                "the {what} predicate misused an operation: {fault}"
            )));
        }
        return Ok(None);
    }
    if v.width() != 1 {
        return Err(hw10(format!(
            "the {what} predicate is {} bits wide, not 1",
            v.width()
        )));
    }
    Ok(Some(v.bits[0]))
}

/// The group names and widths of a claim against a cut (for messages).
pub(crate) fn group_names(cut: &CutAig, claim: &Claim<'_>) -> Vec<String> {
    groups(cut, claim.kind)
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}
