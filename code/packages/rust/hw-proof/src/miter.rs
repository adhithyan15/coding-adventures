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
//! [`cone_digest`] is a Merkle digest of the structure of an edge's cone. No node index enters
//! it, so the receipt's `iface` field binds the row to the exact predicates its CNF was built
//! from, and the same predicate has the same digest in every build of the claim's miter,
//! whatever netlist (the original or a mutant) the graph started from.
//!
//! ## What the claim's code may not do to the graph
//!
//! The specification and the predicates are author code run against the miter's graph. After
//! they return, [`Miter::build`] checks that they added no free variable, that the netlist's
//! own nodes are still the ones the cut was imported with (a closure holding `&mut Symbolic`
//! could otherwise swap in a different graph under the cut's edges), that every node they
//! added reads only nodes below itself, and that every edge they returned is a node of the
//! graph (`HW10` otherwise). An edge of some other `Aig` cannot get past that.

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
    /// The invariant predicate's edge (the conjunction of `inv_parts`), if the claim has one.
    pub inv: Option<Edge>,
    /// The conjuncts of the invariant, in the claim's order.
    pub inv_parts: Vec<Edge>,
    /// The reset predicate of a citing claim: not a constraint of this miter, only digested
    /// (the `rst` part of `iface`), so `gen` can compare it with the cited rows'.
    pub rst: Option<Edge>,
    /// What the specification returned: the bits of each compared group (each output port,
    /// then the next state), unflipped. Only digested ([`Miter::predicates`]).
    pub spec: Vec<Vec<Edge>>,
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

/// SHA-256 (hex) of the **structure** of the cone of `root`: a Merkle digest, bottom-up.
///
/// ```text
///   h(False)     = H( 0 )
///   h(Input k)   = H( 1 , u64be(k) )
///   h(And a b)   = H( 2 , lo , hi )      where { lo, hi } = sort{ h(a.node) ++ [a.compl] ,
///                                                              h(b.node) ++ [b.compl] }
///   digest(root) = H( 3 , h(root.node) , [root.compl] )
/// ```
///
/// No node **index** enters the digest, and the two operands of an AND are sorted by their
/// own hashes (`Aig::and` orders them by index, which depends on what the netlist had already
/// built). So the digest names the function's structure and nothing else:
///
/// * the same predicate built over a different netlist (a mutant, say, where a node the
///   predicate shares with a cell no longer exists) has the **same** digest, which is what
///   lets two builds be compared ([`Miter::predicates`]);
/// * two cones with the same digest have the same structure over the same input indices (up
///   to a SHA-256 collision), so they are the same function.
///
/// Iterative and memoised: each cone node is hashed once, in index order, which is a
/// topological order because [`Miter::build`] has checked that every AND reads only nodes
/// below itself. The memo is one 32-byte hash per **cone** node, not per graph node.
pub(crate) fn cone_digest(aig: &Aig, root: Edge) -> String {
    let h = ConeHashes::of(aig, std::iter::once(root));
    let mut out = Sha256Hasher::new();
    out.update(&[3]);
    out.update(&h.operand(root));
    out.hex_digest()
}

/// The Merkle hashes of the union of the cones of some roots (the `h` of [`cone_digest`]):
/// one hash per cone node, computed once, in index order.
struct ConeHashes {
    /// `slot[n]`: the position of node `n` in `hashes`, or `NOT_IN_CONE`.
    slot: Vec<u32>,
    hashes: Vec<[u8; 32]>,
}

const NOT_IN_CONE: u32 = u32::MAX;

