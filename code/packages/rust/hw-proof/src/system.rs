//! # `TransitionSystem`: what the `refine` driver is run over (VER04y 7.2, slice 6a)
//!
//! The `refine` driver (`refine_prove`) used to take a `FlatNetlist`. It never needed a
//! netlist, only a **transition**: a graph with a state, an input, a next-state edge per
//! state bit and an output edge per output bit. Everything else it did with the netlist was
//! one of four jobs, and each job is now a method of one trait:
//!
//! ```text
//!   job                                     before                       now
//!   --------------------------------------  ---------------------------  ----------------------
//!   the edges: s, i, d(s,i), o(s,i)         CutAig                       transition()
//!   the row identity (what was proved)      hnlf-sha256 of the netlist   identity()
//!   the controls (a sabotaged copy that     mutate::apply, reset         controls()
//!     must make the obligation SAT)         network, flop cones
//!   the second engine of the replay         hnl_flat::Machine            replay()
//!   what a claim must state                 Rst, Inv, Boundary, citations  rules()
//! ```
//!
//! ```text
//!                          +---------------------------+
//!      Refinement -------->|   refine driver           |<-------- TransitionSystem
//!      (Boundary, Inv,     |   miter, CNF, cdcl-sat,   |          NetlistSystem  (this crate)
//!       Machine, abs)      |   drat-check, row text    |          a toy system   (tests)
//!                          +---------------------------+          WarrantSystem  (slice 6b)
//! ```
//!
//! There is **one** builder of `Bad`, one CNF, one solver and one checker. A system is not a
//! netlist in disguise: [`Transition`] is built from edges, never from a `FlatNetlist` or a
//! `CutAig`, and the netlist system is merely the one implementation that happens to wrap
//! them.
//!
//! ## What a system adds to the obligations
//!
//! A netlist has an asynchronous reset pin, so the netlist system's claims carry `Rst`, the
//! second form of `reset` (VER18 5.3) and the `Boundary`/`Inv` minimum. A system with no
//! reset pin (a Warrant `machine`) says where it starts with a predicate over its own state,
//! `I.init`, and the driver adds two things for it (VER04y 6.1):
//!
//! ```text
//!   init   for all s with I.init(s):   Boundary(s)  and  A.init(abs(s))  and  A.inv(abs(s))
//!   (e)    for all s with Boundary(s) and Inv(s):   A.inv(abs(s))        [if A has an inv]
//! ```
//!
//! | what | netlist system | system with `init` |
//! |---|---|---|
//! | `Rst` | required | refused (no reset pin) |
//! | second-form `reset` claim, cited by `refine` | required | not used |
//! | `Boundary` and `Inv` conjuncts | at least one each | any number, `Inv` may be empty |
//! | `inv/base`, `inv/step` rows | `induct` (netlist-bound) | when the claim has an `Inv`, cited by the `refine` row |
//! | `init` row | never | always, cited by the `refine` row |
//! | (e) | when `A` has an `inv` | when `A` has an `inv` |
//! | label | the netlist labels of VER18 8.6 | `LABEL_REFINE_SYSTEM`, `LABEL_INIT_SYSTEM`; with a [`SystemDescription`], `label_warrant` (VER04y 7.5) |
//!
//! ## A worked example: the two-bit counter
//!
//! ```text
//!   state s = (b0, b1)      input i = (en)      d = (b0 ^ en, b1 ^ (b0 & en))      o = (b1)
//!
//!   AIG inputs, in creation order:   0: en   1: b0   2: b1          (i first, then s)
//!   Transition::from_parts(aig, i = [en], s = [b0, b1], d = [..], o = [b1], ports, init)
//!   I.init(s) = !b0 & !b1           (a predicate over the state variables only)
//! ```
//!
//! ## Why the fields are private
//!
//! [`Transition::from_parts`] checks the shape the driver reads without checking again: the
//! variables are `i` then `s`, every edge names a node of the graph, `d` has one edge per
//! state bit, `o` one per output bit, the ports cover the input edges in order, and `init`
//! reads state variables only. A struct whose fields were public could be built without
//! those checks.

use crate::error::{Code, Failure};
use crate::induct::{cone_inputs_within, run_clocks_out};
use crate::mutate::{
    apply, catalogue_in, catalogue_in_reserving, cone_of_flops, cone_of_flops_and,
    reset_network_candidates, Mutation,
};
use bit_blaster::aig::{edge_value, Aig, Edge};
use hnl_aig::{import, CutAig, Port};
use hnl_flat::FlatNetlist;
use std::borrow::Cow;

