//! # Transition-system claims: `reset`, `invariant` (1-induction) and `bmc(N)`
//!
//! VER18 sections 5.3 and 5.5. These claims are not "netlist versus a specification": they
//! are about the transition function `d(s,i)` of the cut AIG itself. Every obligation is the
//! same shape as the slice 1 miter, one assumption-free CNF with a derived `Bad`:
//!
//! ```text
//!   obligation        constraints (unit clauses)         Bad  (derived from the edges d(s,i))
//!   ----------------  ---------------------------------  -------------------------------------------
//!   reset             Env(i), Rst(i)                     OR_k ( d_k(s,i) XOR init_k )
//!   base_j            Env(i), Rst(i)                     NOT P_j( d(s,i) )
//!   step_j            Env(i), P(s)  (the WHOLE P)        NOT P_j( d(s,i) )
//!   bmc(N)            Env(i_t) for all t, Rst(i_0)       OR_t NOT P( s_t )   s_0 = d(s,i_0), s_t = d(s_{t-1}, i_t)
//! ```
//!
//! with `P = P_1 and ... and P_n`. `s` and every `i_t` are free variables (`s` is **any**
//! state, reachable or not: the base case is the reset image of VER18 3.5, not the all-zero
//! state). `P_j(d(s,i))` is the property evaluated **on the next-state edges of the same
//! AIG**, never a restatement of what the next state "should" be (VER18 6.2, the lesson
//! `a-sat-miter-must-derive-its-negated-invariant-from-the-transition`).
//!
//! ## The conjunct rules (VER18 5.5)
//!
//! * Every `step_j` row uses the **whole** conjunction `P(s)` as its premise: the premise is
//!   built once, from every conjunct, and there is no API to give a row a smaller one.
//! * No row assumes a conjunct on `d(s,i)`: the only constraints are over `s` and `i`, and the
//!   conjunct being proved is the negated `Bad`. A row that assumed its own conclusion would
//!   have to put an edge of `d` among its constraints, and the builder has no such parameter.
//! * The `iface` of every row carries `inv=<digest of the conjunct set>`; adding or removing a
//!   conjunct changes it, and so changes every row's identity (and its CNF digest).
//!
//! ## Non-vacuity (VER18 6.4)
//!
//! Before an obligation is solved, each of these constraint sets is solved **without** `Bad`
//! and must be SAT, the model replayed on `Aig::eval` and on the concrete predicates:
//! `Env and Rst` (reset can be asserted), `Env and not Rst` (it can also be released: a `Rst`
//! that is always true would make every reset claim trivial), and `Env and P(s)` (the premise
//! is satisfiable, for base, step and bmc). An unsatisfiable set is `HW07`.
//!
//! ## Controls (VER18 7.2)
//!
//! * The mandatory control is a **netlist mutation** from the catalogue, restricted to the cone
//!   of influence of `Bad`: for `base_j` and `step_j` the flops whose next-state edge `P_j(d)`
//!   reads (and, through `q_eff`, the `R` and `S` pins of the flops their logic reads); for
//!   `reset` and `bmc` every flop. The first candidate that makes the obligation SAT is the
//!   control; its model is replayed on the mutant (`Bad` true) and on the unmutated netlist
//!   (the obligation holds) by **both** engines (below).
//! * Per-conjunct controls: for `reset` one per state bit (the spec side `init` flipped in that
//!   bit alone; the model must violate that bit and no other), for `base_j`/`step_j` the
//!   negated property edge, for `bmc` one per clock. The receipt's `conj-controls k/n` must
//!   have `k = n`. This is a **self-check of the engine** (the builder reads each conjunct,
//!   and the model replays), not independent evidence: on a row whose obligation is UNSAT and
//!   whose witness passed, the negated conjunct is satisfiable by logic alone. See
//!   `conjunct_controls`.
//!
//! ## Two engines on every model
//!
//! A counterexample, a control model or a witness is decoded into `(s, i_0 .. i_{N-1})` and
//! replayed: the next states are computed by `CutAig::step64` **and** by `hnl_flat::Machine`
//! (which share no code), must agree, and the predicates are evaluated on them in the concrete
//! domain; the miter's own edges are evaluated with `Aig::eval`. Any disagreement among the
//! three is an internal error, never a verdict.
//!
//! ## Loops and allocation
//!
//! Every loop is bounded by a [`Limits`] field or by the size of the cut: conjuncts by
//! `max_conjuncts`, `bmc` clocks by `max_bmc_depth`, state bits by `max_state_bits`, candidates
//! by `max_candidates`; the unrolled graph is refused past `max_ands` **before** each copy is
//! added. See the README tables.

use crate::claim::{Claim, Constraint, Kind, SpecIo};
use crate::domain::{BvDomain, Concrete, Symbolic};
use crate::error::{echo, Code, Counterexample, Failure};
use crate::eval::{broadcast, io_lanes, one_bit_lanes, port_map};
use crate::labels::{
    label_bmc, label_sat_collapsed, CollapseReason, LABEL_INDUCTION, LABEL_SAT_DRAT,
};
use crate::limits::Limits;
use crate::miter::{
    cone_digest, ensure_same_domain, extends, nodes_are_ordered, predicate_edge, set_digest,
    Encoded,
};
use crate::mutate::{
    apply, catalogue_in, catalogue_in_reserving, cone_of_flops, reset_network_candidates, Mutation,
};
use crate::prove::{check_checker_size, RowEvidence, Uncommitted};
use crate::receipt::{Collapsed, ControlKind, Method, Row, RowKind, RowVerdict};
use crate::solve::{
    judge, model_satisfies, propagation_refutes, solve_cnf, Evidence, Judged, Verdict,
};
use bit_blaster::aig::{Aig, Edge, Node};
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf};
use coding_adventures_sha256::sha256_hex;
use hnl_aig::{import, CutAig};
use hnl_flat::{FlatNetlist, Machine};

fn hw(code: Code, m: impl Into<String>) -> Failure {
    Failure::finding(code, m)
}

// ---------------------------------------------------------------- obligations --

/// Which obligation of a claim (the index is the conjunct).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Obl {
    Reset,
    Base(usize),
    Step(usize),
    Bmc,
}

/// How the property is read: as it is, or flipped for a spec-side control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The real obligation.
    Real,
    /// `reset`: the intended value of state bit `b` is complemented.
    FlipBit(usize),
    /// `base`/`step`: `Bad` is the property itself; `bmc`: `Bad` is `P(s_t)` for clock `t`.
    FlipProp(usize),
}

/// A satisfying (or violating) assignment: the start state and the inputs of each clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Point {
    pub s: Vec<bool>,
    pub is: Vec<Vec<bool>>,
}

/// Structural digests of the claim's predicates in one build. Two builds of one claim must
/// agree (the predicates may not depend on the netlist they were built over or on hidden state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Digests {
    rst: Option<String>,
    env: Option<String>,
    conj: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
enum Role {
    /// `Env and Rst` is satisfiable.
    RstSat,
    /// `Env and not Rst` is satisfiable.
    NotRstSat,
    /// `Env and P(s)` is satisfiable.
    PremiseSat,
}

impl Role {
    fn complaint(self) -> &'static str {
        match self {
            Role::RstSat => "the reset predicate (with the environment) is unsatisfiable: no input asserts reset, so every claim under it would hold vacuously",
            Role::NotRstSat => "the environment together with not Rst is unsatisfiable: reset is asserted on every input, so Rst says nothing and a claim stated under it is trivial",
            Role::PremiseSat => "the invariant (with the environment) is unsatisfiable: every step claim under it would hold vacuously",
        }
    }
}

/// The graph of one obligation and the edges the checks read.
pub(crate) struct Ob {
    aig: Aig,
    n_i: usize,
    n_s: usize,
    clocks: usize,
    constraints: Vec<Edge>,
    bad: Edge,
    digests: Digests,
    witnesses: Vec<(Role, Vec<Edge>)>,
    /// The next-state edges of clock 0 (the cut's own `d`), to find the cone of `Bad`.
    d0: Vec<Edge>,
}

/// An AIG-edge reading of a point: do the constraints hold, is `Bad` true?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EdgeSay {
    holds: bool,
    bad: bool,
}

/// `e` through the node map: the mapped edge, complemented if `e` is.
fn through(map: &[Edge], e: Edge) -> Edge {
    let m = map.get(e.node()).copied().unwrap_or(Edge::FALSE);
    if e.is_complemented() {
        !m
    } else {
        m
    }
}

/// A copy of the cut's combinational logic inside `aig`, reading `i_new` for its primary inputs
/// and `s_new` for its state: returns the next-state edges `d` of that copy. Node order is a
/// topological order (an AND reads only lower nodes), so one pass maps the whole graph.
fn instantiate(aig: &mut Aig, cut: &CutAig, i_new: &[Edge], s_new: &[Edge]) -> Vec<Edge> {
    instantiate_both(aig, cut, i_new, s_new).1
}

/// [`instantiate`], also returning the output edges `o` of the copy (all ports, file order,
/// LSB first): a `refine` claim observes the outputs of every clock (VER18 5.6 (d)).
pub(crate) fn instantiate_both(
    aig: &mut Aig,
    cut: &impl crate::system::CutShape,
    i_new: &[Edge],
    s_new: &[Edge],
) -> (Vec<Edge>, Vec<Edge>) {
    let n_i = cut.i().len();
    let mut map: Vec<Edge> = Vec::with_capacity(cut.aig().num_nodes());
    for n in 0..cut.aig().num_nodes() {
        let e = match cut.aig().node(n) {
            Node::False => Edge::FALSE,
            Node::Input(k) if k < n_i => i_new.get(k).copied().unwrap_or(Edge::FALSE),
            Node::Input(k) => s_new.get(k - n_i).copied().unwrap_or(Edge::FALSE),
            Node::And(a, b) => {
                let (x, y) = (through(&map, a), through(&map, b));
                aig.and(x, y)
            }
        };
        map.push(e);
    }
    let o = cut.o().iter().map(|&e| through(&map, e)).collect();
    let d = cut.d().iter().map(|&e| through(&map, e)).collect();
    (o, d)
}

/// The `SpecIo` a predicate reads: the cut's port shapes over the given input edges (the
/// clock bit reads constant 0) and the given state edges.
pub(crate) fn io_over(
    cut: &impl crate::system::CutShape,
    ins: &[Edge],
    state: &[Edge],
) -> Result<SpecIo<BitVec>, Failure> {
    let map = port_map(cut)?;
    let inputs = map
        .iter()
        .map(|row| BitVec {
            bits: row
                .iter()
                .map(|b| b.map_or(Edge::FALSE, |k| ins.get(k).copied().unwrap_or(Edge::FALSE)))
                .collect(),
        })
        .collect();
    Ok(SpecIo {
        inputs,
        state: BitVec {
            bits: state.to_vec(),
        },
    })
}

/// Which AIG nodes the cone of `root` contains. Iterative, one visit per node.
pub(crate) fn cone_nodes(aig: &Aig, root: Edge) -> Vec<bool> {
    let mut seen = vec![false; aig.num_nodes()];
    let mut stack = vec![root.node()];
    while let Some(n) = stack.pop() {
        if n >= seen.len() || seen[n] {
            continue;
        }
        seen[n] = true;
        if let Node::And(a, b) = aig.node(n) {
            stack.push(a.node());
            stack.push(b.node());
        }
    }
    seen
}

/// Whether every primary input in the cone of `root` has an index in `allowed`.
pub(crate) fn cone_inputs_within(aig: &Aig, root: Edge, allowed: &std::ops::Range<usize>) -> bool {
    let seen = cone_nodes(aig, root);
    (0..aig.num_nodes())
        .all(|n| !seen[n] || !matches!(aig.node(n), Node::Input(k) if !allowed.contains(&k)))
}