impl ConeHashes {
    fn of(aig: &Aig, roots: impl Iterator<Item = Edge>) -> ConeHashes {
        let mut slot = vec![NOT_IN_CONE; aig.num_nodes()];
        let mut stack: Vec<usize> = roots.map(Edge::node).collect();
        let mut cone: Vec<usize> = Vec::new();
        while let Some(n) = stack.pop() {
            if slot[n] != NOT_IN_CONE {
                continue;
            }
            slot[n] = 0;
            cone.push(n);
            if let Node::And(a, b) = aig.node(n) {
                stack.push(a.node());
                stack.push(b.node());
            }
        }
        cone.sort_unstable();
        let mut this = ConeHashes {
            slot,
            hashes: Vec::with_capacity(cone.len()),
        };
        for (k, &n) in cone.iter().enumerate() {
            let mut h = Sha256Hasher::new();
            match aig.node(n) {
                Node::False => h.update(&[0]),
                Node::Input(i) => {
                    h.update(&[1]);
                    h.update(&(i as u64).to_be_bytes());
                }
                Node::And(a, b) => {
                    let (x, y) = (this.operand(a), this.operand(b));
                    let (lo, hi) = if x <= y { (x, y) } else { (y, x) };
                    h.update(&[2]);
                    h.update(&lo);
                    h.update(&hi);
                }
            }
            this.hashes.push(h.digest());
            this.slot[n] = k as u32;
        }
        this
    }

    /// An operand as bytes: the hash of its node, then one byte for the complement.
    fn operand(&self, e: Edge) -> [u8; 33] {
        let mut out = [0u8; 33];
        out[..32].copy_from_slice(&self.hashes[self.slot[e.node()] as usize]);
        out[32] = u8::from(e.is_complemented());
        out
    }
}

/// SHA-256 (hex) of the structure of **what a specification returned**: every bit of every
/// compared group, in order, with the group boundaries.
///
/// ```text
///   digest(groups) = H( 5 , u64be(#groups) , for each group: u64be(#bits) , operand(bit).. )
/// ```
///
/// The same Merkle hashes as [`cone_digest`] (no node index enters), computed once for the
/// union of all the cones, so a wide specification costs one walk and not one per bit.
pub(crate) fn groups_digest(aig: &Aig, groups: &[Vec<Edge>]) -> String {
    let h = ConeHashes::of(aig, groups.iter().flatten().copied());
    let mut out = Sha256Hasher::new();
    out.update(&[5]);
    out.update(&(groups.len() as u64).to_be_bytes());
    for g in groups {
        out.update(&(g.len() as u64).to_be_bytes());
        for &e in g {
            out.update(&h.operand(e));
        }
    }
    out.hex_digest()
}

/// The digests of **everything the claim's code built** in one build of its miter: the
/// specification's compared bits and the constraint cones (`Env`, `Inv`, `Rst`). Two builds of
/// the same claim must give equal values; see [`crate::control`].
///
/// Each of these is the result of exactly one call of claim code per build (the miter is one
/// clock, so nothing is needed twice). What a build cannot see is another build: a
/// specification or predicate with hidden state can be one thing for the proof and another
/// for a control, and this is what catches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PredicateDigests {
    /// The digest of the specification's compared groups ([`groups_digest`]), before any
    /// spec-side control flips one.
    pub(crate) spec: String,
    pub(crate) env: Option<String>,
    /// The digest of the conjunct **set** ([`set_digest`]).
    pub(crate) inv: Option<String>,
    pub(crate) rst: Option<String>,
}

/// The digest of a conjunct set: SHA-256 of a tag, the count, and the **sorted** structural
/// digests of the conjuncts. Sorted, so the order a claim lists its conjuncts in does not
/// matter; counted and not deduplicated, so adding or removing a conjunct (even one
/// structurally equal to another) changes it (VER18 5.5: "adding or removing a conjunct
/// changes every row's identity").
pub(crate) fn set_digest(parts: &[String]) -> String {
    let mut sorted: Vec<&String> = parts.iter().collect();
    sorted.sort();
    let mut h = Sha256Hasher::new();
    h.update(&[4]);
    h.update(&(parts.len() as u64).to_be_bytes());
    for p in sorted {
        h.update(p.as_bytes());
    }
    h.hex_digest()
}