/// The states after each clock and the outputs of each clock of one run.
pub type ClockRun = (Vec<Vec<bool>>, Vec<Vec<bool>>);

fn hw10(m: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw10, m)
}

// ---------------------------------------------------------------- the edges --

/// What the driver reads of a graph: the shape of a `CutAig`, as accessors, so that the
/// helpers that need only the shape (`port_map`, `io_over`, `instantiate_both`) serve a
/// `CutAig` and a [`Transition`] alike.
pub(crate) trait CutShape {
    fn aig(&self) -> &Aig;
    fn i(&self) -> &[Edge];
    fn s(&self) -> &[Edge];
    fn d(&self) -> &[Edge];
    fn o(&self) -> &[Edge];
    fn input_ports(&self) -> &[Port];
    fn output_ports(&self) -> &[Port];
}

impl CutShape for CutAig {
    fn aig(&self) -> &Aig {
        &self.aig
    }
    fn i(&self) -> &[Edge] {
        &self.i
    }
    fn s(&self) -> &[Edge] {
        &self.s
    }
    fn d(&self) -> &[Edge] {
        &self.d
    }
    fn o(&self) -> &[Edge] {
        &self.o
    }
    fn input_ports(&self) -> &[Port] {
        &self.input_ports
    }
    fn output_ports(&self) -> &[Port] {
        &self.output_ports
    }
}

/// The parts of a [`Transition`], before [`Transition::from_parts`] has checked them.
#[derive(Clone)]
pub struct TransitionParts {
    /// The graph. Its inputs are `i` then `s`, in creation order.
    pub aig: Aig,
    /// The primary-input edges, one per input variable (the clock is not one).
    pub i: Vec<Edge>,
    /// The state edges, one per state bit.
    pub s: Vec<Edge>,
    /// The next-state edges `d(s, i)`, one per state bit.
    pub d: Vec<Edge>,
    /// The output edges `o(s, i)`: all output ports in order, least significant bit first.
    pub o: Vec<Edge>,
    /// The input ports, in order. A port's bits are the `i` edges in sequence (a bit that
    /// is `clock_bit` reads constant 0 and is no variable).
    pub input_ports: Vec<Port>,
    /// The output ports, in order; their widths add up to `o.len()`.
    pub output_ports: Vec<Port>,
    /// `I.init(s)`: where the system starts, a predicate over state variables only. `None`:
    /// the system has no initial-state predicate (a netlist: its reset pin is `Rst`).
    pub init: Option<Edge>,
}

/// A checked transition graph: the one thing the refine driver unrolls.
#[derive(Clone)]
pub struct Transition {
    aig: Aig,
    i: Vec<Edge>,
    s: Vec<Edge>,
    d: Vec<Edge>,
    o: Vec<Edge>,
    input_ports: Vec<Port>,
    output_ports: Vec<Port>,
    init: Option<Edge>,
}

impl CutShape for Transition {
    fn aig(&self) -> &Aig {
        &self.aig
    }
    fn i(&self) -> &[Edge] {
        &self.i
    }
    fn s(&self) -> &[Edge] {
        &self.s
    }
    fn d(&self) -> &[Edge] {
        &self.d
    }
    fn o(&self) -> &[Edge] {
        &self.o
    }
    fn input_ports(&self) -> &[Port] {
        &self.input_ports
    }
    fn output_ports(&self) -> &[Port] {
        &self.output_ports
    }
}

impl Transition {
    /// Check `parts` and make a transition (`HW10` for any shape the driver would misread).
    pub fn from_parts(parts: TransitionParts) -> Result<Transition, Failure> {
        let t = Transition {
            aig: parts.aig,
            i: parts.i,
            s: parts.s,
            d: parts.d,
            o: parts.o,
            input_ports: parts.input_ports,
            output_ports: parts.output_ports,
            init: parts.init,
        };
        t.check()?;
        Ok(t)
    }

    /// The transition of an imported netlist: the same edges, copied.
    pub(crate) fn of_cut(cut: &CutAig) -> Result<Transition, Failure> {
        Transition::from_parts(TransitionParts {
            aig: cut.aig.clone(),
            i: cut.i.clone(),
            s: cut.s.clone(),
            d: cut.d.clone(),
            o: cut.o.clone(),
            input_ports: cut.input_ports.clone(),
            output_ports: cut.output_ports.clone(),
            init: None,
        })
    }