/// **One call of a predicate, reusable over other variables.**
///
/// A predicate is called once per build and returns an edge `root` whose cone reads some of
/// the graph's variables. A `Template` is that cone, remembered as the ascending list of its
/// node indices (a topological order: an AND reads only lower nodes). [`Template::over`]
/// rebuilds the same structure with every variable `Input(k)` replaced by an edge the caller
/// names:
///
/// ```text
///   P(s) = !(s0 & s1)          cone:  Input(s0), Input(s1), And(s0, s1)        root = !And
///   over(s0 -> d0, s1 -> d1):         d0,        d1,        And(d0, d1)        root = !And'
/// ```
///
/// The result is `P` of the new variables **by construction**: no claim code runs, so the
/// instance cannot differ from the one that was digested. This is what `instantiate` does for
/// the cut's own logic at each clock, applied to the predicates.
///
/// Cost: the cone is walked once to make the template and once per instance; an operand is
/// found by binary search in the cone list, so no table of the graph's size is allocated per
/// instance (a bmc makes `clocks x conjuncts` instances).
pub(crate) struct Template {
    root: Edge,
    /// The cone's node indices, ascending.
    cone: Vec<usize>,
}

impl Template {
    /// The template of the cone of `root` in `aig`.
    pub(crate) fn of(aig: &Aig, root: Edge) -> Template {
        let seen = cone_nodes(aig, root);
        Template {
            root,
            cone: (0..seen.len()).filter(|&n| seen[n]).collect(),
        }
    }

    /// The same structure over other variables: `leaf(k)` is the edge that stands for
    /// `Input(k)`. `None` (a variable the caller has no replacement for) is an internal
    /// error: the cone checks of [`Ob::build`] run before any substitution and refuse a
    /// predicate that reads a variable outside its domain. The graph is refused past
    /// `max_ands` **before** the instance is added.
    pub(crate) fn over(
        &self,
        aig: &mut Aig,
        max_ands: usize,
        leaf: impl Fn(usize) -> Option<Edge>,
    ) -> Result<Edge, Failure> {
        if aig.num_ands().saturating_add(self.cone.len()) > max_ands {
            return Err(hw(
                Code::Hw01,
                format!(
                    "the instances of the predicates need more than the budget of {max_ands} AND nodes"
                ),
            ));
        }
        // `image[p]` is what cone node `self.cone[p]` became. An operand of an AND is a lower
        // node of the same cone, so it is already in `image` when the AND is reached; were it
        // not (a graph out of order), that is an internal error, never a silent constant.
        let lost = || {
            Failure::Internal(
                "a predicate instance reads a variable or a node it has no replacement for"
                    .to_string(),
            )
        };
        let mut image: Vec<Edge> = Vec::with_capacity(self.cone.len());
        let mapped = |image: &[Edge], e: Edge| -> Option<Edge> {
            let p = self.cone.binary_search(&e.node()).ok()?;
            let m = image.get(p).copied()?;
            Some(if e.is_complemented() { !m } else { m })
        };
        for &n in &self.cone {
            let e = match aig.node(n) {
                Node::False => Edge::FALSE,
                Node::Input(k) => leaf(k).ok_or_else(lost)?,
                Node::And(a, b) => {
                    let x = mapped(&image, a).ok_or_else(lost)?;
                    let y = mapped(&image, b).ok_or_else(lost)?;
                    aig.and(x, y)
                }
            };
            image.push(e);
        }
        mapped(&image, self.root).ok_or_else(lost)
    }
}

impl Ob {
    /// Build the obligation `obl` of `claim` over `cut`, read as `mode`.
    pub(crate) fn build(
        claim: &Claim<'_>,
        cut: &CutAig,
        obl: Obl,
        mode: Mode,
        limits: &Limits,
    ) -> Result<Ob, Failure> {
        let (n_i, n_s) = (cut.i.len(), cut.s.len());
        let clocks = if obl == Obl::Bmc {
            claim.bound as usize
        } else {
            1
        };
        let mut sym = Symbolic::new(cut.aig.clone(), limits.max_ands);
        let sym_id = sym.id();

        // The unrolling: clock 0 is the cut itself (it reads i_0 and s); clock t > 0 is a copy
        // reading fresh inputs i_t and the previous next state. The size is checked BEFORE the
        // copy is added, so a hostile depth cannot allocate past `max_ands`.
        let mut ins: Vec<Vec<Edge>> = vec![cut.i.clone()];
        let mut nexts: Vec<Vec<Edge>> = vec![cut.d.clone()];
        for t in 1..clocks {
            if sym.aig().num_ands().saturating_add(cut.aig.num_ands()) > limits.max_ands {
                return Err(hw(
                    Code::Hw01,
                    format!(
                        "unrolling {clocks} clocks needs more than the budget of {} AND nodes",
                        limits.max_ands
                    ),
                ));
            }
            let fresh: Vec<Edge> = (0..n_i).map(|_| sym.aig_mut().input()).collect();
            let d = instantiate(sym.aig_mut(), cut, &fresh, &nexts[t - 1]);
            ins.push(fresh);
            nexts.push(d);
        }

        // ------------------------------------------------------------------------------
        // The predicates: CLAIM CODE RUNS EXACTLY ONCE PER PREDICATE PER BUILD.
        //
        // An obligation needs each predicate in several places: P on the state `s` (the step
        // premise) and on every next state (the conclusion), Env at every clock of a bmc.
        // Calling the claim's closure once per place would make each place a separate
        // statement by the claim: a closure with hidden state could answer `!x` where its
        // answer is digested and `!x | z` where it is the conclusion, and the row would carry
        // the digest of a predicate that was never proved. (The conclusion would be RESTATED
        // by the claim, not DERIVED: VER18 6.2 and the lesson
        // `a-sat-miter-must-derive-its-negated-invariant-from-the-transition`.)
        //
        // So each closure is called once, over the cut's own variables (`i_0` and `s`), and
        // that one graph is the predicate: it is the thing digested, and every other place
        // is the SAME graph with its variables replaced, by `Template::over`, which is engine
        // code. There is no second call that could differ.
        //
        //   called once                derived by substitution (never by a call)
        //   -----------------------    ------------------------------------------------------
        //   Env(i_0)                   Env(i_t)                 i_0  ->  i_t        (bmc, t > 0)
        //   Rst(i_0)                   (used at clock 0 only)
        //   P_j(s)                     P_j(d_t(s, i_0..i_t))    s    ->  next state of clock t
        // ------------------------------------------------------------------------------
        let io0 = io_over(cut, &ins[0], &cut.s)?;
        let env0 = predicate_edge(
            &mut sym,
            sym_id,
            claim.env.as_ref().map(|c| &c.sym),
            &io0,
            "environment",
        )?;
        let rst0 = predicate_edge(
            &mut sym,
            sym_id,
            claim.rst.as_ref().map(|c| &c.sym),
            &io0,
            "reset",
        )?;
        let mut conj_s: Vec<Edge> = Vec::new();
        for c in &claim.invs {
            if let Some(e) = predicate_edge(&mut sym, sym_id, Some(&c.sym), &io0, "invariant")? {
                conj_s.push(e);
            }
        }
        ensure_same_domain(&sym, sym_id)?;
        // `predicate_edge` has already refused every misuse of an operation (`HW10`); the one
        // fault it passes on is the size budget.
        if let Some(f) = sym.fault() {
            return Err(hw(
                Code::Hw01,
                format!("the obligation is over its size budget: {f}"),
            ));
        }

        // The claim's code has run, for the last time in this build; nothing it built is
        // trusted yet (the four checks of `Miter::build`, for a graph that also holds the
        // unrolled copies).
        //
        // Reachability of the two refusals below: a caller outside this crate cannot add a
        // variable or edit the graph in place (`Symbolic::aig_mut` is crate-private), and
        // assigning a whole new `Symbolic` is refused earlier, by `ensure_same_domain`. They
        // are kept as the builder's own check of what it is about to trust, and the unit
        // tests reach them with crate access
        // (`a_predicate_that_adds_a_variable_or_replaces_the_graph_is_hw10`).
        let expected = n_i + n_s + (clocks - 1) * n_i;
        if sym.aig().num_inputs() != expected {
            return Err(hw(
                Code::Hw10,
                format!(
                    "the obligation has {} free variables, expected {expected} input and state bits",
                    sym.aig().num_inputs()
                ),
            ));
        }
        if !extends(sym.aig(), &cut.aig) {
            return Err(hw(
                Code::Hw10,
                "a predicate replaced the netlist's part of the obligation's graph",
            ));
        }
        let nodes = sym.aig().num_nodes();
        let foreign = env0
            .iter()
            .chain(rst0.iter())
            .chain(conj_s.iter())
            .any(|e| e.node() >= nodes);
        if foreign || !nodes_are_ordered(sym.aig(), cut.aig.num_nodes()) {
            return Err(hw(
                Code::Hw10,
                "a predicate used an edge that is not a node of the obligation's graph (an edge of a foreign AIG?)",
            ));
        }
        // VER18 5.4 / 5.5: Env and Rst read input bits only, and only those of clock 0 (the
        // variables they were called over: not the state, not the inputs the unrolling made
        // for a later clock); P reads state bits only. These checks are also what makes the
        // substitutions below total: every variable in a cone is one the substitution maps.
        for e in env0.iter() {
            if !cone_inputs_within(sym.aig(), *e, &(0..n_i)) {
                return Err(hw(
                    Code::Hw10,
                    "the environment predicate reads a state bit (or an input of another clock); it is a predicate over the input bits of its own clock only",
                ));
            }
        }
        for e in rst0.iter() {
            if !cone_inputs_within(sym.aig(), *e, &(0..n_i)) {
                return Err(hw(
                    Code::Hw10,
                    "the reset predicate reads a state bit (or an input of another clock); it is a predicate over input bits only",
                ));
            }
        }
        for &e in &conj_s {
            if !cone_inputs_within(sym.aig(), e, &(n_i..n_i + n_s)) {
                return Err(hw(
                    Code::Hw10,
                    "the invariant predicate reads a primary input bit; P is a predicate over state bits only",
                ));
            }
        }

        // Every other instance, derived. `Env(i_t)`: the inputs of clock 0 become those of
        // clock `t`. `P_j(s_t)`: the state becomes the next-state edges of clock `t` (clock 0
        // is the state after the reset clock).
        let budget = limits.max_ands;
        let mut env_t: Vec<Edge> = env0.into_iter().collect();
        if let Some(e) = env0 {
            let env = Template::of(sym.aig(), e);
            for fresh in ins.iter().skip(1) {
                env_t.push(env.over(sym.aig_mut(), budget, |k| fresh.get(k).copied())?);
            }
        }
        let templates: Vec<Template> = conj_s.iter().map(|&e| Template::of(sym.aig(), e)).collect();
        let mut conj_d: Vec<Vec<Edge>> = Vec::new();
        for next in nexts.iter().take(if obl == Obl::Bmc { clocks } else { 1 }) {
            let mut row = Vec::with_capacity(templates.len());
            for p in &templates {
                row.push(p.over(sym.aig_mut(), budget, |k| {
                    k.checked_sub(n_i).and_then(|b| next.get(b).copied())
                })?);
            }
            conj_d.push(row);
        }

        let digests = Digests {
            rst: rst0.map(|e| cone_digest(sym.aig(), e)),
            env: env0.map(|e| cone_digest(sym.aig(), e)),
            conj: conj_s.iter().map(|&e| cone_digest(sym.aig(), e)).collect(),
        };

        // The constraints, the witnesses and Bad.
        let pall_s = sym.aig_mut().and_all(&conj_s);
        let mut constraints: Vec<Edge> = env_t.clone();
        let mut witnesses: Vec<(Role, Vec<Edge>)> = Vec::new();
        let env_first: Vec<Edge> = env0.into_iter().collect();
        let need_rst = matches!(obl, Obl::Reset | Obl::Base(_) | Obl::Bmc);
        if need_rst {
            // `check_claim` guarantees the reset predicate, and this function does not rely on
            // it: a default here would have to be an edge, and both constants are wrong. FALSE
            // makes the constraint set unsatisfiable, so `Bad` is UNSAT, which is the PASS
            // direction (only the separate non-vacuity witness would then stand between a
            // malformed claim and a row); TRUE proves the claim for every input, reset or not.
            // Absence is a refusal, stated here.
            let Some(r) = rst0 else {
                return Err(hw(Code::Hw10, "the claim has no reset predicate"));
            };
            constraints.push(r);
            witnesses.push((Role::RstSat, [env_first.clone(), vec![r]].concat()));
            witnesses.push((Role::NotRstSat, [env_first.clone(), vec![!r]].concat()));
        }
        let bad = match obl {
            Obl::Reset => {
                // One intended value per next-state edge, no more and no fewer. A missing value
                // has no safe default: `false` would silently claim (and, on a design that
                // resets to 0, prove) a value nobody wrote. `check_claim` refuses the same
                // shape first; the builder refuses it again rather than trust its caller.
                if claim.init.len() != cut.d.len() {
                    return Err(hw(
                        Code::Hw10,
                        format!(
                            "the reset claim gives {} initial values, the netlist has {} state bits",
                            claim.init.len(),
                            cut.d.len()
                        ),
                    ));
                }
                let mut diffs = Vec::with_capacity(n_s);
                for (&d, &init) in cut.d.iter().zip(&claim.init) {
                    let want = init ^ (mode == Mode::FlipBit(diffs.len()));
                    diffs.push(sym.aig_mut().xor(d, Edge::constant(want)));
                }
                sym.aig_mut().or_all(&diffs)
            }
            Obl::Base(j) | Obl::Step(j) => {
                if matches!(obl, Obl::Step(_)) {
                    constraints.push(pall_s);
                }
                // `j` indexes the claim's own conjuncts. Were it out of range, FALSE makes the
                // obligation a counterexample at once: it can never pass.
                let p = conj_d
                    .first()
                    .and_then(|r| r.get(j))
                    .copied()
                    .unwrap_or(Edge::FALSE);
                if mode == Mode::Real {
                    !p
                } else {
                    p
                }
            }
            Obl::Bmc => {
                let mut per_clock = Vec::with_capacity(clocks);
                for row in &conj_d {
                    per_clock.push(sym.aig_mut().and_all(row));
                }
                match mode {
                    // A clock out of range reads FALSE: the control is then UNSAT and refused.
                    Mode::FlipProp(t) => per_clock.get(t).copied().unwrap_or(Edge::FALSE),
                    _ => {
                        let negs: Vec<Edge> = per_clock.iter().map(|&e| !e).collect();
                        sym.aig_mut().or_all(&negs)
                    }
                }
            }
        };
        if !matches!(obl, Obl::Reset) {
            witnesses.push((Role::PremiseSat, [env_first, vec![pall_s]].concat()));
        }
        let aig = sym.into_aig();
        if aig.num_ands() > limits.max_ands {
            return Err(hw(
                Code::Hw01,
                format!(
                    "the obligation has {} AND nodes, over the budget {}",
                    aig.num_ands(),
                    limits.max_ands
                ),
            ));
        }
        Ok(Ob {
            aig,
            n_i,
            n_s,
            clocks,
            constraints,
            bad,
            digests,
            witnesses,
            d0: cut.d.clone(),
        })
    }