/// Is every node of `aig` from index `from` on well formed: an AND reads only nodes **below
/// itself**? (`Aig::and` does not check its operands, so an edge of some other graph, used as
/// an operand, leaves a node whose child is past the node table, or ahead of it: a dangling
/// reference or a cycle. Every walk of the graph, and the encoder, rely on the order.)
pub(crate) fn nodes_are_ordered(aig: &Aig, from: usize) -> bool {
    (from..aig.num_nodes()).all(|n| match aig.node(n) {
        Node::And(a, b) => a.node() < n && b.node() < n,
        Node::False | Node::Input(_) => true,
    })
}

/// Does `aig` still **begin with** `base`, node for node? The miter's graph starts as a clone
/// of the cut AIG, and the cut's edges (the netlist's outputs and next-state bits) are indices
/// into that prefix. `Symbolic::new` is public, so a claim written as closures over
/// `&mut Symbolic` could assign a whole different graph through the reference; were the
/// prefix different, the cut's edges would name whatever the claim put there.
pub(crate) fn extends(aig: &Aig, base: &Aig) -> bool {
    aig.num_nodes() >= base.num_nodes()
        && (0..base.num_nodes()).all(|n| aig.node(n) == base.node(n))
}

/// The four structural checks every miter graph passes before anything walks it, after
/// predicate or specification code has run on it (nothing that code built is trusted yet):
///
/// 1. it added no free variable (an extra input would be existentially quantified): the graph
///    has exactly `n_vars` inputs;
/// 2. the netlist's part of the graph is untouched (the cut's edges index into it): the graph
///    still begins with `base`;
/// 3. every node it added reads only nodes below itself (an edge of some other `Aig` used as an
///    operand leaves a dangling child or a cycle);
/// 4. every edge it handed back (`edges`) names a node of this graph.
///
/// Shared by the claim miter ([`Miter::build`]) and the sweep's equivalence miter, so the two
/// cannot drift apart.
pub(crate) fn check_graph_integrity(
    aig: &Aig,
    base: &Aig,
    n_vars: usize,
    edges: &[Edge],
) -> Result<(), Failure> {
    if aig.num_inputs() != n_vars {
        return Err(hw10(format!(
            "the miter has {} free variables, expected {} primary-input and state bits",
            aig.num_inputs(),
            n_vars
        )));
    }
    if !extends(aig, base) {
        return Err(hw10(
            "the claim replaced the netlist's part of the miter's graph",
        ));
    }
    let nodes = aig.num_nodes();
    let foreign = edges.iter().any(|e| e.node() >= nodes);
    if foreign || !nodes_are_ordered(aig, base.num_nodes()) {
        return Err(hw10(
            "the claim used an edge that is not a node of the miter's graph (an edge of a foreign AIG?)",
        ));
    }
    Ok(())
}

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
        let sym_id = sym.id();
        let SpecOut { outputs, next } = (claim.sym)(&mut sym, &io);
        ensure_same_domain(&sym, sym_id)?;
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
        let rst = predicate_edge(
            &mut sym,
            sym_id,
            claim.rst.as_ref().map(|c| &c.sym),
            &io,
            "reset",
        )?;
        let inv = (!inv_parts.is_empty()).then(|| sym.aig_mut().and_all(&inv_parts));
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

        // The claim's code has run; nothing it built is trusted yet.
        let handed_back: Vec<Edge> = outputs
            .iter()
            .chain(next.iter())
            .flat_map(|g| g.bits.iter())
            .chain(env.iter())
            .chain(inv.iter())
            .chain(inv_parts.iter())
            .chain(rst.iter())
            .copied()
            .collect();
        check_graph_integrity(sym.aig(), &cut.aig, n_i + n_s, &handed_back)?;

        // Structural checks of section 5.4: the cones, walked iteratively.
        if let Some(e) = env {
            if cone_reach(sym.aig(), e, n_i).1 {
                return Err(hw10(
                    "the environment predicate reads a state bit; a state constraint enters only through an established invariant",
                ));
            }
        }
        for &e in &inv_parts {
            if cone_reach(sym.aig(), e, n_i).0 {
                return Err(hw10(
                    "the invariant predicate reads a primary input bit; an input constraint belongs to the environment",
                ));
            }
        }
        if let Some(e) = rst {
            if cone_reach(sym.aig(), e, n_i).1 {
                return Err(hw10(
                    "the reset predicate reads a state bit; Rst is a predicate over input bits only",
                ));
            }
        }

        // Bad = OR over every compared bit of (impl XOR spec): derived from the cut's own
        // output and next-state edges, never restated (VER18 6.2).
        let mut spec_groups: Vec<BitVec> = outputs;
        if let Some(n) = next {
            spec_groups.push(n);
        }
        let spec_edges: Vec<Vec<Edge>> = spec_groups.iter().map(|g| g.bits.clone()).collect();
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
        Ok(Miter {
            aig,
            bad,
            env,
            inv,
            inv_parts,
            rst,
            spec: spec_edges,
            n_i,
            n_s,
        })
    }

    /// The digests of the specification's compared bits and of the `Env`, `Inv` and `Rst`
    /// cones. Two builds of one claim must agree: claim code whose symbolic form changes from
    /// build to build (hidden state, a counter) would let the receipt carry the first build
    /// while a control ran on another.
    pub fn predicates(&self) -> PredicateDigests {
        PredicateDigests {
            spec: groups_digest(&self.aig, &self.spec),
            env: self.env.map(|e| cone_digest(&self.aig, e)),
            inv: (!self.inv_parts.is_empty()).then(|| {
                let parts: Vec<String> = self
                    .inv_parts
                    .iter()
                    .map(|&e| cone_digest(&self.aig, e))
                    .collect();
                set_digest(&parts)
            }),
            rst: self.rst.map(|e| cone_digest(&self.aig, e)),
        }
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

/// A claim's closures get `&mut Symbolic`, so they can assign a whole new value through it,
/// which would discard the sticky fault and the AND budget the builder installed. Every
/// `Symbolic` has an identity the constructors hand out; a different one after the closure
/// returns means the domain was replaced (`HW10`).
pub(crate) fn ensure_same_domain(sym: &Symbolic, expected: u64) -> Result<(), Failure> {
    if sym.id() == expected {
        Ok(())
    } else {
        Err(hw10(
            "the claim replaced the symbolic domain it was given, which discards its fault record and size budget",
        ))
    }
}

pub(crate) fn predicate_edge(
    sym: &mut Symbolic,
    sym_id: u64,
    f: Option<&crate::claim::SymPred<'_>>,
    io: &SpecIo<BitVec>,
    what: &str,
) -> Result<Option<Edge>, Failure> {
    let Some(f) = f else { return Ok(None) };
    let v = f(sym, io);
    ensure_same_domain(sym, sym_id)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim::Kind;
    use crate::{Concrete, Lanes};
    use hnl_aig::import;
    use hnl_flat::{Cell, CellKind, FlatNetlist, InputPort, OutputPort};

    /// `y = a0 & a1`.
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

    /// A graph with `n` inputs.
    fn graph(n: usize) -> (Aig, Vec<Edge>) {
        let mut g = Aig::new();
        let x = (0..n).map(|_| g.input()).collect();
        (g, x)
    }

    #[test]
    fn different_cones_have_different_digests() {
        let (mut g, x) = graph(3);
        let and01 = g.and(x[0], x[1]);
        let and02 = g.and(x[0], x[2]);
        let or01 = g.or(x[0], x[1]);
        let cones = [
            Edge::constant(false),
            Edge::constant(true),
            x[0],
            !x[0],
            x[1],
            and01,
            !and01,
            and02,
            or01,
        ];
        let digests: Vec<String> = cones.iter().map(|&e| cone_digest(&g, e)).collect();
        for (a, da) in digests.iter().enumerate() {
            assert_eq!(da.len(), 64);
            for (b, db) in digests.iter().enumerate() {
                assert_eq!(a == b, da == db, "cones {a} and {b}");
            }
        }
    }

    /// `(x2 & x3) | (x0 & x1)`, built with whichever AND comes first.
    fn two_ands(first_low: bool) -> (Aig, Edge) {
        let (mut g, x) = graph(4);
        let (lo, hi) = if first_low {
            let lo = g.and(x[0], x[1]);
            (lo, g.and(x[2], x[3]))
        } else {
            let hi = g.and(x[2], x[3]);
            (g.and(x[0], x[1]), hi)
        };
        let r = g.or(hi, lo);
        (g, r)
    }

    #[test]
    fn the_digest_does_not_depend_on_the_order_the_nodes_were_built_in() {
        // The same function over the same inputs, the two ANDs created in either order: their
        // indices differ, and with them the operand order `Aig::and` stores. A digest that
        // used indices (or ranks of indices) would tell the two graphs apart; this is what a
        // predicate sharing a node with a mutated cell looks like to the controls.
        let (a, ra) = two_ands(true);
        let (b, rb) = two_ands(false);
        // An OR is a complemented AND: both roots are AND nodes.
        let operands = |g: &Aig, root: Edge| match g.node(root.node()) {
            Node::And(x, y) => Some((x, y)),
            _ => None,
        };
        let (a0, a1) = operands(&a, ra).expect("an AND node");
        let (b0, b1) = operands(&b, rb).expect("an AND node");
        assert_ne!(
            (a.node(a0.node()), a.node(a1.node())),
            (b.node(b0.node()), b.node(b1.node())),
            "the stored operand order differs between the two graphs"
        );
        assert_eq!(cone_digest(&a, ra), cone_digest(&b, rb));
        // Unrelated extra nodes in front change every index and nothing else.
        let (mut c, x) = graph(4);
        let _ = c.and(x[1], x[2]);
        let _ = c.xor(x[0], x[3]);
        let hi = c.and(x[2], x[3]);
        let lo = c.and(x[0], x[1]);
        let rc = c.or(hi, lo);
        assert_eq!(cone_digest(&a, ra), cone_digest(&c, rc));
    }

    #[test]
    fn the_same_predicate_over_a_netlist_and_over_its_mutant_has_one_digest() {
        // Env = a0 & a1 is the very node the netlist's AND cell imports to. In the mutant
        // (the cell is an OR) that node does not exist until the predicate builds it.
        let claim_for = || {
            Claim::from_parts(
                Kind::Comb,
                "gate/t/and",
                "s",
                |d, io| SpecOut {
                    outputs: vec![d.bit(&io.inputs[0], 0)],
                    next: None,
                },
                NO_CONCRETE_SPEC,
            )
            .with_env_parts(
                "gate/t/env",
                |d, io| {
                    let (a0, a1) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
                    d.and(&a0, &a1)
                },
                NO_CONCRETE_PRED,
            )
        };
        let net = and_net();
        let mut mutant = net.clone();
        mutant.cells[0].kind = CellKind::Or2;
        let claim = claim_for();
        let on_net = Miter::build(&claim, &import(&net).unwrap(), None, &Limits::ROUTE).unwrap();
        let on_mutant =
            Miter::build(&claim, &import(&mutant).unwrap(), None, &Limits::ROUTE).unwrap();
        assert_ne!(
            on_net.env.unwrap(),
            on_mutant.env.unwrap(),
            "the edges differ"
        );
        assert_eq!(on_net.predicates(), on_mutant.predicates());
        assert!(on_net.predicates().env.is_some());
        assert_eq!(on_net.predicates().inv, None);
    }

    #[test]
    fn node_order_is_checked_from_the_first_added_node() {
        let (mut g, x) = graph(2);
        let _ = g.and(x[0], x[1]);
        assert!(nodes_are_ordered(&g, 0));
        // An edge of a bigger graph, used as an operand: its node is past this graph's table.
        let (mut big, y) = graph(8);
        let far = y[1..].iter().fold(y[0], |acc, &e| big.and(acc, e));
        assert!(far.node() > g.num_nodes());
        let before = g.num_nodes();
        let _ = g.and(x[0], far);
        assert!(!nodes_are_ordered(&g, 0));
        assert!(!nodes_are_ordered(&g, before));
        // Only nodes from `from` on are looked at.
        assert!(nodes_are_ordered(&g, g.num_nodes()));
        // A node that names itself: the foreign index is exactly the next free one.
        let (mut me, z) = graph(2);
        let next = me.num_nodes();
        let (mut other, w) = graph(2);
        let same = other.and(w[0], w[1]);
        assert_eq!(same.node(), next);
        let _ = me.and(z[0], same);
        assert_eq!(me.num_nodes(), next + 1);
        assert!(!nodes_are_ordered(&me, 0), "a node may not read itself");
        // Both operands foreign: the first one is already out of order.
        let (mut h, _) = graph(1);
        let _ = h.and(far, !y[7]);
        assert!(!nodes_are_ordered(&h, 0));
    }

    #[test]
    fn a_graph_extends_its_own_prefix_and_nothing_else() {
        let (mut g, x) = graph(2);
        let base = g.clone();
        assert!(extends(&g, &base));
        let _ = g.and(x[0], x[1]);
        assert!(extends(&g, &base));
        assert!(!extends(&base, &g), "shorter than the base");
        let (mut other, y) = graph(2);
        let _ = other.and(y[0], !y[1]);
        assert!(!extends(&other, &g), "same length, a different node");
    }

    /// The concrete form of a claim in these tests. `Miter::build` is the symbolic half of
    /// the engine and never evaluates a concrete form, so the tests state that instead of
    /// writing a second copy of each specification that nothing would run.
    const NO_CONCRETE_SPEC: fn(&mut Concrete, &SpecIo<Lanes>) -> SpecOut<Lanes> =
        |_, _| unreachable!("Miter::build does not evaluate the concrete form");
    const NO_CONCRETE_PRED: fn(&mut Concrete, &SpecIo<Lanes>) -> Lanes =
        |_, _| unreachable!("Miter::build does not evaluate the concrete form");

    /// A comb claim on `and_net` whose symbolic form is `sym`; no concrete form is run.
    fn hostile(
        sym: impl Fn(&mut Symbolic, &SpecIo<BitVec>) -> SpecOut<BitVec> + 'static,
    ) -> Failure {
        let claim = Claim::from_parts(Kind::Comb, "gate/t/and", "s", sym, NO_CONCRETE_SPEC);
        let cut = import(&and_net()).unwrap();
        Miter::build(&claim, &cut, None, &Limits::ROUTE)
            .err()
            .expect("a hostile claim is refused")
    }

    #[test]
    fn a_claim_that_adds_a_free_variable_is_hw10() {
        // "y equals a fresh input": satisfiable for every netlist, were the variable allowed.
        let e = hostile(|d, _| {
            let fresh = d.aig_mut().input();
            SpecOut {
                outputs: vec![BitVec { bits: vec![fresh] }],
                next: None,
            }
        });
        assert_eq!(e.code(), Some(Code::Hw10));
        assert!(
            e.to_string().contains("3 free variables, expected 2"),
            "{e}"
        );
    }

    #[test]
    fn a_claim_that_swaps_the_graph_under_the_cut_is_hw10() {
        // The closure assigns a different graph through its `&mut Symbolic`: same inputs, but
        // the node the netlist's output edge names is now `a0 & !a1`. Returning that node as
        // the specification would make `Bad` the constant false: a free UNSAT.
        let e = hostile(|d, io| {
            let (mut g, x) = graph(2);
            let y = g.and(x[0], !x[1]);
            *d = Symbolic::new(g, usize::MAX);
            let _ = io;
            SpecOut {
                outputs: vec![BitVec { bits: vec![y] }],
                next: None,
            }
        });
        assert_eq!(e.code(), Some(Code::Hw10));
        assert!(e.to_string().contains("replaced the"), "{e}");
        // A graph that is too short is the same refusal.
        let e = hostile(|d, _| {
            let (g, x) = graph(2);
            *d = Symbolic::new(g, usize::MAX);
            SpecOut {
                outputs: vec![BitVec { bits: vec![x[0]] }],
                next: None,
            }
        });
        assert!(e.to_string().contains("replaced the"), "{e}");
        // The same swap done IN PLACE, through the graph inside the same domain (crate code
        // only: `aig_mut` is not public). The domain is the one that was handed out, so the
        // identity check passes, and the prefix check is what refuses it.
        let e = hostile(|d, _| {
            let (mut g, x) = graph(2);
            let y = g.and(x[0], !x[1]);
            *d.aig_mut() = g;
            SpecOut {
                outputs: vec![BitVec { bits: vec![y] }],
                next: None,
            }
        });
        assert_eq!(e.code(), Some(Code::Hw10));
        assert!(
            e.to_string()
                .contains("the netlist's part of the miter's graph"),
            "{e}"
        );
    }

    #[test]
    fn a_claim_that_replaces_the_domain_to_dodge_its_budget_is_hw10() {
        // The replacement keeps the netlist's graph (so the prefix check passes) but is a
        // fresh domain: no sticky fault, an unlimited AND budget.
        let e = hostile(|d, _| {
            let g = d.aig().clone();
            *d = Symbolic::new(g, usize::MAX);
            SpecOut {
                outputs: vec![BitVec::constant(1, 0)],
                next: None,
            }
        });
        assert_eq!(e.code(), Some(Code::Hw10));
        assert!(
            e.to_string().contains("replaced the symbolic domain"),
            "{e}"
        );
    }

    #[test]
    fn a_forward_reference_among_the_added_nodes_is_hw10() {
        // An operand that is in range of the table but not below its own node: take an edge of
        // a bigger graph whose index lands *ahead* of the node being created.
        let e = hostile(|d, io| {
            let (mut big, y) = graph(2);
            let mut far = big.and(y[0], y[1]);
            for _ in 0..3 {
                far = big.and(far, !y[0]);
                far = big.and(far, !y[1]);
            }
            let a0 = io.inputs[0].bits[0];
            let dangling = d.aig_mut().and(a0, far);
            // Pad the table so the foreign index is now inside it.
            let mut pad = a0;
            while d.aig().num_nodes() <= far.node() {
                pad = d.aig_mut().and(!pad, io.inputs[0].bits[1]);
                pad = d.aig_mut().and(!pad, a0);
            }
            assert!(far.node() < d.aig().num_nodes());
            SpecOut {
                outputs: vec![BitVec {
                    bits: vec![dangling],
                }],
                next: None,
            }
        });
        assert_eq!(e.code(), Some(Code::Hw10));
        assert!(
            e.to_string().contains("not a node of the miter's graph"),
            "{e}"
        );
    }

    #[test]
    fn a_symbolic_output_of_the_wrong_width_is_refused_by_the_miter_itself() {
        // The miter checks the shape of what the symbolic form returned; enumeration checks
        // the concrete form separately. Narrow (zero bits) and wide (two bits) are both HW10.
        for bits in [0usize, 2] {
            let e = hostile(move |_, _| SpecOut {
                outputs: vec![BitVec::constant(bits, 0)],
                next: None,
            });
            assert_eq!(e.code(), Some(Code::Hw10), "{bits}");
            assert!(e.to_string().contains("specification output 0 is"), "{e}");
        }
    }

    #[test]
    fn a_two_bit_predicate_is_refused_by_the_miter_itself() {
        let claim = Claim::from_parts(
            Kind::Comb,
            "gate/t/and",
            "s",
            |d, io| {
                let (a0, a1) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
                SpecOut {
                    outputs: vec![d.and(&a0, &a1)],
                    next: None,
                }
            },
            NO_CONCRETE_SPEC,
        )
        .with_env_parts("gate/t/env", |d, _| d.constant(2, 3), NO_CONCRETE_PRED);
        let cut = import(&and_net()).unwrap();
        let e = Miter::build(&claim, &cut, None, &Limits::ROUTE)
            .err()
            .expect("refused");
        assert_eq!(e.code(), Some(Code::Hw10));
        assert!(e.to_string().contains("2 bits wide"), "{e}");
    }
}