    fn check(&self) -> Result<(), Failure> {
        let (n_i, n_s) = (self.i.len(), self.s.len());
        if self.aig.num_inputs() != n_i + n_s {
            return Err(hw10(format!(
                "a transition's graph has {} variables, expected {n_i} input and {n_s} state bits",
                self.aig.num_inputs()
            )));
        }
        for (k, e) in self.i.iter().chain(&self.s).enumerate() {
            if self.aig.input_edge(k) != Some(*e) {
                return Err(hw10(
                    "a transition's input and state edges must be the graph's variables, inputs first and then state, in creation order",
                ));
            }
        }
        if self.d.len() != n_s {
            return Err(hw10(format!(
                "a transition has {} next-state edges for {n_s} state bits",
                self.d.len()
            )));
        }
        let width: usize = self.output_ports.iter().map(|p| p.bits.width()).sum();
        if self.o.len() != width {
            return Err(hw10(format!(
                "a transition has {} output edges for output ports {width} bits wide",
                self.o.len()
            )));
        }
        // Ports are matched by name everywhere downstream (the observed set, the abstraction map,
        // the data-input check): a repeated name would let a second port escape being compared.
        let mut names: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for p in self.input_ports.iter().chain(&self.output_ports) {
            if !names.insert(p.name.as_str()) {
                return Err(hw10(format!(
                    "a transition has two ports named {}; port names are unique across inputs and outputs",
                    crate::error::echo(&p.name)
                )));
            }
        }
        // Each output port is its slice of `o`, bit for bit.
        let mut at = 0;
        for p in &self.output_ports {
            let w = p.bits.width();
            if p.bits.bits[..] != self.o[at..at + w] {
                return Err(hw10(format!(
                    "output port {} is not its slice of the output edges",
                    crate::error::echo(&p.name)
                )));
            }
            at += w;
        }
        let nodes = self.aig.num_nodes();
        if self
            .d
            .iter()
            .chain(&self.o)
            .chain(&self.init)
            .any(|e| e.node() >= nodes)
        {
            return Err(hw10(
                "a transition names an edge that is not a node of its graph",
            ));
        }
        if crate::eval::port_map(self).is_err() {
            return Err(hw10(
                "a transition's input ports must be its input edges, in order (a clock bit excepted)",
            ));
        }
        if let Some(e) = self.init {
            if !cone_inputs_within(&self.aig, e, &(n_i..n_i + n_s)) {
                return Err(hw10(
                    "I.init is a predicate over state bits only; it reads a primary input",
                ));
            }
        }
        Ok(())
    }

    /// `I.init(s)`, if the system has one.
    pub fn init_edge(&self) -> Option<Edge> {
        self.init
    }

    /// Evaluate `d` and `o` on the graph itself, clock by clock: the states after each clock
    /// and the outputs of each clock. The one engine a system without a replay engine has.
    pub(crate) fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure> {
        let internal = |m: &str| Failure::Internal(format!("graph replay: {m}"));
        if s.len() != self.s.len() {
            return Err(internal("the state has the wrong length"));
        }
        let mut cur = s.to_vec();
        let (mut states, mut outs) = (Vec::new(), Vec::new());
        for i in is {
            if i.len() != self.i.len() {
                return Err(internal("an input vector has the wrong length"));
            }
            // One simulation of the whole graph per clock; every edge is read from it.
            let words: Vec<u64> = i.iter().chain(&cur).map(|&b| u64::from(b)).collect();
            let values = self.aig.simulate(&words);
            let bit = |e: &Edge| edge_value(&values, *e) & 1 == 1;
            outs.push(self.o.iter().map(bit).collect());
            cur = self.d.iter().map(bit).collect();
            states.push(cur.clone());
        }
        Ok((states, outs))
    }

    /// `I.init` at a state, on the graph itself.
    pub(crate) fn init_at(&self, s: &[bool]) -> Result<bool, Failure> {
        let Some(e) = self.init else {
            return Err(Failure::Internal(
                "a system with no initial-state predicate was asked for it".to_string(),
            ));
        };
        if s.len() != self.s.len() {
            return Err(Failure::Internal(
                "graph replay: the state has the wrong length".to_string(),
            ));
        }
        let all: Vec<bool> = vec![false; self.i.len()]
            .into_iter()
            .chain(s.iter().copied())
            .collect();
        Ok(self.aig.eval(e, &all))
    }
}