    /// One CNF, no assumptions: the constraints as unit clauses, then `Bad`.
    fn encode(&self) -> Encoded {
        let mut cnf = Cnf::new(0);
        let mut t = Tseitin::new();
        for &e in &self.constraints {
            t.assert_true(&self.aig, e, &mut cnf);
        }
        t.assert_true(&self.aig, self.bad, &mut cnf);
        Encoded { cnf, tseitin: t }
    }

    fn encode_edges(&self, edges: &[Edge]) -> Encoded {
        let mut cnf = Cnf::new(0);
        let mut t = Tseitin::new();
        for &e in edges {
            t.assert_true(&self.aig, e, &mut cnf);
        }
        Encoded { cnf, tseitin: t }
    }

    /// A model read back as a point. An input outside every asserted cone reads `false`.
    fn decode(&self, enc: &Encoded, model: &[bool]) -> Point {
        let val = |k: usize| {
            enc.tseitin
                .input_value(&self.aig, k, model)
                .unwrap_or(false)
        };
        let is = (0..self.clocks)
            .map(|t| {
                (0..self.n_i)
                    .map(|k| {
                        if t == 0 {
                            val(k)
                        } else {
                            val(self.n_i + self.n_s + (t - 1) * self.n_i + k)
                        }
                    })
                    .collect()
            })
            .collect();
        let s = (self.n_i..self.n_i + self.n_s).map(val).collect();
        Point { s, is }
    }

    /// The assignment vector of the graph for a point: `i_0`, `s`, then `i_1 ..`.
    fn assignment(&self, pt: &Point) -> Vec<bool> {
        let mut all: Vec<bool> = pt.is.first().cloned().unwrap_or_default();
        all.extend(&pt.s);
        for later in pt.is.iter().skip(1) {
            all.extend(later);
        }
        all
    }

    /// What the graph itself says at a point (`Aig::eval`).
    fn edges_say(&self, pt: &Point) -> EdgeSay {
        let all = self.assignment(pt);
        EdgeSay {
            holds: self.constraints.iter().all(|&e| self.aig.eval(e, &all)),
            bad: self.aig.eval(self.bad, &all),
        }
    }
}

// --------------------------------------------------------------------- replay --

fn constraint_ref<'c, 'a>(c: &'c Option<Constraint<'a>>) -> Option<&'c Constraint<'a>> {
    c.as_ref()
}

/// A predicate in the concrete domain at one point. `zero_inputs` reads constant-0 inputs (the
/// way `P` is evaluated on a next state).
pub(crate) fn eval_pred(
    c: &Constraint<'_>,
    cut: &impl crate::system::CutShape,
    i: &[bool],
    s: &[bool],
    what: &str,
) -> Result<bool, Failure> {
    let io = io_lanes(cut, &broadcast(i), &broadcast(s))?;
    let mut dom = Concrete::new();
    let v = (c.conc)(&mut dom, &io);
    Ok(one_bit_lanes(&dom, v, what)? & 1 == 1)
}

/// The next states of `is.len()` clocks from `s`, by **both** engines (the AIG evaluator and
/// `hnl_flat::Machine`); they must agree on every clock or the run is an internal error.
pub(crate) fn run_clocks(
    net: &FlatNetlist,
    cut: &CutAig,
    s: &[bool],
    is: &[Vec<bool>],
) -> Result<Vec<Vec<bool>>, Failure> {
    run_clocks_out(net, cut, s, is).map(|(states, _)| states)
}

/// The states after each clock and the outputs of each clock (see [`run_clocks_out`]).
pub(crate) type ClockRun = (Vec<Vec<bool>>, Vec<Vec<bool>>);

/// [`run_clocks`], also returning the output bits of every clock (all ports, file order, LSB
/// first, as the netlist drives them **during** that clock, before the edge). The two
/// engines must agree on the outputs as well as on the next states.
pub(crate) fn run_clocks_out(
    net: &FlatNetlist,
    cut: &CutAig,
    s: &[bool],
    is: &[Vec<bool>],
) -> Result<ClockRun, Failure> {
    let internal = |m: String| Failure::Internal(format!("two-engine replay: {m}"));
    let map = port_map(cut)?;
    let mut machine = Machine::new(net).map_err(|e| internal(format!("netlist refused: {e}")))?;
    machine.set_state(s).map_err(|e| internal(e.to_string()))?;
    let mut cur: Vec<bool> = s.to_vec();
    let mut states = Vec::with_capacity(is.len());
    let mut outputs = Vec::with_capacity(is.len());
    for (t, i) in is.iter().enumerate() {
        let step = cut
            .step64(&broadcast(i), &broadcast(&cur))
            .map_err(|e| internal(format!("step64: {e}")))?;
        let aig_next: Vec<bool> = step.d.iter().map(|w| w & 1 == 1).collect();
        let aig_out: Vec<bool> = step.o.iter().map(|w| w & 1 == 1).collect();
        let u: Vec<bool> = map
            .iter()
            .flat_map(|row| {
                row.iter()
                    .map(|b| b.is_some_and(|k| i.get(k).copied().unwrap_or(false)))
            })
            .collect();
        let machine_out = machine.step(&u).map_err(|e| internal(e.to_string()))?;
        let machine_next = machine.state().to_vec();
        if aig_next != machine_next {
            return Err(internal(format!(
                "at clock {t} the AIG evaluator and the cycle model compute different next states"
            )));
        }
        if aig_out != machine_out {
            return Err(internal(format!(
                "at clock {t} the AIG evaluator and the cycle model drive different outputs"
            )));
        }
        cur = aig_next;
        states.push(cur.clone());
        outputs.push(aig_out);
    }
    Ok((states, outputs))
}

/// A concrete reading of a point.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rep {
    /// The constraints hold.
    holds: bool,
    /// `Bad` is true.
    bad: bool,
    /// `reset`: per state bit, does `d_k` differ from the (possibly flipped) intended value?
    bits: Vec<bool>,
    /// `bmc`: per clock, does `P(s_t)` hold?
    clock_ok: Vec<bool>,
}