// ---------------------------------------------------------------- the trait --

/// Which obligation a control is for (the three forms of the driver).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// `refine`: `K` clocks, obligations (a) to (e).
    Refine,
    /// The second form of `reset` (VER18 5.3): one clock under `Rst`.
    ResetSecondForm,
    /// `init`: `Boundary`, `A.init` and `A.inv` on the system's own initial states.
    Init,
    /// `inv/base`: every `Inv` conjunct holds on the system's own initial states.
    InvBase,
    /// `inv/step`: from any state satisfying `Inv`, one clock keeps every conjunct.
    InvStep,
}

/// What the rows of a system built from a document of machines say in their `iface`
/// (VER04y 7.1), beside the digests the driver computes itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemDescription {
    /// The implementation machine's name.
    pub impl_machine: String,
    /// The specification machine's name.
    pub spec_machine: String,
    /// SHA-256 (64 hex digits) of the flatten layouts (VER04y 3.6).
    pub layout: String,
    /// The models both machines' `step` call, sorted, without repeats.
    pub shared: Vec<String>,
}

/// What a system is told when it is asked for its controls.
#[derive(Clone, Copy, Debug)]
pub struct ControlScope<'a> {
    /// The obligation the control is for.
    pub form: Form,
    /// The names of the output ports the claim compares (a `refine` obligation only).
    pub observed: &'a [String],
    /// The state bits the claim declared don't-care: nothing compared reads them.
    pub dont_care: &'a [bool],
    /// `K`.
    pub k: usize,
    /// The most candidates the engine will try ([`crate::Limits::max_candidates`]).
    pub max_candidates: usize,
}

/// One candidate control: a sabotaged copy of the system. The obligation, built over the
/// copy, must be SAT and its model must replay (VER18 7); the copy is made on demand.
pub struct Control<'s> {
    /// The catalogue id (`M-sibling`, `M-invert`, ...).
    pub id: String,
    /// What the candidate is: printed in the evidence, never in a receipt row.
    pub description: String,
    /// Whether the sabotage is the whole reset network at once (the row says so).
    pub reset_network: bool,
    /// Make the sabotaged system. It must have the interface of the original (the same
    /// input and state variables); a candidate that is not such an edit is an internal
    /// error, not a candidate left out.
    pub make: Box<dyn Fn() -> Result<Box<dyn TransitionSystem>, Failure> + 's>,
}

/// What a claim over the system must state (the properties that used to be the driver's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemRules {
    /// A system with an asynchronous reset pin (a netlist). The claim must then state `Rst`,
    /// at least one `Boundary` and one `Inv` conjunct, and cite its invariant claim and its
    /// second-form `reset` claim. A system without one has `init` instead: the claim states
    /// no `Rst`, cites nothing, and the driver adds the `init` row.
    pub requires_reset: bool,
}

/// What a row says it is about: the `netlist` field of the row, the module and its digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemIdentity {
    /// `hnlf-sha256:<hex>` for a netlist, `warrant:<hex>` for a Warrant document.
    pub netlist: String,
    /// The module name (an identifier token).
    pub module: String,
    /// The digest of the module itself, in the same spelling as `netlist`.
    pub module_sha: String,
}

/// The second engine of a replay: a model is decoded into a state and `K` input vectors and
/// run **outside** the graph the obligation was built on.
pub trait Replay {
    /// The states after each clock and the outputs of each clock from `s` under `is`.
    fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure>;
    /// Whether `I.init` holds at `s`.
    fn init(&self, s: &[bool]) -> Result<bool, Failure>;
    /// What this engine is, for the report's notes (a netlist: `hnl_flat::Machine`).
    fn name(&self) -> &str {
        "the system's own replay engine"
    }
}

/// A transition system the `refine` driver can be run over (see the module documentation).
pub trait TransitionSystem {
    /// The edges. Called many times: return a reference, do not rebuild.
    fn transition(&self) -> &Transition;

    /// What the rows are about. An error is a finding (`HW01`) about the system.
    fn identity(&self) -> Result<SystemIdentity, Failure>;

    /// What a claim over this system must state.
    fn rules(&self) -> SystemRules;

    /// The candidate controls for the obligation in `scope`, in the order they are tried.
    /// At most `scope.max_candidates` are used. An empty list is `HW06` (no control).
    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>>;

    /// The second engine of the replay, if the system has one. Without it a model is
    /// replayed on the system's own graph (still on the concrete side of the machine and
    /// the predicates, and checked against the AIG edges).
    fn replay(&self) -> Option<&dyn Replay> {
        None
    }

    /// The DRAT text of the `refine` obligation's UNSAT answer (its main solve, no other),
    /// on its way from the solver to the checkers. Every system in use leaves it alone. A test's system alters it, to see end
    /// to end that an altered certificate is refused (`HW04`).
    ///
    /// ```text
    ///   solver --DRAT--> certificate_in_transit --> drat-check, lrat-check (same CNF)
    /// ```
    ///
    /// It cannot make a false claim pass: the checkers still hold the text against the CNF,
    /// so whatever they accept refutes that CNF.
    fn certificate_in_transit(&self, _drat: &mut String) {}

    /// For a system built from a document of machines: what its rows say about it, and the
    /// sign that its `refine` row carries the labels of VER04y 7.5. A netlist has none.
    fn description(&self) -> Option<SystemDescription> {
        None
    }
}

// ----------------------------------------------------------- netlist system --

/// The existing path: a `FlatNetlist`, its cut AIG, the mutation catalogue of VER18 7.1 as
/// the controls and `hnl_flat::Machine` as the second engine.
pub struct NetlistSystem<'n> {
    net: Cow<'n, FlatNetlist>,
    cut: CutAig,
    transition: Transition,
    /// `None` for a control's sabotaged copy: it is never the subject of a row.
    id: Option<SystemIdentity>,
}

impl<'n> NetlistSystem<'n> {
    /// Wrap `net`. The checks and their order are those of the netlist-bound driver: the
    /// value must write as HNLF (`HW01`), then import as a cut AIG (`HW01`).
    pub fn new(net: &'n FlatNetlist) -> Result<NetlistSystem<'n>, Failure> {
        let hnlf = hnl_flat::write(net).map_err(|e| {
            Failure::finding(
                Code::Hw01,
                format!(
                    "the netlist is not a valid HNLF value: {}",
                    crate::error::echo(&e.to_string())
                ),
            )
        })?;
        let netlist_id = hnl_flat::identity(&hnlf);
        let cut = import(net).map_err(|e| {
            Failure::finding(
                Code::Hw01,
                format!(
                    "the netlist cannot be imported: {}",
                    crate::error::echo(&e.to_string())
                ),
            )
        })?;
        let transition = Transition::of_cut(&cut)?;
        Ok(NetlistSystem {
            net: Cow::Borrowed(net),
            cut,
            transition,
            id: Some(SystemIdentity {
                netlist: netlist_id.clone(),
                module: net.top.clone(),
                module_sha: netlist_id,
            }),
        })
    }

    /// The netlist.
    pub fn netlist(&self) -> &FlatNetlist {
        &self.net
    }
}

/// The netlist and cut of candidate `index`: a valid netlist with the interface of the claim's
/// own (`expect`). The catalogue is made from this very netlist, so a candidate that is not
/// such an edit is a fault of the engine, not of the claim: it is refused (`Internal`), never
/// skipped (a skipped candidate would shorten the list the control is looked for in).
pub(crate) fn candidate(
    index: usize,
    m: &Mutation,
    net: &FlatNetlist,
    expect: &CutAig,
) -> Result<(FlatNetlist, CutAig), Failure> {
    let edited = apply(net, m).and_then(|n| import(&n).ok().map(|c| (n, c)));
    let Some((mutant_net, mutant)) = edited else {
        return Err(Failure::Internal(format!(
            "candidate {index} ({}) is not a valid edit of the netlist",
            m.id()
        )));
    };
    if (mutant.i.len() != expect.i.len()) | (mutant.s.len() != expect.s.len()) {
        return Err(Failure::Internal(format!(
            "candidate {index} ({}) changed the interface",
            m.id()
        )));
    }
    Ok((mutant_net, mutant))
}

/// A candidate as the evidence prints it.
pub(crate) fn describe(m: &Mutation) -> String {
    format!("{} {:?}", m.id(), m)
}

impl NetlistSystem<'_> {
    /// The candidate mutations of VER18 7 for an obligation, in the order they are tried.
    ///
    /// `refine` restricts the candidates to the cone of `Bad`: the flops' next-state logic and
    /// the observed output ports (an output nobody compares cannot be what the obligation
    /// notices), in the plain catalogue order. The second form starts from the reset image and
    /// so reserves slots for flop edits and the whole reset network (rule 2), like `reset`
    /// and `base`. The list is made before the first solve, so the total work can be refused
    /// before any of it is done.
    fn candidates(&self, scope: &ControlScope<'_>) -> Vec<Mutation> {
        let net: &FlatNetlist = &self.net;
        match scope.form {
            Form::Refine => {
                let seen: Vec<u32> = net
                    .outputs
                    .iter()
                    .filter(|p| scope.observed.contains(&p.name))
                    .flat_map(|p| p.bits.iter().copied())
                    .collect();
                // The flops whose next state `Bad` reads: every flop but the don't-care ones
                // (`abs`, Boundary and Inv read none of those, VER18 5.3; the output ports
                // read them through `Q`, which the cone picks up). With K > 1 the state of
                // clock 1 is the next state of clock 0, so a flop the cone reaches through
                // `Q` has its next-state logic in `Bad` too: the choice grows until it is
                // closed. A superset is harmless (a wasted solve); a subset would only make
                // the control harder to find, never the proof weaker.
                let mut chosen: Vec<bool> = scope.dont_care.iter().map(|d| !d).collect();
                let (mut cells, mut flops) = cone_of_flops_and(net, &chosen, &seen);
                // (Each round adds at least one flop, so the rounds are bounded by their
                // number.)
                let rounds = if scope.k > 1 { net.flops.len() } else { 0 };
                for _ in 0..rounds {
                    let grown: Vec<bool> =
                        chosen.iter().zip(&flops).map(|(c, f)| *c | *f).collect();
                    if grown == chosen {
                        break;
                    }
                    chosen = grown;
                    (cells, flops) = cone_of_flops_and(net, &chosen, &seen);
                }
                catalogue_in(net, &cells, &flops, scope.max_candidates)
            }
            Form::ResetSecondForm => {
                let all = vec![true; net.flops.len()];
                let (cells, flops) = cone_of_flops(net, &all);
                let network = reset_network_candidates(net, &flops);
                let single_budget = scope.max_candidates.saturating_sub(network.len());
                let mut v = catalogue_in_reserving(net, &cells, &flops, single_budget);
                v.extend(network);
                v.truncate(scope.max_candidates);
                v
            }
            // A netlist has no `init` row and no invariant rows of this driver: its starting
            // point is `Rst`, and `induct` checks its invariant.
            Form::Init | Form::InvBase | Form::InvStep => Vec::new(),
        }
    }
}