/// Replay a point on the concrete side of `claim` over `net` (see the module docs).
fn replay(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &CutAig,
    obl: Obl,
    mode: Mode,
    pt: &Point,
) -> Result<Rep, Failure> {
    let (n_i, n_s) = (cut.i.len(), cut.s.len());
    // Every point replayed in a run was decoded by this module from a CNF built on `cut`, so
    // its shape is right by construction; a point of another shape is a defect of the engine
    // (an internal error, never a verdict), and only a unit test can hand one in
    // (`a_point_of_the_wrong_shape_is_not_replayed`).
    if pt.s.len() != n_s || pt.is.iter().any(|i| i.len() != n_i) || pt.is.is_empty() {
        return Err(Failure::Internal(
            "a replayed point has the wrong shape".to_string(),
        ));
    }
    let states = run_clocks(net, cut, &pt.s, &pt.is)?;
    // The state before clock t.
    let before: Vec<&[bool]> = (0..pt.is.len())
        .map(|t| {
            if t == 0 {
                &pt.s[..]
            } else {
                &states[t - 1][..]
            }
        })
        .collect();
    let zero = vec![false; n_i];
    let mut holds = true;
    if let Some(env) = constraint_ref(&claim.env) {
        let upto = if obl == Obl::Bmc { pt.is.len() } else { 1 };
        for (i, s) in pt.is.iter().zip(&before).take(upto) {
            holds &= eval_pred(env, cut, i, s, "environment")?;
        }
    }
    if matches!(obl, Obl::Reset | Obl::Base(_) | Obl::Bmc) {
        // A claim with no reset predicate never reaches here (`check_claim`); it would not hold.
        holds &= constraint_ref(&claim.rst)
            .map(|rst| eval_pred(rst, cut, &pt.is[0], &pt.s, "reset"))
            .transpose()?
            .unwrap_or(false);
    }
    let pj = |j: usize, i: &[bool], s: &[bool]| -> Result<bool, Failure> {
        // `j` indexes the claim's own conjuncts; a missing one does not hold.
        Ok(claim
            .invs
            .get(j)
            .map(|c| eval_pred(c, cut, i, s, "invariant"))
            .transpose()?
            .unwrap_or(false))
    };
    let pall = |i: &[bool], s: &[bool]| -> Result<bool, Failure> {
        for j in 0..claim.invs.len() {
            if !pj(j, i, s)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut bits = Vec::new();
    let mut clock_ok = Vec::new();
    let bad = match obl {
        Obl::Reset => {
            bits = states[0]
                .iter()
                .enumerate()
                // A state bit with no intended value counts as violated: the concrete reading
                // of a malformed claim fails, it never passes.
                .map(|(k, &d)| {
                    claim
                        .init
                        .get(k)
                        .is_none_or(|&init| d != (init ^ (mode == Mode::FlipBit(k))))
                })
                .collect();
            bits.iter().any(|&b| b)
        }
        Obl::Base(j) | Obl::Step(j) => {
            if matches!(obl, Obl::Step(_)) {
                holds &= pall(&pt.is[0], &pt.s)?;
            }
            let p = pj(j, &zero, &states[0])?;
            if mode == Mode::Real {
                !p
            } else {
                p
            }
        }
        Obl::Bmc => {
            for st in &states {
                clock_ok.push(pall(&zero, st)?);
            }
            match mode {
                Mode::FlipProp(t) => clock_ok.get(t).copied().unwrap_or(false),
                _ => clock_ok.iter().any(|&ok| !ok),
            }
        }
    };
    Ok(Rep {
        holds,
        bad,
        bits,
        clock_ok,
    })
}

// --------------------------------------------------------------------- driver --

/// Everything the obligations of one claim share.
struct Ctx<'c, 'a> {
    claim: &'c Claim<'a>,
    net: &'c FlatNetlist,
    cut: &'c CutAig,
    limits: &'c Limits,
    reference: Digests,
}

/// What one obligation produced, before it is made into a row.
struct ObOut {
    ands: usize,
    vars: usize,
    clauses: usize,
    cnf: String,
    collapse: Option<CollapseReason>,
    evidence: Evidence,
    control_index: usize,
    control_is_reset_network: bool,
    control: String,
    survivors: Vec<String>,
    conj: (usize, usize),
}

/// Why a non-vacuity model cannot be trusted, if it cannot: the solver's model must satisfy
/// its own formula, and the graph and the concrete predicates must both see the set hold.
fn witness_inconsistency(
    formula_ok: bool,
    edges_hold: bool,
    concrete: bool,
) -> Option<&'static str> {
    if !formula_ok {
        Some("the non-vacuity model violates its own formula")
    } else if !(edges_hold && concrete) {
        Some("the non-vacuity model does not satisfy the constraints when replayed")
    } else {
        None
    }
}

fn nonvacuity(ctx: &Ctx<'_, '_>, ob: &Ob) -> Result<(), Failure> {
    for (role, edges) in &ob.witnesses {
        let enc = ob.encode_edges(edges);
        check_checker_size(&enc.cnf)?;
        let out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, false);
        match out.verdict {
            Verdict::Unknown => {
                return Err(hw(
                    Code::Hw05,
                    "no verdict: the conflict budget ran out checking that the constraints are satisfiable",
                ))
            }
            Verdict::Unsat => return Err(hw(Code::Hw07, role.complaint())),
            Verdict::Sat(model) => {
                let formula_ok = model_satisfies(&enc.cnf, &model);
                let pt = ob.decode(&enc, &model);
                // The graph and the concrete predicates must both see the set hold.
                let all = ob.assignment(&pt);
                let edges_hold = edges.iter().all(|&e| ob.aig.eval(e, &all));
                let concrete = witness_concrete(ctx, *role, &pt)?;
                if let Some(why) = witness_inconsistency(formula_ok, edges_hold, concrete) {
                    return Err(Failure::Internal(why.to_string()));
                }
            }
        }
    }
    Ok(())
}

fn witness_concrete(ctx: &Ctx<'_, '_>, role: Role, pt: &Point) -> Result<bool, Failure> {
    let (claim, cut) = (ctx.claim, ctx.cut);
    let env = match constraint_ref(&claim.env) {
        Some(e) => eval_pred(e, cut, &pt.is[0], &pt.s, "environment")?,
        None => true,
    };
    Ok(env
        && match role {
            Role::RstSat | Role::NotRstSat => {
                let rst = constraint_ref(&claim.rst)
                    .map(|rst| eval_pred(rst, cut, &pt.is[0], &pt.s, "reset"))
                    .transpose()?;
                rst == Some(role == Role::RstSat)
            }
            Role::PremiseSat => {
                let mut all = true;
                for c in &claim.invs {
                    all &= eval_pred(c, cut, &pt.is[0], &pt.s, "invariant")?;
                }
                all
            }
        })
}

/// Why a replayed SAT model cannot be trusted, if it cannot: the constraints must hold and
/// `Bad` must be true by both the concrete engines and the graph. `control` says whether the
/// model is a control's (a disagreement then is `HW06`, a harness fault, not an internal one).
fn replay_inconsistency(rep: &Rep, say: &EdgeSay, control: bool) -> Option<&'static str> {
    if !rep.holds || !say.holds {
        Some(if control {
            "the control's model violates the constraints"
        } else {
            "SAT model violates the claim's own constraints when replayed"
        })
    } else if !rep.bad || !say.bad {
        Some(if control {
            "the control is SAT but its model does not replay: the sabotaged obligation holds there"
        } else {
            "the solver found a counterexample that does not replay: the obligation holds at the decoded point"
        })
    } else {
        None
    }
}

/// A short, bounded list of the groups a replayed point violates, for the message.
fn violated_groups(claim: &Claim<'_>, obl: Obl, rep: &Rep) -> Vec<String> {
    let name = |j: usize| {
        claim
            .conj_names
            .get(j)
            .and_then(|n| n.clone())
            .unwrap_or_else(|| "p".to_string())
    };
    match obl {
        Obl::Reset => {
            let mut g: Vec<String> = rep
                .bits
                .iter()
                .enumerate()
                .filter(|(_, &b)| b)
                .take(8)
                .map(|(k, _)| format!("state bit {k} after one reset clock"))
                .collect();
            if rep.bits.iter().filter(|&&b| b).count() > 8 {
                g.push("more state bits".to_string());
            }
            g
        }
        Obl::Base(j) => vec![format!("invariant conjunct {} after reset", name(j))],
        Obl::Step(j) => vec![format!(
            "invariant conjunct {} not preserved (counterexample to induction; the start state may be unreachable)",
            name(j)
        )],
        Obl::Bmc => rep
            .clock_ok
            .iter()
            .enumerate()
            .filter(|(_, &ok)| !ok)
            .take(8)
            .map(|(t, _)| format!("invariant violated at clock {t} after reset"))
            .collect(),
    }
}

/// A SAT model of the real obligation: replay it on both engines and the graph, and turn it
/// into a counterexample. A model that does not replay is an internal error.
fn counterexample(
    ctx: &Ctx<'_, '_>,
    ob: &Ob,
    enc: &Encoded,
    model: &[bool],
    obl: Obl,
    row_id: &str,
) -> Failure {
    let pt = ob.decode(enc, model);
    let rep = match replay(ctx.claim, ctx.net, ctx.cut, obl, Mode::Real, &pt) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let say = ob.edges_say(&pt);
    if let Some(why) = replay_inconsistency(&rep, &say, false) {
        return Failure::Internal(why.to_string());
    }
    Failure::Counterexample(Box::new(Counterexample {
        claim: row_id.to_string(),
        i: pt.is.iter().flatten().copied().collect(),
        s: pt.s,
        groups: violated_groups(ctx.claim, obl, &rep),
    }))
}

/// Why a control's model does not prove what a control must: the unmutated obligation must
/// hold at it (`real`), and a reset-bit control must violate that bit and no other.
fn control_inconsistency(rep: &Rep, real: &Rep, mode: Mode) -> Option<&'static str> {
    if !real.holds || real.bad {
        return Some(
            "the unmutated obligation also fails at the control's model: the mutation did not cause it",
        );
    }
    if let Mode::FlipBit(b) = mode {
        if rep.bits.iter().enumerate().any(|(k, &x)| x != (k == b)) {
            return Some("the spec-side control for a state bit violates other bits too");
        }
    }
    None
}

/// One control attempt on `(net, cut)` read as `mode`. `Ok(None)`: UNSAT (a survivor, proof
/// checked). `Ok(Some)`: SAT and every replay passed.
fn attempt(
    ctx: &Ctx<'_, '_>,
    (net, cut): (&FlatNetlist, &CutAig),
    obl: Obl,
    mode: Mode,
) -> Result<Option<Point>, Failure> {
    let ob = Ob::build(ctx.claim, cut, obl, mode, ctx.limits)?;
    // A control is evidence about the obligation that was solved only if it is the same
    // obligation with one thing changed. A predicate that reads differently in this build (a
    // counter, hidden state) changed a second thing, so the control proves nothing.
    if ob.digests != ctx.reference {
        return Err(hw(
            Code::Hw10,
            "a predicate changed between two builds of the same claim: the build of a control does not reproduce the predicates the obligation was solved with",
        ));
    }
    let enc = ob.encode();
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, true);
    let model = match judge(&enc.cnf, &out, ctx.limits)? {
        Judged::Holds(_) => return Ok(None),
        Judged::Model(m) => m,
    };
    let pt = ob.decode(&enc, &model);
    // (b) on the sabotaged side the constraints hold and Bad is true, by the concrete engines
    // and by the graph.
    let rep = replay(ctx.claim, net, cut, obl, mode, &pt)?;
    let say = ob.edges_say(&pt);
    if let Some(why) = replay_inconsistency(&rep, &say, true) {
        return Err(hw(Code::Hw06, why));
    }
    // (d) the unsabotaged obligation (the original netlist, the real property) holds there, so
    // the disagreement is caused by the sabotage and not by the harness.
    let real = replay(ctx.claim, ctx.net, ctx.cut, obl, Mode::Real, &pt)?;
    if let Some(why) = control_inconsistency(&rep, &real, mode) {
        return Err(hw(Code::Hw06, why));
    }
    Ok(Some(pt))
}

fn describe(m: &Mutation) -> String {
    format!("{} {:?}", m.id(), m)
}

/// The netlist and cut of candidate `index`, which must be a valid netlist with the claim's
/// own interface (`expect`): a control that changed the ports would compare nothing.
fn candidate(
    index: usize,
    m: &Mutation,
    net: &FlatNetlist,
    expect: &CutAig,
) -> Result<(FlatNetlist, CutAig), Failure> {
    let Some(mutant_net) = apply(net, m) else {
        return Err(hw(
            Code::Hw06,
            format!("candidate {index} ({}) is not a netlist edit", m.id()),
        ));
    };
    let mutant = import(&mutant_net).map_err(|e| {
        hw(
            Code::Hw06,
            format!(
                "candidate {index} ({}) is not a valid netlist: {}",
                m.id(),
                echo(&e.to_string())
            ),
        )
    })?;
    if mutant.i.len() != expect.i.len() || mutant.s.len() != expect.s.len() {
        return Err(hw(
            Code::Hw06,
            format!("candidate {index} ({}) changed the interface", m.id()),
        ));
    }
    Ok((mutant_net, mutant))
}

/// The first candidate that makes the obligation SAT (and replay), with the survivors before it.
fn pick_control(
    ctx: &Ctx<'_, '_>,
    obl: Obl,
    candidates: &[Mutation],
) -> Result<(usize, Mutation, Vec<String>), Failure> {
    let mut survivors = Vec::new();
    for (index, m) in candidates
        .iter()
        .enumerate()
        .take(ctx.limits.max_candidates)
    {
        let (mutant_net, mutant) = candidate(index, m, ctx.net, ctx.cut)?;
        if attempt(ctx, (&mutant_net, &mutant), obl, Mode::Real)?.is_some() {
            return Ok((index, m.clone(), survivors));
        }
        survivors.push(format!("{index}: {}", describe(m)));
    }
    Err(hw(
        Code::Hw06,
        format!(
            "no control: none of the {} candidate mutations in the cone of Bad made the obligation SAT",
            candidates.len().min(ctx.limits.max_candidates)
        ),
    ))
}