impl TransitionSystem for NetlistSystem<'_> {
    fn transition(&self) -> &Transition {
        &self.transition
    }

    fn identity(&self) -> Result<SystemIdentity, Failure> {
        self.id.clone().ok_or_else(|| {
            Failure::Internal("a control's sabotaged copy has no identity".to_string())
        })
    }

    fn rules(&self) -> SystemRules {
        SystemRules {
            requires_reset: true,
        }
    }

    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>> {
        let (net, cut): (&FlatNetlist, &CutAig) = (&self.net, &self.cut);
        self.candidates(scope)
            .into_iter()
            .enumerate()
            .map(|(index, m)| Control {
                id: m.id().to_string(),
                description: describe(&m),
                reset_network: m == Mutation::ResetNetwork,
                make: Box::new(move || {
                    let (mutant_net, mutant) = candidate(index, &m, net, cut)?;
                    let transition = Transition::of_cut(&mutant)?;
                    Ok(Box::new(NetlistSystem {
                        net: Cow::Owned(mutant_net),
                        cut: mutant,
                        transition,
                        id: None,
                    }) as Box<dyn TransitionSystem>)
                }),
            })
            .collect()
    }

    fn replay(&self) -> Option<&dyn Replay> {
        Some(self)
    }
}

impl Replay for NetlistSystem<'_> {
    /// Both engines on every clock: the AIG evaluator and `hnl_flat::Machine`.
    fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure> {
        run_clocks_out(&self.net, &self.cut, s, is)
    }

    fn name(&self) -> &str {
        "hnl_flat::Machine, next states and outputs"
    }

    fn init(&self, _: &[bool]) -> Result<bool, Failure> {
        Err(Failure::Internal(
            "a netlist system has no initial-state predicate".to_string(),
        ))
    }
}