/// Run every gate for one obligation.
fn run_obligation(ctx: &Ctx<'_, '_>, obl: Obl, row_id: &str) -> Result<ObOut, Failure> {
    let ob = Ob::build(ctx.claim, ctx.cut, obl, Mode::Real, ctx.limits)?;
    if ob.digests != ctx.reference {
        return Err(hw(
            Code::Hw10,
            "a predicate changed between two builds of the same claim",
        ));
    }
    nonvacuity(ctx, &ob)?;

    let enc = ob.encode();
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, true);
    let evidence = match judge(&enc.cnf, &out, ctx.limits)? {
        Judged::Holds(ev) => ev,
        Judged::Model(model) => return Err(counterexample(ctx, &ob, &enc, &model, obl, row_id)),
    };
    let dimacs = write_dimacs(&enc.cnf);
    let collapse = if ob.bad == Edge::FALSE {
        Some(CollapseReason::ConstantFold)
    } else if propagation_refutes(&enc.cnf) {
        Some(CollapseReason::PropagationOnly)
    } else {
        None
    };

    // The mandatory control: a netlist mutation in the cone of Bad (VER18 7.2 rule 2).
    let chosen: Vec<bool> = match obl {
        Obl::Base(_) | Obl::Step(_) => {
            let cone = cone_nodes(&ob.aig, ob.bad);
            ob.d0
                .iter()
                .map(|e| cone.get(e.node()).copied().unwrap_or(false))
                .collect()
        }
        Obl::Reset | Obl::Bmc => vec![true; ctx.net.flops.len()],
    };
    let (cells, flops) = cone_of_flops(ctx.net, &chosen);
    // After the single edits, the whole reset network at once (the base obligation can be
    // robust to any single wrong reset value). Its slot is **reserved**: the single edits get
    // the cap minus it, so a cone with many cells cannot push it off the end of the list
    // (it used to be appended and then truncated away; see `mutate.rs`, "Order").
    // The reset-image obligations also reserve up to half the list for the flop edits
    // (`mutate.rs`, "Reserved slots"); a step obligation keeps the plain order.
    let from_reset = matches!(obl, Obl::Reset | Obl::Base(_) | Obl::Bmc);
    let network = if from_reset {
        reset_network_candidates(ctx.net, &flops)
    } else {
        Vec::new()
    };
    let single_budget = ctx.limits.max_candidates.saturating_sub(network.len());
    let mut candidates = if from_reset {
        catalogue_in_reserving(ctx.net, &cells, &flops, single_budget)
    } else {
        catalogue_in(ctx.net, &cells, &flops, single_budget)
    };
    candidates.extend(network);
    candidates.truncate(ctx.limits.max_candidates);
    let (control_index, mutation, survivors) = pick_control(ctx, obl, &candidates)?;

    // Per-conjunct controls: each compared conjunct is really compared.
    let modes: Vec<Mode> = match obl {
        Obl::Reset => (0..ctx.cut.s.len()).map(Mode::FlipBit).collect(),
        Obl::Base(_) | Obl::Step(_) => vec![Mode::FlipProp(0)],
        Obl::Bmc => (0..ctx.claim.bound as usize).map(Mode::FlipProp).collect(),
    };
    let killed = conjunct_controls(ctx, obl, &modes)?;

    Ok(ObOut {
        ands: ob.aig.num_ands(),
        vars: enc.cnf.num_vars,
        clauses: enc.cnf.clauses.len(),
        cnf: sha256_hex(dimacs.as_bytes()),
        collapse,
        evidence,
        control_index,
        control_is_reset_network: mutation == Mutation::ResetNetwork,
        control: describe(&mutation),
        survivors,
        conj: (killed, modes.len()),
    })
}

/// The per-conjunct controls of one obligation: every `mode` must be SAT with a model that
/// replays. Returns how many were (all of them, or an error).
///
/// ## What `conj-controls n/n` is, and is not, evidence of
///
/// A per-conjunct control negates what one conjunct compares (a reset bit's intended value,
/// the property edge of a base or step obligation, the property at one bmc clock) and solves
/// the result. Read as logic, it **cannot fail on a row that is about to be emitted**:
///
/// ```text
///   the obligation is UNSAT          every point of the premise satisfies the conjunct
///   the witness passed               the premise has a point
///   --------------------------------------------------------------------------------
///   the negated obligation is SAT    (that point satisfies the conjunct, so it "violates"
///                                     the negation)
/// ```
///
/// So the count is `n/n` on every emitted row, and it is **not independent evidence** that
/// the conjunct matters: that is what the netlist control is (a mutation that must flip the
/// verdict) and what the `M-relax` necessity control of VER18 7.2 would add (not done in
/// this slice; VER18 14).
///
/// What it does check is the engine, by a second route: the builder really reads that
/// conjunct (a builder that dropped it, or folded it to a constant, gives an UNSAT control,
/// `HW06` below), the encoder and solver agree with the proof run, and the model replays on
/// both engines and on the concrete predicates as "the conjunct holds here" (`attempt`
/// refuses a model that does not). The `UNSAT` arm is therefore a guard against a defect of
/// this crate, kept fail-closed and exercised by a unit test with a conjunct the builder
/// does not have.
fn conjunct_controls(ctx: &Ctx<'_, '_>, obl: Obl, modes: &[Mode]) -> Result<usize, Failure> {
    for mode in modes {
        if attempt(ctx, (ctx.net, ctx.cut), obl, *mode)?.is_none() {
            return Err(hw(
                Code::Hw06,
                format!("the control for compared conjunct {mode:?} is UNSAT: it is not really compared (vacuous miter)"),
            ));
        }
    }
    Ok(modes.len())
}

/// The structural checks that need no solver, before any obligation is built.
fn check_claim(claim: &Claim<'_>, cut: &CutAig, limits: &Limits) -> Result<(), Failure> {
    let n_s = cut.s.len();
    if claim.inv_id.is_some() || claim.reset.is_some() {
        return Err(hw(
            Code::Hw10,
            "a reset, invariant or bmc claim cites no other claim; the citation fields belong to a claim stated under an invariant",
        ));
    }
    if n_s == 0 {
        return Err(hw(
            Code::Hw10,
            "a reset, invariant or bmc claim needs at least one flip-flop",
        ));
    }
    if claim.rst.is_none() {
        return Err(hw(Code::Hw10, "the claim has no reset predicate"));
    }
    match claim.kind {
        Kind::Reset => {
            if !claim.invs.is_empty() {
                return Err(hw(Code::Hw10, "a reset claim has no invariant conjuncts"));
            }
            if !claim.dont_care.is_empty() {
                return Err(hw(
                    Code::Hw10,
                    "the claim declares don't-care state bits: a don't-care bit must be justified by a refine claim that quantifies over it (VER18 5.3), and no refine claim exists yet, so the set D must be empty",
                ));
            }
            if claim.init.len() != n_s {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "the reset claim gives {} initial values, the netlist has {n_s} state bits",
                        claim.init.len()
                    ),
                ));
            }
            if n_s > limits.max_state_bits {
                return Err(hw(
                    Code::Hw01,
                    format!(
                        "a reset claim covers {n_s} state bits, over the limit {}",
                        limits.max_state_bits
                    ),
                ));
            }
        }
        // `Invariant` and `Bmc`: `prove_transition` is called for no other kind.
        _ => {
            let n = claim.invs.len();
            if n == 0 {
                return Err(hw(
                    Code::Hw10,
                    "an invariant or bmc claim needs at least one conjunct",
                ));
            }
            if n > limits.max_conjuncts {
                return Err(hw(
                    Code::Hw01,
                    format!("{n} conjuncts, over the limit {}", limits.max_conjuncts),
                ));
            }
            let named = claim.conj_names.iter().filter(|c| c.is_some()).count();
            if claim.conj_names.len() != n || (named != n && !(named == 0 && n == 1)) {
                return Err(hw(
                    Code::Hw10,
                    "conjuncts are either all named (with_conjunct) or a single unnamed predicate (with_predicate)",
                ));
            }
            let mut seen: Vec<&str> = Vec::new();
            for name in claim.conj_names.iter().flatten() {
                crate::receipt::id_token("a conjunct name", name)?;
                if seen.contains(&name.as_str()) {
                    return Err(hw(Code::Hw10, "two conjuncts have the same name"));
                }
                seen.push(name);
            }
            if claim.kind == Kind::Bmc {
                if claim.bound == 0 {
                    return Err(hw(Code::Hw10, "a bmc claim needs a depth of at least 1"));
                }
                if claim.bound > limits.max_bmc_depth {
                    return Err(hw(
                        Code::Hw01,
                        format!(
                            "bmc depth {} is over the limit {}",
                            claim.bound, limits.max_bmc_depth
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The row id of an obligation: the claim id for `reset` and `bmc`; for conjunct `j` of an
/// invariant, `<id>/<name>/base` and `<id>/<name>/step` (`<id>/base` and `<id>/step` for the
/// single unnamed predicate).
fn row_id(claim: &Claim<'_>, obl: Obl) -> String {
    match obl {
        Obl::Reset | Obl::Bmc => claim.id.clone(),
        Obl::Base(j) | Obl::Step(j) => {
            let part = if matches!(obl, Obl::Base(_)) {
                "base"
            } else {
                "step"
            };
            match claim.conj_names.get(j).and_then(|n| n.as_deref()) {
                Some(n) => format!("{}/{n}/{part}", claim.id),
                None => format!("{}/{part}", claim.id),
            }
        }
    }
}

/// The two row ids of conjunct `j` of an invariant claim, for the job-list check of `gen`
/// (it must know every row id before anything is proved, from the same function that names
/// the rows).
pub(crate) fn invariant_row_ids(claim: &Claim<'_>, j: usize) -> [String; 2] {
    [row_id(claim, Obl::Base(j)), row_id(claim, Obl::Step(j))]
}

/// The `spec` digest of a transition claim: the source text, and for `reset` the intended
/// initial values (so editing `init` alone regenerates the row).
pub(crate) fn spec_digest(claim: &Claim<'_>) -> String {
    let mut bytes = claim.spec_source.clone();
    if claim.kind == Kind::Reset {
        bytes.push(0xff);
        bytes.extend(claim.init.iter().map(|&b| u8::from(b)));
    }
    sha256_hex(&bytes)
}

/// `K=<n>,env=..,inv=..,rst=..` from the reference digests.
fn iface(claim: &Claim<'_>, d: &Digests, clocks: usize) -> String {
    let mut parts = vec![format!("K={clocks}")];
    if let Some(e) = &d.env {
        parts.push(format!("env={e}"));
    }
    if matches!(claim.kind, Kind::Invariant | Kind::Bmc) {
        parts.push(format!("inv={}", set_digest(&d.conj)));
    }
    // Every transition obligation was built from a claim with a reset predicate (`Ob::build`
    // refuses one without), so the digest is there; `extend` writes it without a second
    // story for "absent".
    parts.extend(d.rst.iter().map(|r| format!("rst={r}")));
    parts.join(",")
}

/// The obligations of a `reset`, `invariant` or `bmc` claim, in row order: one for `reset` and
/// `bmc`, a base and a step per conjunct for `invariant`. Never empty.
fn obligations(claim: &Claim<'_>) -> Vec<(Obl, RowKind)> {
    match claim.kind {
        Kind::Reset => vec![(Obl::Reset, RowKind::Reset)],
        Kind::Bmc => vec![(Obl::Bmc, RowKind::Bmc)],
        _ => (0..claim.invs.len().max(1))
            .flat_map(|j| {
                [
                    (Obl::Base(j), RowKind::InvariantBase),
                    (Obl::Step(j), RowKind::InvariantStep),
                ]
            })
            .collect(),
    }
}

/// Run a `reset`, `invariant` or `bmc` claim on a netlist **as a check only**: every
/// obligation is solved (UNSAT must carry an accepted DRAT, SAT must replay) and nothing else
/// is done: no controls, no non-vacuity witness, no row. This is what the sweep needs of such a
/// claim on a mutant: does it still hold?
///
/// Returns the failing groups: `Some(groups)` is a replayed counterexample of the first failing
/// obligation; `None` means every obligation held. Any other failure (no verdict inside the
/// budget, a rejected certificate, a malformed claim) is an `Err`, never a pass.
///
/// `spend` is told the conflicts of **every** solve right after it, before the verdict is
/// judged, so the caller's aggregate meter counts the work of a solve that ends in an `Err`
/// (undecided, a rejected certificate) or of an earlier obligation of a claim whose later
/// obligation fails.
pub(crate) fn check_transition(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &CutAig,
    limits: &Limits,
    spend: &mut dyn FnMut(u64),
) -> Result<Option<Vec<String>>, Failure> {
    check_claim(claim, cut, limits)?;
    let list = obligations(claim);
    let reference = Ob::build(claim, cut, list[0].0, Mode::Real, limits)?.digests;
    let ctx = Ctx {
        claim,
        net,
        cut,
        limits,
        reference,
    };
    for (obl, _) in list {
        let ob = Ob::build(claim, cut, obl, Mode::Real, limits)?;
        if ob.digests != ctx.reference {
            return Err(hw(
                Code::Hw10,
                "a predicate changed between two builds of the same claim",
            ));
        }
        let enc = ob.encode();
        check_checker_size(&enc.cnf)?;
        let out = solve_cnf(&enc.cnf, limits.max_conflicts, true);
        spend(out.conflicts);
        match judge(&enc.cnf, &out, limits)? {
            Judged::Holds(_) => {}
            Judged::Model(model) => {
                return match counterexample(&ctx, &ob, &enc, &model, obl, &row_id(claim, obl)) {
                    Failure::Counterexample(c) => Ok(Some(c.groups)),
                    other => Err(other),
                };
            }
        }
    }
    Ok(None)
}

/// The AIG form of every obligation of a transition claim (`reset`, `invariant`, `bmc`), in
/// the order [`prove_transition`] takes them: `(row id, graph, roots)`, where the roots are the
/// constraints and then `Bad`, exactly the edges [`Ob::encode`] asserts (VER18 6.7, 6.8).
///
/// The same `check_claim`, the same `Ob::build` and the same `row_id` as the prover use, so
/// the graph handed out is the one whose CNF the prover solves; nothing here is a second
/// reading of the claim.
pub(crate) fn obligation_graphs(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<Vec<(String, Aig, Vec<Edge>)>, Failure> {
    let cut = import(net).map_err(|e| {
        hw(
            Code::Hw01,
            format!("the netlist cannot be imported: {}", echo(&e.to_string())),
        )
    })?;
    check_claim(claim, &cut, limits)?;
    let obls: Vec<Obl> = match claim.kind {
        Kind::Reset => vec![Obl::Reset],
        Kind::Bmc => vec![Obl::Bmc],
        _ => (0..claim.invs.len())
            .flat_map(|j| [Obl::Base(j), Obl::Step(j)])
            .collect(),
    };
    let mut out = Vec::with_capacity(obls.len());
    for obl in obls {
        let ob = Ob::build(claim, &cut, obl, Mode::Real, limits)?;
        let mut roots = ob.constraints.clone();
        roots.push(ob.bad);
        out.push((row_id(claim, obl), ob.aig, roots));
    }
    Ok(out)
}

/// Prove a `reset`, `invariant` or `bmc` claim: every gate, fail closed. One row per
/// obligation (`reset` and `bmc`: one; `invariant`: a base and a step row per conjunct).
pub(crate) fn prove_transition(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> Result<crate::prove::Report, Failure> {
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
    check_claim(claim, &cut, limits)?;

    // The obligations, the first one apart (a claim always has one: the evidence the report
    // carries is the first row's).
    let mut list = obligations(claim);
    let head = list.remove(0);
    let tail = list;

    // The reference: the predicates of the first obligation's build, which every later build
    // (every obligation, every control) must reproduce.
    let reference = Ob::build(claim, &cut, head.0, Mode::Real, limits)?.digests;
    let ctx = Ctx {
        claim,
        net,
        cut: &cut,
        limits,
        reference,
    };

    let spec = spec_digest(claim);
    let env_id = claim.env.as_ref().map(|c| c.id.clone());
    let one = |obl: Obl, kind: RowKind| -> Result<(Row, RowEvidence), Failure> {
        let id = row_id(claim, obl);
        let out = run_obligation(&ctx, obl, &id)?;
        let clocks = if obl == Obl::Bmc {
            claim.bound as usize
        } else {
            1
        };
        let label = match (kind, out.collapse) {
            (RowKind::Bmc, _) => label_bmc(claim.bound),
            (RowKind::Reset, None) => LABEL_SAT_DRAT.to_string(),
            (RowKind::Reset, Some(r)) => label_sat_collapsed(r),
            _ => LABEL_INDUCTION.to_string(),
        };
        let induction = matches!(kind, RowKind::InvariantBase | RowKind::InvariantStep);
        let row = Row {
            id: id.clone(),
            netlist: netlist_id.clone(),
            module: net.top.clone(),
            module_sha: netlist_id.clone(),
            method: if induction {
                Method::Induction
            } else {
                Method::SatDrat
            },
            k: match kind {
                RowKind::Bmc => Some(claim.bound),
                RowKind::InvariantBase | RowKind::InvariantStep => Some(1),
                _ => None,
            },
            domain: "-".to_string(),
            cases: None,
            ands: Some(out.ands),
            vars: Some(out.vars),
            clauses: Some(out.clauses),
            cnf: Some(out.cnf),
            spec: spec.clone(),
            abs: None,
            iface: Some(iface(claim, &ctx.reference, clocks)),
            inv: None,
            reset: None,
            env: env_id.clone(),
            verdict: RowVerdict::Unsat,
            collapsed: out.collapse.map_or(Collapsed::No, Collapsed::Reason),
            control: if out.control_is_reset_network {
                ControlKind::SatResetNetwork
            } else {
                ControlKind::Sat
            },
            control_index: Some(out.control_index),
            conj_controls: Some(out.conj),
            witness: true,
            diff_start: None,
            label,
            kind: Some(kind),
            bounded: (kind == RowKind::Bmc).then_some(claim.bound),
            cites: Vec::new(),
            brick: None,
        };
        let ev = RowEvidence {
            id,
            evidence: out.evidence,
            control: out.control,
            survivors: out.survivors,
        };
        Ok((row, ev))
    };
    let (first_row, first_ev) = one(head.0, head.1)?;
    let (evidence, control, survivors) = (
        first_ev.evidence.clone(),
        first_ev.control.clone(),
        first_ev.survivors.clone(),
    );
    let mut rows = vec![first_row];
    let mut per_row = vec![first_ev];
    for (obl, kind) in tail {
        let (r, e) = one(obl, kind)?;
        rows.push(r);
        per_row.push(e);
    }
    Ok(crate::prove::Report {
        rows,
        uncommitted: Uncommitted {
            evidence,
            control,
            survivors,
            notes: vec![
                "control and counterexample models replayed on the AIG evaluator, the concrete predicates and hnl_flat::Machine (the hardware-vm simulator is a later slice)"
                    .to_string(),
                format!("claim {}", echo(&claim.id)),
            ],
            rows: per_row,
        },
        calibration: None,
    })
}

/// The solver-only check of a transition claim (reset, invariant, bmc) on `net`, for mutation
/// adequacy (VER18 7.6): build each obligation exactly as [`prove_transition`] does and solve it
/// with no proof, no controls and no witnesses. SAT is replayed on the concrete predicates and
/// the cycle model by the same `counterexample` code the real obligation uses, so a kill is a
/// counterexample that replays; UNSAT is "the obligation still holds" (not a proof: nothing
/// here writes a row).
pub(crate) fn light_transition(
    claim: &Claim<'_>,
    net: &FlatNetlist,
    limits: &Limits,
) -> crate::adequacy::Full {
    use crate::adequacy::Full;
    let run = || -> Result<Full, Failure> {
        let cut = import(net).map_err(|e| {
            hw(
                Code::Hw01,
                format!("the netlist cannot be imported: {}", echo(&e.to_string())),
            )
        })?;
        check_claim(claim, &cut, limits)?;
        let obls: Vec<Obl> = match claim.kind {
            Kind::Reset => vec![Obl::Reset],
            Kind::Bmc => vec![Obl::Bmc],
            _ => (0..claim.invs.len())
                .flat_map(|j| [Obl::Base(j), Obl::Step(j)])
                .collect(),
        };
        let first = *obls
            .first()
            .ok_or_else(|| hw(Code::Hw10, "a transition claim with no obligation"))?;
        let reference = Ob::build(claim, &cut, first, Mode::Real, limits)?.digests;
        let ctx = Ctx {
            claim,
            net,
            cut: &cut,
            limits,
            reference,
        };
        for obl in obls {
            let ob = Ob::build(claim, &cut, obl, Mode::Real, limits)?;
            let enc = ob.encode();
            check_checker_size(&enc.cnf)?;
            match solve_cnf(&enc.cnf, limits.max_conflicts, false).verdict {
                Verdict::Unsat => {}
                Verdict::Unknown => {
                    return Ok(Full::Unknown("the conflict budget ran out".to_string()))
                }
                Verdict::Sat(model) => {
                    let id = row_id(claim, obl);
                    return match counterexample(&ctx, &ob, &enc, &model, obl, &id) {
                        Failure::Counterexample(_) => Ok(Full::Killed),
                        other => Ok(Full::Unknown(other.to_string())),
                    };
                }
            }
        }
        Ok(Full::Holds)
    };
    run().unwrap_or_else(|e| Full::Unknown(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BvDomain, Pred, SpecIo};
    use hnl_flat::{Cell, CellKind, Flop, FlopKind, InputPort, OutputPort};

    /// `q <- !q` (or `q <- q` when `hold`), reset by input 1 (`rst`): ids 0 and 1 are the
    /// constants, 2 is `clk`, 3 is `rst`, 4 is `q`, 5 is the inverter.
    fn toggler(hold: bool) -> FlatNetlist {
        FlatNetlist {
            top: "tog".into(),
            inputs: vec![
                InputPort {
                    name: "clk".into(),
                    width: 1,
                },
                InputPort {
                    name: "rst".into(),
                    width: 1,
                },
            ],
            outputs: vec![OutputPort {
                name: "q".into(),
                bits: vec![4],
            }],
            flops: vec![Flop {
                kind: FlopKind::DffR,
                d: if hold { 4 } else { 5 },
                clk: 2,
                r: Some(3),
                s: None,
            }],
            cells: vec![Cell {
                kind: CellKind::Not,
                ins: vec![4],
            }],
            symbols: vec![],
        }
    }

    struct Rst;
    impl Pred for Rst {
        fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
            io.inputs[1].clone()
        }
    }

    struct Low;
    impl Pred for Low {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            let q = d.bit(&io.state, 0);
            d.not(&q)
        }
    }

    #[test]
    fn a_cut_and_a_cycle_model_that_disagree_are_an_internal_error() {
        let cut = hnl_aig::import(&toggler(false)).unwrap();
        let other = toggler(true);
        let e = run_clocks(&other, &cut, &[false], &[vec![false]]).unwrap_err();
        assert!(matches!(e, Failure::Internal(_)), "{e}");
        // The same net agrees with itself.
        let ok = run_clocks(&toggler(false), &cut, &[false], &[vec![false]]).unwrap();
        assert_eq!(ok, vec![vec![true]]);
    }

    #[test]
    fn a_point_of_the_wrong_shape_is_not_replayed() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let claim = Claim::reset("a/b/reset", "s", &Rst, &[false]);
        for pt in [
            Point {
                s: vec![],
                is: vec![vec![false, false]],
            },
            Point {
                s: vec![false],
                is: vec![vec![false, false]],
            },
            Point {
                s: vec![false],
                is: vec![],
            },
        ] {
            let e = replay(&claim, &net, &cut, Obl::Reset, Mode::Real, &pt).unwrap_err();
            assert!(matches!(e, Failure::Internal(_)), "{e}");
        }
    }

    #[test]
    fn a_cone_walk_ignores_an_edge_outside_the_graph() {
        let cut = hnl_aig::import(&toggler(false)).unwrap();
        let mut big = Aig::new();
        let mut far = big.input();
        for _ in 0..cut.aig.num_nodes() + 3 {
            let x = big.input();
            far = big.and(far, x);
        }
        assert!(cone_nodes(&cut.aig, far).iter().all(|b| !b));
    }

    #[test]
    fn a_claim_without_its_parts_is_refused_before_any_solving() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        let mut c: Claim<'_> = Claim::invariant("a/b/inv", "s", &Rst).into();
        c.rst = None;
        let e = check_claim(&c, &cut, &lim).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
        // Not constructible through the public builders (`PredicateClaim` is the only type
        // with `with_predicate`); the engine refuses the shape all the same.
        let c = crate::PredicateClaim(Claim::reset("a/b/reset", "s", &Rst, &[false]))
            .with_predicate(&Rst)
            .0;
        let e = check_claim(&c, &cut, &lim).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    }

    /// The check a sweep runs on a mutant tells its caller the conflicts of **every** solve,
    /// including one that ends without a verdict: the aggregate meter must not lose them.
    #[test]
    fn check_transition_spends_the_conflicts_of_a_solve_that_ends_in_an_error() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let claim = Claim::reset("a/b/reset", "s", &Rst, &[false]);
        // the control: with the default budget it holds, and spends what it spends
        let mut held = 0u64;
        let ok = check_transition(&claim, &net, &cut, &Limits::default(), &mut |n| held += n);
        assert_eq!(ok.unwrap(), None);
        // a budget of nothing: no verdict. Whatever the solver spent is still reported.
        let starved = Limits {
            max_conflicts: 0,
            ..Limits::default()
        };
        let mut calls = 0usize;
        let mut spent = 0u64;
        let r = check_transition(&claim, &net, &cut, &starved, &mut |n| {
            calls += 1;
            spent += n;
        });
        // The solve ran (the closure was told) whether or not it reached a verdict.
        assert_eq!(calls, 1, "{r:?}");
        match r {
            Err(e) => assert_eq!(e.code(), Some(Code::Hw05), "{e}"),
            Ok(None) => assert!(spent <= held.max(1)),
            Ok(Some(_)) => panic!("the toggler's reset claim holds"),
        }
    }

    /// `check_claim` on a forged claim of every shape: each refusal names its code.
    #[test]
    fn every_malformed_claim_shape_is_refused_by_name() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        let refuse = |c: &Claim<'_>, l: &Limits, want: Code, what: &str| {
            let e = check_claim(c, &cut, l).unwrap_err();
            assert_eq!(e.code(), Some(want), "{what}: {e}");
        };
        // A claim that cites.
        let c = Claim::from(Claim::invariant("a/b/i", "s", &Rst).with_predicate(&Rst))
            .with_inv("a/b/x", "a/b/y", &Rst);
        refuse(&c, &lim, Code::Hw10, "cites an invariant");
        let mut c = Claim::invariant("a/b/i", "s", &Rst).with_predicate(&Rst);
        c.0.reset = Some("a/b/y".into());
        refuse(&c, &lim, Code::Hw10, "cites a reset");
        // A conjunct with no entry in the name list (the two are pushed together by the
        // builders; a claim in which they differ would give a row no id).
        let mut c = Claim::invariant("a/b/i", "s", &Rst).with_predicate(&Rst);
        c.0.conj_names.clear();
        refuse(&c, &lim, Code::Hw10, "a conjunct without a name entry");
        // Reset shapes.
        let c = Claim::reset("a/b/r", "s", &Rst, &[false]).with_dont_care(&[0]);
        refuse(&c, &lim, Code::Hw10, "don't-care");
        let c = Claim::reset("a/b/r", "s", &Rst, &[false, false]);
        refuse(&c, &lim, Code::Hw10, "init width");
        let small = Limits {
            max_state_bits: 0,
            ..Limits::default()
        };
        let c = Claim::reset("a/b/r", "s", &Rst, &[false]);
        refuse(&c, &small, Code::Hw01, "too many state bits");
        // Invariant shapes.
        let c = Claim::invariant("a/b/i", "s", &Rst);
        refuse(&c, &lim, Code::Hw10, "no conjunct");
        let c = Claim::invariant("a/b/i", "s", &Rst)
            .with_conjunct("a", &Rst)
            .with_conjunct("b", &Rst);
        let one = Limits {
            max_conjuncts: 1,
            ..Limits::default()
        };
        refuse(&c, &one, Code::Hw01, "too many conjuncts");
        let c = Claim::invariant("a/b/i", "s", &Rst)
            .with_conjunct("a", &Rst)
            .with_conjunct("a", &Rst);
        refuse(&c, &lim, Code::Hw10, "duplicate names");
        let c = Claim::invariant("a/b/i", "s", &Rst).with_conjunct("a b", &Rst);
        refuse(&c, &lim, Code::Hw10, "hostile name");
        let c = Claim::invariant("a/b/i", "s", &Rst)
            .with_predicate(&Rst)
            .with_predicate(&Rst);
        refuse(&c, &lim, Code::Hw10, "unnamed twice");
        // Bmc shapes.
        let c = Claim::bmc("a/b/m", "s", &Rst, 0).with_predicate(&Rst);
        refuse(&c, &lim, Code::Hw10, "depth 0");
        let c = Claim::bmc("a/b/m", "s", &Rst, 33).with_predicate(&Rst);
        refuse(&c, &lim, Code::Hw01, "depth over the limit");
        // A well-formed bmc claim passes.
        let c = Claim::bmc("a/b/m", "s", &Rst, 2).with_predicate(&Rst);
        assert!(check_claim(&c, &cut, &lim).is_ok());
        // No flip-flop.
        let comb = hnl_aig::import(&FlatNetlist {
            top: "w".into(),
            inputs: vec![InputPort {
                name: "a".into(),
                width: 1,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: vec![2],
            }],
            flops: vec![],
            cells: vec![],
            symbols: vec![],
        })
        .unwrap();
        let c = Claim::invariant("a/b/i", "s", &Rst).with_predicate(&Rst);
        let e = check_claim(&c, &comb, &lim).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    }

    #[test]
    fn a_replay_that_disagrees_with_the_solver_is_named() {
        let good = Rep {
            holds: true,
            bad: true,
            bits: vec![false, true],
            clock_ok: vec![],
        };
        let say = |holds, bad| EdgeSay { holds, bad };
        for control in [false, true] {
            assert!(replay_inconsistency(&good, &say(true, true), control).is_none());
            assert!(replay_inconsistency(&good, &say(false, true), control).is_some());
            let mut r = good.clone();
            r.holds = false;
            assert!(replay_inconsistency(&r, &say(true, true), control).is_some());
            assert!(replay_inconsistency(&good, &say(true, false), control).is_some());
            let mut r = good.clone();
            r.bad = false;
            assert!(replay_inconsistency(&r, &say(true, true), control).is_some());
        }
        // The two audiences read differently.
        let msg = |c| replay_inconsistency(&good, &say(false, true), c).unwrap();
        assert_ne!(msg(true), msg(false));
        let msg = |c| replay_inconsistency(&good, &say(true, false), c).unwrap();
        assert_ne!(msg(true), msg(false));
    }

    #[test]
    fn a_control_that_fails_for_the_wrong_reason_is_named() {
        let rep = |bits: Vec<bool>| Rep {
            holds: true,
            bad: true,
            bits,
            clock_ok: vec![],
        };
        let real = |holds, bad| Rep {
            holds,
            bad,
            bits: vec![],
            clock_ok: vec![],
        };
        let one = rep(vec![false, true]);
        assert!(control_inconsistency(&one, &real(true, false), Mode::Real).is_none());
        assert!(control_inconsistency(&one, &real(true, false), Mode::FlipBit(1)).is_none());
        assert!(control_inconsistency(&one, &real(true, false), Mode::FlipBit(0)).is_some());
        assert!(control_inconsistency(&one, &real(true, true), Mode::Real).is_some());
        assert!(control_inconsistency(&one, &real(false, false), Mode::Real).is_some());
    }

    #[test]
    fn a_witness_the_graph_or_the_predicates_do_not_see_is_named() {
        assert!(witness_inconsistency(true, true, true).is_none());
        assert!(witness_inconsistency(false, true, true).is_some());
        assert!(witness_inconsistency(true, false, true).is_some());
        assert!(witness_inconsistency(true, true, false).is_some());
    }

    #[test]
    fn a_budget_that_the_final_assembly_overruns_is_hw01() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let claim = Claim::bmc("a/b/m", "s", &Rst, 6).with_predicate(&Low);
        // Somewhere between "the unrolling fits" and "everything fits" the OR over the clocks
        // pushes the graph past the budget after the domain's own check passed.
        let mut tails = 0;
        for budget in 0..64 {
            let lim = Limits {
                max_ands: budget,
                ..Limits::default()
            };
            if let Err(e) = Ob::build(&claim, &cut, Obl::Bmc, Mode::Real, &lim) {
                assert_eq!(e.code(), Some(Code::Hw01), "{budget}: {e}");
                if e.to_string().contains("AND nodes, over the budget") {
                    tails += 1;
                }
            }
        }
        assert!(tails > 0);
    }

    #[test]
    fn a_predicate_that_adds_a_variable_or_replaces_the_graph_is_hw10() {
        use bit_blaster::bv::BitVec;
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        let conc = |d: &mut Concrete, _io: &SpecIo<crate::Lanes>| d.constant(1, 1);
        // An extra free variable.
        let claim = Claim::invariant("a/b/i", "s", &Rst)
            .with_predicate(&Low)
            .with_env_parts(
                "a/b/e",
                |d: &mut Symbolic, io: &SpecIo<BitVec>| {
                    d.aig_mut().input();
                    io.inputs[0].clone()
                },
                conc,
            );
        let e = Ob::build(&claim, &cut, Obl::Base(0), Mode::Real, &lim)
            .err()
            .unwrap();
        assert!(e.to_string().contains("free variables"), "{e}");
        // The netlist's part of the graph replaced by another graph of the same shape.
        let claim = Claim::invariant("a/b/i", "s", &Rst)
            .with_predicate(&Low)
            .with_env_parts(
                "a/b/e",
                |d: &mut Symbolic, _io: &SpecIo<BitVec>| {
                    let mut g = Aig::new();
                    let a = g.input();
                    g.input();
                    *d.aig_mut() = g;
                    BitVec { bits: vec![a] }
                },
                conc,
            );
        let e = Ob::build(&claim, &cut, Obl::Base(0), Mode::Real, &lim)
            .err()
            .unwrap();
        assert!(e.to_string().contains("replaced the netlist's part"), "{e}");
    }

    #[test]
    fn a_candidate_that_is_not_an_edit_not_valid_or_not_the_interface_is_hw06() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let hw06 = |r: Result<(FlatNetlist, CutAig), Failure>, what: &str| {
            let e = r.err().unwrap();
            assert_eq!(e.code(), Some(Code::Hw06), "{e}");
            assert!(e.to_string().contains(what), "{e}");
        };
        hw06(
            candidate(
                0,
                &Mutation::Sibling {
                    cell: 99,
                    to: CellKind::Buf,
                },
                &net,
                &cut,
            ),
            "not a netlist edit",
        );
        hw06(
            candidate(
                1,
                &Mutation::Sibling {
                    cell: 0,
                    to: CellKind::And3,
                },
                &net,
                &cut,
            ),
            "not a valid netlist",
        );
        // A netlist with another number of flops is another interface.
        let mut two = toggler(false);
        two.flops.push(two.flops[0].clone());
        let other = hnl_aig::import(&two).unwrap();
        hw06(
            candidate(2, &Mutation::Identity, &net, &other),
            "changed the interface",
        );
        assert!(candidate(3, &Mutation::Identity, &net, &cut).is_ok());
    }

    #[test]
    fn a_control_search_that_finds_nothing_names_its_survivors() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        let claim = Claim::reset("a/b/r", "s", &Rst, &[false]);
        let reference = Ob::build(&claim, &cut, Obl::Reset, Mode::Real, &lim)
            .unwrap()
            .digests;
        let ctx = Ctx {
            claim: &claim,
            net: &net,
            cut: &cut,
            limits: &lim,
            reference,
        };
        // No candidates at all, and a list whose only entry cannot kill the obligation.
        for list in [vec![], vec![Mutation::Identity]] {
            let e = pick_control(&ctx, Obl::Reset, &list).unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw06), "{e}");
            assert!(e.to_string().contains("no control"), "{e}");
        }
        // The reset network is a control for the reset obligation.
        let (i, m, survivors) = pick_control(
            &ctx,
            Obl::Reset,
            &[Mutation::Identity, Mutation::ResetNetwork],
        )
        .unwrap();
        assert_eq!((i, m, survivors.len()), (1, Mutation::ResetNetwork, 1));
    }

    // ------------------------------------------- no default in the passing direction --

    #[test]
    fn an_obligation_that_needs_a_reset_predicate_is_refused_without_one() {
        // `check_claim` refuses the claim first; the builder does not lean on it. The default
        // it once had (the constant FALSE) made the constraint set unsatisfiable, which is the
        // direction in which an obligation PASSES.
        let net = toggler(true);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        let mut reset = Claim::reset("a/b/reset", "s", &Rst, &[false]);
        reset.rst = None;
        let mut inv = Claim::invariant("a/b/inv", "s", &Rst).with_predicate(&Low);
        inv.0.rst = None;
        let mut bmc = Claim::bmc("a/b/bmc", "s", &Rst, 2).with_predicate(&Low);
        bmc.0.rst = None;
        for (claim, obl) in [(&reset, Obl::Reset), (&inv, Obl::Base(0)), (&bmc, Obl::Bmc)] {
            let e = Ob::build(claim, &cut, obl, Mode::Real, &lim).err().unwrap();
            assert_eq!(e.code(), Some(Code::Hw10), "{obl:?}: {e}");
            assert!(e.to_string().contains("no reset predicate"), "{e}");
        }
        // The step obligation reads no reset predicate: it builds, and its premise is P.
        let ob = Ob::build(&inv, &cut, Obl::Step(0), Mode::Real, &lim).unwrap();
        assert_eq!(ob.constraints.len(), 1);
        assert_eq!(ob.witnesses.len(), 1);
    }

    #[test]
    fn a_reset_obligation_needs_one_intended_value_per_state_bit() {
        let net = toggler(true);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        for init in [&[][..], &[false, false][..]] {
            let claim = Claim::reset("a/b/reset", "s", &Rst, init);
            let e = Ob::build(&claim, &cut, Obl::Reset, Mode::Real, &lim)
                .err()
                .unwrap();
            assert_eq!(e.code(), Some(Code::Hw10), "{e}");
            assert!(e.to_string().contains("initial values"), "{e}");
        }
        // The concrete reading of the same malformed claim: a state bit with no intended value
        // is violated, whatever the design does. (`false` as a default would have agreed with a
        // design that resets to 0.)
        let claim = Claim::reset("a/b/reset", "s", &Rst, &[]);
        let pt = Point {
            s: vec![true],
            // The cut's one variable input is `rst` (the clock is not a variable): asserted.
            is: vec![vec![true]],
        };
        let rep = replay(&claim, &net, &cut, Obl::Reset, Mode::Real, &pt).unwrap();
        assert_eq!(rep.bits, [true]);
        assert!(rep.bad);
        // With the value stated, the same point is a reset to 0 that agrees.
        let claim = Claim::reset("a/b/reset", "s", &Rst, &[false]);
        let rep = replay(&claim, &net, &cut, Obl::Reset, Mode::Real, &pt).unwrap();
        assert_eq!(rep.bits, [false]);
        assert_eq!((rep.holds, rep.bad), (true, false));
    }

    #[test]
    fn every_missing_part_reads_in_the_failing_direction() {
        // The remaining defaults of this module, each checked for its direction: SAT, a
        // violated property or a constraint that does not hold. None of them can turn a
        // malformed claim into UNSAT.
        let net = toggler(true);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        let inv = Claim::invariant("a/b/inv", "s", &Rst).with_predicate(&Low);
        // A conjunct index past the set: `Bad` is the constant TRUE (a counterexample at
        // once), and its control, the constant FALSE (UNSAT: the control is refused).
        let ob = Ob::build(&inv, &cut, Obl::Base(7), Mode::Real, &lim).unwrap();
        assert_eq!(ob.bad, Edge::TRUE);
        let ob = Ob::build(&inv, &cut, Obl::Base(7), Mode::FlipProp(0), &lim).unwrap();
        assert_eq!(ob.bad, Edge::FALSE);
        // A bmc control for a clock past the depth: FALSE, so the control is UNSAT and refused.
        let bmc = Claim::bmc("a/b/bmc", "s", &Rst, 2).with_predicate(&Low);
        let ob = Ob::build(&bmc, &cut, Obl::Bmc, Mode::FlipProp(9), &lim).unwrap();
        assert_eq!(ob.bad, Edge::FALSE);
        // Concretely: a missing reset predicate does not hold, a missing conjunct is violated,
        // a clock past the depth is not a kill.
        let pt = Point {
            s: vec![false],
            is: vec![vec![true], vec![false]],
        };
        let mut no_rst = Claim::invariant("a/b/inv", "s", &Rst).with_predicate(&Low);
        no_rst.0.rst = None;
        let rep = replay(&no_rst, &net, &cut, Obl::Base(0), Mode::Real, &pt).unwrap();
        assert!(!rep.holds);
        let rep = replay(&inv, &net, &cut, Obl::Base(7), Mode::Real, &pt).unwrap();
        assert_eq!((rep.holds, rep.bad), (true, true));
        let rep = replay(&bmc, &net, &cut, Obl::Bmc, Mode::FlipProp(9), &pt).unwrap();
        assert!(!rep.bad);
    }

    /// The per-conjunct controls cannot come out UNSAT on an obligation that holds and is
    /// witnessed (see `conjunct_controls`); the arm that refuses one is a guard against a
    /// builder that does not read the conjunct. Here the builder is asked for conjuncts it
    /// does not have (a bmc clock past the depth, a conjunct index past the set): the
    /// control is the constant FALSE, UNSAT, and the row is refused with `HW06`.
    #[test]
    fn a_conjunct_control_that_is_unsat_refuses_the_row() {
        let net = toggler(true);
        let cut = hnl_aig::import(&net).unwrap();
        let lim = Limits::default();
        for (claim, obl, good, bad) in [
            (
                Claim::bmc("a/b/bmc", "s", &Rst, 2).with_predicate(&Low),
                Obl::Bmc,
                vec![Mode::FlipProp(0), Mode::FlipProp(1)],
                Mode::FlipProp(9),
            ),
            (
                Claim::invariant("a/b/inv", "s", &Rst).with_predicate(&Low),
                Obl::Base(7),
                vec![],
                Mode::FlipProp(0),
            ),
        ] {
            let reference = Ob::build(&claim, &cut, obl, Mode::Real, &lim)
                .unwrap()
                .digests;
            let ctx = Ctx {
                claim: &claim,
                net: &net,
                cut: &cut,
                limits: &lim,
                reference,
            };
            // The controls `run_obligation` asks for: all SAT, all replayed.
            assert_eq!(conjunct_controls(&ctx, obl, &good).unwrap(), good.len());
            assert_eq!(conjunct_controls(&ctx, obl, &[]).unwrap(), 0);
            // One the builder has nothing for.
            let mut modes = good.clone();
            modes.push(bad);
            let e = conjunct_controls(&ctx, obl, &modes).unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw06), "{e}");
            assert!(e.to_string().contains("is UNSAT"), "{e}");
        }
    }

    /// A control candidate is a copy of the netlist with one edit, and must have the cut's
    /// interface: the control's model is decoded against the original's inputs and state. No
    /// mutation of the catalogue changes the interface, so the guard is checked here with a
    /// cut that is not the mutated netlist's (one more input).
    #[test]
    fn a_candidate_with_another_interface_is_refused() {
        let net = toggler(false);
        let cut = hnl_aig::import(&net).unwrap();
        let m = crate::mutate::catalogue(&net, 8)
            .into_iter()
            .next()
            .expect("the inverter can be mutated");
        assert!(candidate(0, &m, &net, &cut).is_ok());
        let mut wider = net.clone();
        wider.inputs.push(InputPort {
            name: "spare".into(),
            width: 1,
        });
        let other = hnl_aig::import(&wider).unwrap();
        assert_ne!(other.i.len(), cut.i.len());
        let e = candidate(0, &m, &net, &other).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw06), "{e}");
        assert!(e.to_string().contains("changed the interface"), "{e}");
    }

    /// A template instantiated over other variables is the same function of them; and its
    /// two refusals: past the node budget (before a node is added), and a variable with no
    /// replacement (an internal error, never a silent constant).
    #[test]
    fn a_template_is_the_same_structure_over_other_variables() {
        let mut g = Aig::new();
        let (a, b, c, d) = (g.input(), g.input(), g.input(), g.input());
        // f(a, b) = a & !b, complemented at the root.
        let f = !g.and(a, !b);
        let t = Template::of(&g, f);
        let over = t
            .over(&mut g, 100, |k| {
                [Some(c), Some(d)].get(k).copied().flatten()
            })
            .unwrap();
        for bits in 0..16u32 {
            let ins: Vec<bool> = (0..4).map(|k| bits >> k & 1 == 1).collect();
            assert_eq!(g.eval(over, &ins), !(ins[2] && !ins[3]), "{bits:04b}");
        }
        // The constant keeps no variable.
        let k = Template::of(&g, Edge::TRUE);
        assert_eq!(k.over(&mut g, 100, |_| None).unwrap(), Edge::TRUE);
        // The budget counts the instance before it is added.
        let before = g.num_ands();
        let e = t.over(&mut g, before, |_| Some(c)).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw01), "{e}");
        assert_eq!(g.num_ands(), before);
        // A variable with no replacement.
        let e = t.over(&mut g, 100, |k| (k == 0).then_some(c)).unwrap_err();
        assert_eq!(e.code(), None, "{e}");
        assert!(e.to_string().contains("no replacement"), "{e}");
        // A template whose root is outside its own cone list (a graph out of order).
        let broken = Template {
            root: f,
            cone: Vec::new(),
        };
        assert!(broken
            .over(&mut g, 100, |_| Some(c))
            .unwrap_err()
            .code()
            .is_none());
        let broken = Template {
            root: f,
            cone: vec![f.node()],
        };
        assert!(broken
            .over(&mut g, 100, |_| Some(c))
            .unwrap_err()
            .code()
            .is_none());
    }
}
