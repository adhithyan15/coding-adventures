//! # The `refine` obligation and the second form of `reset` (VER18 5.3, 5.6, 6.1, 7.2)
//!
//! One `refine` claim is one obligation, one CNF, one row. Its miter unrolls `K` copies of the
//! cut transition, a fresh input vector per clock, and derives `Bad` from the transition edges
//! (VER18 6.2):
//!
//! ```text
//!   s_0 = s                      s_k = d(s_{k-1}, i_k)            o_k = o(s_{k-1}, i_k)
//!   a   = abs(s)                 wiring: the mapped state bits, field by field
//!
//!   constraints (unit clauses):  Boundary(s)  Inv(s)  Env(i_k)  NOT Rst(i_k)      k = 1..K
//!
//!   done_k      the SPECIFICATION's statement that the instruction is complete after k clocks
//!   mid_k       = NOT done_1 and ... and NOT done_k              (mid_0 = true)
//!   c = k       = done_k and mid_{k-1}                           c is decided on the spec side
//!   e           = ext_k(i_1..i_k) where c = k                    one mux over k
//!   step        = step_A(a, e)
//!
//!   (a)   Bad_a      = mid_K                                          not done within K clocks
//!   (b)   Bad_b[j]   = OR_k  c=k  and  NOT B_j(s_k)        per Boundary conjunct j
//!         Bad_b[j]   = OR_k  c=k  and  NOT P_j(s_k)        per Inv conjunct j
//!   (b')  Bad_b'     = OR_{k<K}  mid_k  and  Boundary(s_k)           mid state taken for a boundary
//!   (c)   Bad_c[f]   = OR_k  c=k  and  abs_f(s_k) /= step_f          per abs field f
//!   (d)   Bad_d[p]   = OR_k  mid_{k-1}  and  o_k[p] /= obs_k[p]      per observed port p
//!
//!   (e)   Bad_e      = NOT A.inv(abs(s))                  only if the machine has an invariant
//!
//!   Bad = OR of every conjunct's Bad
//! ```
//!
//! ## One driver, any `TransitionSystem` (VER04y 7.2, slice 6a)
//!
//! The driver reads the transition, the identity, the controls and the optional replay engine
//! from a [`TransitionSystem`](crate::system::TransitionSystem). What used to be written into
//! the driver is now a rule of the system (`SystemRules::requires_reset`):
//!
//! ```text
//!                       netlist system                    reset-free system (toy, Warrant)
//!   Rst                 required, NOT Rst(i_k) assumed    none (rst = FALSE inside)
//!   Boundary / Inv      >= 1 Boundary and >= 1 Inv        Boundary; no Inv in this slice
//!   rows                <id>  (refine, cites inv + reset) <id>/init, then <id>/refine (cites init)
//!   non-vacuity         as VER18 6.4                      plus one witness per clock (c = k)
//! ```
//!
//! The `init` row asks `Boundary(s)`, `A.init(abs(s))` and `A.inv(abs(s))` for every `s` with
//! `I.init(s)`. The AIG is built in the same node order for a netlist as before, so every
//! committed netlist receipt is byte for byte what it was; the extra (e) and `init` structure
//! adds no node to a system that does not have them.
//!
//! `step_A` is built **once**, on `e` selected by `done` (`e_1` if `done_1`, else `e_2` ...),
//! which is the same formula as `K` copies of `c = k and abs(s_k) /= step_A(a, e_k)` and `K`
//! times smaller.
//!
//! The second form of the reset claim (VER18 5.3) is one clock from any state with `Rst`:
//!
//! ```text
//!   constraints:  Env(i)  Rst(i)                (s free)
//!   Bad = OR_j NOT B_j(d)  or  OR_j NOT P_j(d)  or  NOT Init_A(abs(d))
//! ```
//!
//! ## Which predicates are assumed, and what they may read
//!
//! The unit clauses above are the whole list of assumptions: `Boundary(s)` and `Inv(s)`
//! (state bits only, and re-proved by (b) and by the second form), `Env(i_k)` and
//! `NOT Rst(i_k)` (input bits). Everything else the claimant writes (`done`, `ext`, `obs`,
//! `step_A`, `Init_A`) is on the compared side of `Bad`, and the class predicates only add
//! satisfiability witnesses. So the only way a claim can quietly drop ROM contents is through
//! `Env` or through `Rst` (whose *negation* is the assumption). For a claim that observes a
//! memory port, [`Rb::build`] refuses either if its cone holds a bit of a declared data input
//! (`HW10`), and refuses an `Rst` whose cone holds any bit that is not a declared **reset input**
//! (`Plan::input_class`), in both forms.
//!
//! ## Every predicate is called once per build
//!
//! As in `induct`: each predicate and each machine function is **called once** over the cut's
//! own variables; every other instance (a state predicate at clock `k`, `Env` at clock `k`) is a
//! structural copy made by [`Template::over`]. The structural digest in `iface` is of the
//! one call that is proved.
//!
//! ## Per-conjunct controls
//!
//! The conjuncts of the list above (a, one per Boundary conjunct, one per Inv conjunct, b', one
//! per abs field, one per observed port; for the second form, one per Boundary conjunct, Inv
//! conjunct and `Init_A`) each get a **flipped** control: the conjunct's violation clauses are
//! replaced by their holding counterparts, so the control is SAT exactly where the conjunct
//! holds and *is reached* (its guard `c = k`, `mid_{k-1}`, ... is true). The model must satisfy
//! the constraints, flip that conjunct, and leave the real obligation holding on the
//! unmutated netlist, on both engines. `conj-controls k/n` records how many were SAT. As the
//! engine documents for `invariant` (VER18 14.4), on an emitted row this is logic, not
//! independent evidence: it is a self-check that the builder reads each conjunct and that a
//! conjunct's guard is reachable. A conjunct that **cannot** be reached is `HW06`: for
//! example `(b')` on a netlist whose every instruction takes one clock, which says `K` is
//! larger than the machine needs.
//!
//! ## Two engines on every model
//!
//! A decoded model `(s, i_1..i_K)` is replayed on `CutAig::step64` **and**
//! `hnl_flat::Machine` (next states **and** outputs must agree) and the predicates and the
//! machine are run in the [`Concrete`] domain, which does not call the AIG builder. The
//! graph's own edges are evaluated with `Aig::eval`. Any disagreement is an internal error.

use crate::claim::{Claim, Constraint, Kind, SpecIo};
use crate::domain::{BvDomain, Concrete, Lanes, Symbolic};
use crate::error::{echo, Code, Counterexample, Failure};
use crate::eval::{broadcast, io_lanes, one_bit_lanes, port_map};
use crate::induct::{cone_inputs_within, eval_pred, instantiate_both, io_over, Point, Template};
use crate::labels::{
    label_warrant, CollapseReason, LABEL_INDUCTION_SYSTEM, LABEL_INIT_SYSTEM, LABEL_REFINE_NO_OBS,
    LABEL_REFINE_OBS, LABEL_REFINE_SYSTEM, LABEL_REFINE_WRAPPED, LABEL_SAT_DRAT,
};
use crate::limits::Limits;
use crate::miter::{
    cone_digest, ensure_same_domain, extends, groups_digest, nodes_are_ordered, predicate_edge,
    set_digest, Encoded,
};
use crate::prove::{check_checker_size, Report, RowEvidence, Uncommitted};
use crate::receipt::{id_token, Collapsed, ControlKind, Method, Row, RowKind, RowVerdict};
use crate::refine::{AbsMap, FieldDef, MachineObj, Named, PortClass, Refinement};
use crate::solve::{
    judge, model_satisfies, propagation_refutes, solve_cnf, Evidence, Judged, Verdict,
};
use crate::system::{
    ClockRun, Control, ControlScope, CutShape, Form, NetlistSystem, SystemDescription,
    SystemIdentity, Transition, TransitionSystem,
};
use bit_blaster::aig::{Aig, Edge, Node};
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf};
use coding_adventures_sha256::sha256_hex;
use std::collections::{HashMap, HashSet};

fn hw(code: Code, m: impl Into<String>) -> Failure {
    Failure::finding(code, m)
}

/// A machine function that answered `Err`: an internal error, never a finding about the
/// netlist (the machine is the claimant's code; its own failure says nothing about the design).
fn machine_failed(why: String) -> Failure {
    Failure::Internal(format!("the specification machine failed: {}", echo(&why)))
}

// ------------------------------------------------------------------- the plan --

/// One observed output port of the netlist.
#[derive(Clone, Debug)]
pub(crate) struct ObsPort {
    pub name: String,
    /// Offset of the port's first bit in the flat output vector (`cut.o`).
    pub off: usize,
    pub width: usize,
    pub memory: bool,
}

/// What the claim's structural checks learned about the netlist: the resolved abstraction map
/// (per machine field, in machine order: the state bit of each field bit), the observed ports
/// in declaration order, the data inputs and the classes.
pub(crate) struct Plan {
    pub k: usize,
    pub fields: Vec<(FieldDef, Vec<usize>)>,
    /// State bits declared don't-care (`D`).
    pub dont_care: Vec<bool>,
    pub obs: Vec<ObsPort>,
    pub cases: Vec<String>,
    /// The **input guard** (VER18 5.6, "no assumed predicate narrows an input"): for a claim
    /// that observes a memory port, the class and the port name of every primary-input bit,
    /// indexed by bit. `Rst` may read reset bits only and `Env` no data bit (`Rb::build`).
    /// Empty for a claim that observes no memory port: its row says "correct given supplied
    /// bytes", is never a basis for ISA equivalence, and may assume what it likes.
    pub input_class: Vec<(InClass, String)>,
    /// The machine has an invariant of its own (`A.inv`, VER04y 6.1 (e)).
    pub spec_inv: bool,
    /// The system has an asynchronous reset pin (`SystemRules::requires_reset`): the claim
    /// states `Rst` and the obligations assume `NOT Rst`.
    pub requires_reset: bool,
}

/// How a claim classified the port of one primary-input bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InClass {
    /// `data_input`: the cut memory's data.
    Data,
    /// `control_input`: neither memory data nor reset.
    Control,
    /// `reset_input`: a pin `Rst` may read.
    Reset,
    /// Not declared. Only the second form can see this (it validates no port); the refine
    /// claim refuses an unclassified port outright.
    Unclassified,
}

impl InClass {
    fn word(self) -> &'static str {
        match self {
            InClass::Data => "data",
            InClass::Control => "control",
            InClass::Reset => "reset",
            InClass::Unclassified => "unclassified",
        }
    }
}

/// The class and port name of every primary-input bit, by the claim's declarations. Lenient
/// (a declared name the netlist lacks is skipped; data wins over reset, reset over control):
/// the refine claim validates the declarations strictly before it calls this, and the second
/// form, which has no ports to validate, only needs the guard. The caller has bounded the
/// three lists by the number of input ports.
fn classify_inputs(
    rf: &Refinement<'_>,
    cut: &Transition,
) -> Result<Vec<(InClass, String)>, Failure> {
    let map_idx = port_map(cut)?;
    let mut out = vec![(InClass::Unclassified, String::new()); cut.i().len()];
    for (pi, p) in cut.input_ports().iter().enumerate() {
        let class = if rf.data_inputs.contains(&p.name) {
            InClass::Data
        } else if rf.reset_inputs.contains(&p.name) {
            InClass::Reset
        } else if rf.control_inputs.contains(&p.name) {
            InClass::Control
        } else {
            InClass::Unclassified
        };
        for k in map_idx[pi].iter().flatten() {
            if let Some(slot) = out.get_mut(*k) {
                *slot = (class, p.name.clone());
            }
        }
    }
    Ok(out)
}

/// The first few indices of `bits` for a message (at most 8).
fn few(bits: &[usize]) -> String {
    let mut t: Vec<String> = bits.iter().take(8).map(|b| b.to_string()).collect();
    if bits.len() > 8 {
        t.push("...".to_string());
    }
    t.join(",")
}

/// The primary-input variables (indices into the AIG's input list) in the cone of `roots`.
/// Iterative; one visit per node.
fn reached_inputs(aig: &Aig, roots: &[Edge]) -> Vec<usize> {
    let mut seen = vec![false; aig.num_nodes()];
    let mut stack: Vec<usize> = roots.iter().map(|e| e.node()).collect();
    let mut vars = Vec::new();
    while let Some(n) = stack.pop() {
        if seen[n] {
            continue;
        }
        seen[n] = true;
        match aig.node(n) {
            Node::False => {}
            Node::Input(k) => vars.push(k),
            Node::And(a, b) => {
                stack.push(a.node());
                stack.push(b.node());
            }
        }
    }
    vars.sort_unstable();
    vars
}

/// The structural checks of VER18 5.6 that need no solver and no unrolled graph: completeness
/// and coverage of `abs`, the classification of the output ports, the netlist side of the
/// memory-port rule. `form` is [`Form::Refine`] for the full claim; the second form has no
/// ports and no `K` (it still resolves the guarded data bits, because it shares `Rst` and
/// `Env` with the refine claim) and the `init` form has no inputs at all.
///
/// `requires_reset` is the system's rule (`SystemRules`): a netlist claim states `Rst` and
/// names at least one `Boundary` and one `Inv` conjunct; a system with no reset pin states
/// no `Rst`, and its claim has no `Inv` conjunct in this slice (the rows that would
/// establish one, `inv/base` and `inv/step`, are not generated by this driver).
pub(crate) fn plan(
    rf: &Refinement<'_>,
    cut: &Transition,
    requires_reset: bool,
    limits: &Limits,
    form: Form,
) -> Result<Plan, Failure> {
    let full = form == Form::Refine;
    let n_s = cut.s().len();
    if rf.k == 0 {
        return Err(hw(
            Code::Hw10,
            "a refine claim needs a bound K of at least 1",
        ));
    }
    if rf.k > limits.max_refine_k {
        return Err(hw(
            Code::Hw01,
            format!("K = {} is over the limit {}", rf.k, limits.max_refine_k),
        ));
    }
    if n_s == 0 {
        return Err(hw(
            Code::Hw10,
            "a refine claim needs at least one flip-flop",
        ));
    }
    if n_s > limits.max_state_bits {
        return Err(hw(
            Code::Hw01,
            format!(
                "a refine claim covers {n_s} state bits, over the limit {}",
                limits.max_state_bits
            ),
        ));
    }
    // Input ports are bounded like output ports (`max_refine_ports`): every input of a
    // memory-observing claim must be declared, and each declaration is matched against the
    // netlist's ports, so the work of the classification is ports times declarations. Both
    // forms check it, before any list is scanned.
    if cut.input_ports().len() > limits.max_refine_ports {
        return Err(hw(
            Code::Hw01,
            format!(
                "the netlist has {} input ports, over the limit {}",
                cut.input_ports().len(),
                limits.max_refine_ports
            ),
        ));
    }
    // The netlist's own graph is bounded before anything copies it (the unrolling and the
    // `Symbolic` domain clone it).
    if cut.aig().num_ands() > limits.max_refine_ands {
        return Err(hw(
            Code::Hw01,
            format!(
                "the netlist has {} AND nodes, over the budget {}",
                cut.aig().num_ands(),
                limits.max_refine_ands
            ),
        ));
    }
    let Some(map) = &rf.abs else {
        return Err(hw(
            Code::Hw10,
            "the refinement has no abstraction map (abs)",
        ));
    };
    if requires_reset && rf.rst.is_none() {
        return Err(hw(
            Code::Hw10,
            "the refinement has no reset predicate Rst (VER18 5.3)",
        ));
    }
    if !requires_reset && rf.rst.is_some() {
        return Err(hw(
            Code::Hw10,
            "the system has no reset pin: its claim states no Rst (its starting point is the system's own init, VER04y 6.1)",
        ));
    }
    if !requires_reset && rf.env.is_some() {
        return Err(hw(
            Code::Hw10,
            "the premises of a system with no reset pin are Boundary(s) and Inv(s) only (VER04y 6.1): its claim states no Env",
        ));
    }
    if let Some(env) = &rf.env {
        id_token("the Env id", &env.id)?;
    }
    for (what, list) in [("Boundary", &rf.boundary), ("Inv", &rf.invs)] {
        if list.is_empty() && requires_reset {
            return Err(hw(
                Code::Hw10,
                format!("the refinement has no {what} conjunct: it needs at least one"),
            ));
        }
        if list.len() > limits.max_conjuncts {
            return Err(hw(
                Code::Hw01,
                format!(
                    "{} {what} conjuncts, over the limit {}",
                    list.len(),
                    limits.max_conjuncts
                ),
            ));
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for n in &rf.boundary {
        // `id_token` leaves out ':', '+', ',' and '=', the separators of the `bonly` part of the
        // `iface` field (`name:digest+name:digest`), so a name cannot forge the field.
        id_token("a Boundary conjunct name", &n.name)?;
        if !seen.insert(n.name.as_str()) {
            return Err(hw(Code::Hw10, "two Boundary conjuncts have the same name"));
        }
    }

    // The machine's fields.
    let defs = rf.machine.fields();
    if defs.is_empty() || defs.len() > n_s {
        return Err(hw(
            Code::Hw10,
            format!(
                "the specification machine has {} fields; it needs between 1 and the {n_s} state bits",
                defs.len()
            ),
        ));
    }
    let mut names: HashSet<&str> = HashSet::new();
    for f in &defs {
        id_token("a specification field name", &f.name)?;
        if f.width == 0 {
            return Err(hw(Code::Hw10, "a specification field is 0 bits wide"));
        }
        if !names.insert(f.name.as_str()) {
            return Err(hw(
                Code::Hw10,
                "two specification fields have the same name",
            ));
        }
    }

    // Coverage of A: every field mapped exactly once, widths matching. The map is the
    // claimant's text: it is bounded by the state width before it is scanned.
    if map.fields.len() > n_s {
        return Err(hw(
            Code::Hw10,
            format!(
                "the map names {} fields, the netlist has only {n_s} state bits",
                map.fields.len()
            ),
        ));
    }
    let mut count: HashMap<&str, usize> = HashMap::new();
    for (n, _) in &map.fields {
        let c = count.entry(n.as_str()).or_insert(0);
        *c += 1;
        if *c == 2 {
            return Err(hw(
                Code::Hw10,
                format!(
                    "specification field {} is mapped twice: every field must be mapped from exactly one set of state bits",
                    echo(n)
                ),
            ));
        }
    }
    if map.fields.len() > defs.len() {
        return Err(hw(
            Code::Hw10,
            format!(
                "the map names {} fields, the machine has {}",
                map.fields.len(),
                defs.len()
            ),
        ));
    }
    let mut fields: Vec<(FieldDef, Vec<usize>)> = Vec::with_capacity(defs.len());
    for def in &defs {
        let Some((_, bits)) = map.fields.iter().find(|(n, _)| *n == def.name) else {
            return Err(hw(
                Code::Hw10,
                format!(
                    "specification field {} is not mapped: coverage of A needs every field",
                    echo(&def.name)
                ),
            ));
        };
        if bits.len() != def.width {
            return Err(hw(
                Code::Hw10,
                format!(
                    "specification field {} is {} bits wide, its map has {} state bits",
                    echo(&def.name),
                    def.width,
                    bits.len()
                ),
            ));
        }
        if def.width > n_s {
            // (Checked before the map's bits are listed: a range is as long as it says.)
            return Err(hw(
                Code::Hw10,
                format!(
                    "specification field {} is wider than the netlist's {n_s} state bits",
                    echo(&def.name)
                ),
            ));
        }
        fields.push((def.clone(), bits.expand()));
    }
    // (A name the machine does not have cannot get here: the map is not longer than the
    // machine's list, no name is mapped twice, and every field of the machine was found.)

    // Completeness: every state bit has exactly one role.
    let mut role: Vec<Option<&'static str>> = vec![None; n_s];
    let mut claim_bit = |b: usize, r: &'static str| -> Result<(), Failure> {
        let Some(slot) = role.get_mut(b) else {
            return Err(hw(
                Code::Hw10,
                format!("state bit {b} is out of range: the netlist has {n_s} state bits"),
            ));
        };
        match *slot {
            None => {
                *slot = Some(r);
                Ok(())
            }
            Some(prev) => Err(hw(
                Code::Hw10,
                match (prev, r) {
                    ("dont-care", "mapped") | ("mapped", "dont-care") => format!(
                        "state bit {b} is a don't-care bit but abs reads it: a D bit may not be in the cone of abs (VER18 5.3)"
                    ),
                    ("mapped", "mapped") => format!(
                        "state bit {b} feeds two specification field bits: every state bit has exactly one role"
                    ),
                    _ => format!(
                        "state bit {b} has two roles ({prev} and {r}): every state bit is mapped, control or don't-care, exactly one"
                    ),
                },
            )),
        }
    };
    // Order of the checks is the order of the messages a reader wants: a D bit that abs
    // reads is reported as that, not as a double role. (Each list is bounded by the number of
    // state bits: the first repeat is a double role and stops the scan.)
    for b in &map.dont_care {
        claim_bit(*b, "dont-care")?;
    }
    for (_, bits) in &fields {
        for b in bits {
            claim_bit(*b, "mapped")?;
        }
    }
    for b in &map.control {
        claim_bit(*b, "control")?;
    }
    let missing: Vec<usize> = role
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_none())
        .map(|(b, _)| b)
        .collect();
    if !missing.is_empty() {
        return Err(hw(
            Code::Hw10,
            format!(
                "state bits {} are in no role: every flip-flop must be mapped, control or don't-care (a dropped state element)",
                few(&missing)
            ),
        ));
    }
    let dont_care: Vec<bool> = role.iter().map(|r| *r == Some("dont-care")).collect();

    // Output ports and data inputs.
    let mut obs: Vec<ObsPort> = Vec::new();
    let mut input_class: Vec<(InClass, String)> = Vec::new();
    if full {
        if cut.output_ports().len() > limits.max_refine_ports {
            return Err(hw(
                Code::Hw01,
                format!(
                    "the netlist has {} output ports, over the limit {}",
                    cut.output_ports().len(),
                    limits.max_refine_ports
                ),
            ));
        }
        if rf.ports.len() > cut.output_ports().len() {
            return Err(hw(
                Code::Hw10,
                "more output port declarations than the netlist has output ports (a port declared twice?)",
            ));
        }
        let mut offsets: HashMap<&str, (usize, usize)> = HashMap::new();
        let mut off = 0usize;
        for p in cut.output_ports() {
            offsets
                .entry(p.name.as_str())
                .or_insert((off, p.bits.width()));
            off += p.bits.width();
        }
        let mut classified: HashSet<&str> = HashSet::new();
        for (name, class) in &rf.ports {
            let Some(&(off, width)) = offsets.get(name.as_str()) else {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "output port {} is declared but the netlist has no such output",
                        echo(name)
                    ),
                ));
            };
            id_token("an output port name", name)?;
            if !classified.insert(name.as_str()) {
                return Err(hw(
                    Code::Hw10,
                    format!("output port {} is classified twice", echo(name)),
                ));
            }
            if !requires_reset && *class == PortClass::Ignored {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "output port {} is ignored: (d) is mandatory for every output of a system with no reset pin (VER04y 6.1)",
                        echo(name)
                    ),
                ));
            }
            if *class != PortClass::Ignored {
                obs.push(ObsPort {
                    name: name.clone(),
                    off,
                    width,
                    memory: *class == PortClass::Memory,
                });
            }
        }
        if let Some(p) = cut
            .output_ports()
            .iter()
            .find(|p| !classified.contains(p.name.as_str()))
        {
            return Err(hw(
                Code::Hw10,
                format!(
                    "output port {} is not classified: declare it observe_memory, observe or ignore_output (a port nobody mentioned would be silently unobserved)",
                    echo(&p.name)
                ),
            ));
        }
        if obs.len() > limits.max_obs_ports {
            return Err(hw(
                Code::Hw01,
                format!(
                    "{} observed ports, over the limit {}",
                    obs.len(),
                    limits.max_obs_ports
                ),
            ));
        }
        // Data inputs.
        if rf.data_inputs.len() > cut.input_ports().len() {
            return Err(hw(
                Code::Hw10,
                "more data input declarations than the netlist has input ports",
            ));
        }
        // Control inputs are bounded the same way, and the two lists together may not exceed
        // the number of ports: every port is declared at most once, so a longer list repeats
        // or invents a name, and the scans below are bounded by the netlist, not the claimant.
        if rf.control_inputs.len() > cut.input_ports().len()
            || rf.reset_inputs.len() > cut.input_ports().len()
            || rf.data_inputs.len() + rf.control_inputs.len() + rf.reset_inputs.len()
                > cut.input_ports().len()
        {
            return Err(hw(
                Code::Hw10,
                "more control input declarations than the netlist has input ports (a port declared twice, or in two classes?)",
            ));
        }
        let map_idx = port_map(cut)?;
        let mut data_idx: HashSet<usize> = HashSet::new();
        let mut data_names: HashSet<&str> = HashSet::new();
        for name in &rf.data_inputs {
            let Some(pi) = cut.input_ports().iter().position(|p| p.name == *name) else {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "data input {} is declared but the netlist has no such input",
                        echo(name)
                    ),
                ));
            };
            id_token("a data input name", name)?;
            // By name as well as by bit: a port with no primary-input bit (the clock pin)
            // has no bit to collide on.
            if !data_names.insert(name.as_str()) {
                return Err(hw(
                    Code::Hw10,
                    format!("data input {} is declared twice", echo(name)),
                ));
            }
            for k in map_idx[pi].iter().flatten() {
                if !data_idx.insert(*k) {
                    return Err(hw(
                        Code::Hw10,
                        format!("data input {} is declared twice", echo(name)),
                    ));
                }
            }
        }
        // Control inputs: the other half of the classification (VER18 5.6). A declared name
        // must exist, be declared once, and not also be a data input.
        let mut control_names: HashSet<&str> = HashSet::new();
        for name in &rf.control_inputs {
            if !cut.input_ports().iter().any(|p| p.name == *name) {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "control input {} is declared but the netlist has no such input",
                        echo(name)
                    ),
                ));
            }
            id_token("a control input name", name)?;
            if data_names.contains(name.as_str()) {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "input port {} is declared both a data input and a control input",
                        echo(name)
                    ),
                ));
            }
            if !control_names.insert(name.as_str()) {
                return Err(hw(
                    Code::Hw10,
                    format!("control input {} is declared twice", echo(name)),
                ));
            }
        }
        // Reset inputs: the third class (VER18 5.6). The pins `Rst` may read. Same rules: the
        // name exists, is declared once, and is in no other class.
        let mut reset_names: HashSet<&str> = HashSet::new();
        for name in &rf.reset_inputs {
            if !cut.input_ports().iter().any(|p| p.name == *name) {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "reset input {} is declared but the netlist has no such input",
                        echo(name)
                    ),
                ));
            }
            id_token("a reset input name", name)?;
            if data_names.contains(name.as_str()) || control_names.contains(name.as_str()) {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "input port {} is declared a reset input and also a data or control input",
                        echo(name)
                    ),
                ));
            }
            if !reset_names.insert(name.as_str()) {
                return Err(hw(
                    Code::Hw10,
                    format!("reset input {} is declared twice", echo(name)),
                ));
            }
        }
        let has_memory = obs.iter().any(|p| p.memory);
        // A claim that observes a memory port must classify EVERY input port, as every output
        // port is classified. The memory-port rule below is checked against the declared data
        // inputs only; were an input left unclassified, a claim could declare a spare pin the
        // data input and let the real ROM byte pass as an unnamed input (the row would say
        // `data=spare`, and an `Env` could pin the real byte to 0). A port with no
        // primary-input bit (the clock pin: it reads 0 in every `SpecIo`) carries no value
        // and is exempt. A claim that observes no memory port is not required to classify
        // (its row is never an ISA-equivalence basis), but what it does declare is checked
        // above, so a typo is still refused.
        if has_memory {
            for (pi, p) in cut.input_ports().iter().enumerate() {
                if map_idx[pi].iter().all(Option::is_none) {
                    continue;
                }
                if !data_names.contains(p.name.as_str())
                    && !control_names.contains(p.name.as_str())
                    && !reset_names.contains(p.name.as_str())
                {
                    return Err(hw(
                        Code::Hw10,
                        format!(
                            "input port {} is not classified: declare it data_input (the cut memory's data), reset_input (a pin Rst reads) or control_input (anything else), because the memory-port rule is checked against the declared data inputs only (VER18 5.6)",
                            echo(&p.name)
                        ),
                    ));
                }
            }
        }
        // A reset input of a memory-observing claim is ONE bit. Classes are given per port,
        // and the row lists reset ports by name: were `rst` two bits wide, `Rst = rst[0] |
        // rst[1]` would pass the guard and the row would still say `reset=rst`, while the
        // refinement never saw `rst[1] = 1` (a TEST-like pin hidden in the reset port). One
        // bit per named reset pin keeps "the consumer named the reset pin" meaning exactly
        // one input bit whose value the refinement may leave out.
        if has_memory {
            for name in &rf.reset_inputs {
                let Some(pi) = cut.input_ports().iter().position(|p| p.name == *name) else {
                    continue; // refused above
                };
                let bits = map_idx[pi].iter().flatten().count();
                if bits > 1 {
                    return Err(hw(
                        Code::Hw10,
                        format!(
                            "reset input {} is {bits} bits wide: in a claim that observes a memory port a reset input is one bit, so that naming it names exactly the input the refinement may leave out (VER18 5.6)",
                            echo(name)
                        ),
                    ));
                }
            }
        }
        if has_memory && data_idx.is_empty() {
            return Err(hw(
                Code::Hw10,
                "the claim observes a memory port but declares no data input: the netlist-side rule (the cone of a memory port contains no data input of its clock, VER18 5.6) cannot be checked",
            ));
        }
        // The netlist side: the cone of each memory port contains no data input.
        for p in obs.iter().filter(|p| p.memory) {
            let roots: Vec<Edge> = (p.off..p.off + p.width)
                .filter_map(|b| cut.o().get(b).copied())
                .collect();
            let reached = reached_inputs(cut.aig(), &roots);
            if let Some(v) = reached.iter().find(|v| data_idx.contains(v)) {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "the cone of memory port {} contains the data input bit {v} of its own clock: the free-input cut would hide a combinational loop through the memory (VER18 5.6)",
                        echo(&p.name)
                    ),
                ));
            }
        }
        // The guard on `Env` and `Rst` (checked in `Rb::build`, where their cones exist) is
        // for claims that observe a memory port only.
        if has_memory {
            input_class = classify_inputs(rf, cut)?;
        }
    } else if form == Form::ResetSecondForm && rf.observes_memory() {
        // The second form shares the `Refinement` with the refine claim that cites it (VER18
        // 5.3, "the same edges"), so its `Rst` and `Env` are the very predicates the refine
        // obligation assumes, and the same guard applies: the input classes are resolved here
        // as well. Leniently: this form has no ports of its own to validate, so a name the
        // netlist does not have is skipped (the refine claim, which is the only thing that
        // makes a second-form row worth citing, refuses it with `HW10`). The lists are
        // bounded by the netlist before they are scanned, like every other claimant list.
        let n = cut.input_ports().len();
        if rf.data_inputs.len() > n || rf.control_inputs.len() > n || rf.reset_inputs.len() > n {
            return Err(hw(
                Code::Hw10,
                "more input declarations than the netlist has input ports",
            ));
        }
        input_class = classify_inputs(rf, cut)?;
    }
    let cases = rf.machine.cases();
    if cases.len() > limits.max_cases {
        return Err(hw(
            Code::Hw01,
            format!(
                "{} specification classes, over the limit {}",
                cases.len(),
                limits.max_cases
            ),
        ));
    }
    for c in &cases {
        id_token("a specification class name", c)?;
    }
    Ok(Plan {
        k: rf.k as usize,
        fields,
        dont_care,
        obs,
        cases,
        input_class,
        spec_inv: rf.machine.has_inv(),
        requires_reset,
    })
}

// ------------------------------------------------------------------ conjuncts --

/// One compared conjunct (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Conj {
    /// (a)
    Done,
    /// (b) for Boundary conjunct `j`, and the second form's `Boundary_j(d)`.
    Boundary(usize),
    /// (b) for Inv conjunct `j`, and the second form's `Inv_j(d)`.
    Inv(usize),
    /// (b')
    Mid,
    /// (c) for abs field `f`.
    Field(usize),
    /// (d) for observed port `p`.
    Port(usize),
    /// The second form's `Init_A(abs(d))`, and the `init` row's `A.init(abs(s))`.
    Init,
    /// (e) `A.inv(abs(s))`, the specification's own invariant (VER04y 6.1), in a `refine`
    /// obligation and in the `init` row. Only a machine that has an `inv` has it.
    SpecInv,
}

fn conj_list(form: Form, plan: &Plan, nb: usize, ni: usize) -> Vec<Conj> {
    // The invariant's own two rows compare its conjuncts and nothing else.
    if matches!(form, Form::InvBase | Form::InvStep) {
        return (0..ni).map(Conj::Inv).collect();
    }
    let mut v = Vec::new();
    if form == Form::Refine {
        v.push(Conj::Done);
    }
    v.extend((0..nb).map(Conj::Boundary));
    // The `init` row asks nothing of `Inv`: the invariant's own base row does (VER04y 7.1).
    if form != Form::Init {
        v.extend((0..ni).map(Conj::Inv));
    }
    match form {
        Form::Refine => {
            if plan.k > 1 {
                v.push(Conj::Mid);
            }
            v.extend((0..plan.fields.len()).map(Conj::Field));
            v.extend((0..plan.obs.len()).map(Conj::Port));
            if plan.spec_inv {
                v.push(Conj::SpecInv);
            }
        }
        Form::ResetSecondForm => v.push(Conj::Init),
        Form::Init => {
            v.push(Conj::Init);
            if plan.spec_inv {
                v.push(Conj::SpecInv);
            }
        }
        // Returned above.
        Form::InvBase | Form::InvStep => {}
    }
    v
}

/// A conjunct's name for a message or a counterexample. The names come from the claim and the
/// netlist; the whole text goes through [`echo`], so a hostile port or field name (a newline,
/// escape codes, a forbidden word, ten thousand characters) never reaches a finding as it is.
fn conj_name(rf: &Refinement<'_>, plan: &Plan, form: Form, c: Conj) -> String {
    echo(&conj_name_raw(rf, plan, form, c))
}

fn conj_name_raw(rf: &Refinement<'_>, plan: &Plan, form: Form, c: Conj) -> String {
    if form == Form::Init {
        return match c {
            Conj::Boundary(j) => format!(
                "init: Boundary conjunct {} holds at every initial state",
                rf.boundary.get(j).map_or("?", |n| n.name.as_str())
            ),
            Conj::Init => "init: A.init holds at every initial state".to_string(),
            Conj::SpecInv => "init: A.inv holds at every initial state".to_string(),
            _ => "init: a conjunct".to_string(),
        };
    }
    if let (Form::InvBase | Form::InvStep, Conj::Inv(j)) = (form, c) {
        return if form == Form::InvBase {
            format!("inv/base: Inv conjunct {j} holds at every initial state")
        } else {
            format!("inv/step: Inv conjunct {j} is kept by one clock")
        };
    }
    match c {
        Conj::Done => "(a) the instruction completes within K clocks".to_string(),
        Conj::Boundary(j) => format!(
            "(b) Boundary conjunct {} holds where the instruction ends",
            rf.boundary.get(j).map_or("?", |n| n.name.as_str())
        ),
        Conj::Inv(j) => format!("(b) Inv conjunct {j} holds where the instruction ends"),
        Conj::Mid => "(b') a mid state is not taken for a boundary".to_string(),
        Conj::Field(f) => format!(
            "(c) abs field {} commutes with step_A",
            plan.fields.get(f).map_or("?", |(d, _)| d.name.as_str())
        ),
        Conj::Port(p) => format!(
            "(d) observed port {}",
            plan.obs.get(p).map_or("?", |o| o.name.as_str())
        ),
        Conj::Init => "Init_A holds after the reset clock".to_string(),
        Conj::SpecInv => "(e) the specification's own invariant A.inv holds".to_string(),
    }
}

// ----------------------------------------------------------------------- frame --

/// Everything the formulas read, in one domain: built from edges (symbolic) or from a point
/// (concrete), consumed by one generic function, so the obligation is written **once**.
pub(crate) struct Frame<V> {
    pub k: usize,
    /// `[clock 0..=K][conjunct]`: `Boundary_j(s_clock)`, 1 bit. (The second form uses
    /// clock 1, the state after the reset clock.)
    pub bnd: Vec<Vec<V>>,
    pub inv: Vec<Vec<V>>,
    /// `done_k`, index `k - 1`.
    pub done: Vec<V>,
    /// `[clock 0..=K][field]`: `abs(s_clock)`.
    pub abs: Vec<Vec<V>>,
    /// `step_A(abs(s), e)` per field.
    pub step: Vec<V>,
    /// `[k - 1][port]`: the specification's observation at clock `k`.
    pub obs: Vec<Vec<V>>,
    /// `[k - 1][port]`: what the netlist drives at clock `k`.
    pub out: Vec<Vec<V>>,
    /// `Init_A(abs(d))` (second form), or `A.init(abs(s))` (the `init` row).
    pub init: Option<V>,
    /// `A.inv(abs(s))` at the premise state (obligation (e), and the `init` row).
    pub spec_inv: Option<V>,
}

fn or_all<D: BvDomain>(d: &mut D, xs: &[D::V]) -> D::V {
    let mut acc = d.constant(1, 0);
    for x in xs {
        acc = d.or(&acc, x);
    }
    acc
}

fn and_all<D: BvDomain>(d: &mut D, xs: &[D::V]) -> D::V {
    let mut acc = d.constant(1, 1);
    for x in xs {
        acc = d.and(&acc, x);
    }
    acc
}

/// The violation of a property `holds` (1 bit): its negation, or, in a flipped control, the
/// property itself.
fn viol<D: BvDomain>(d: &mut D, holds: &D::V, flipped: bool) -> D::V {
    if flipped {
        holds.clone()
    } else {
        d.not(holds)
    }
}

/// The value of a conjunct that is not there (a malformed list): violated in the obligation,
/// and never satisfied in a flipped control, so it fails closed both ways.
fn violated_unless<D: BvDomain>(d: &mut D, flipped: bool) -> D::V {
    d.constant(1, u128::from(!flipped))
}

/// `mid[k]` = `NOT done_1 and ... and NOT done_k` (`mid[0]` = true), and `ceq[k - 1]` =
/// `c = k` = `done_k and mid[k - 1]`.
struct Guards<V> {
    mid: Vec<V>,
    ceq: Vec<V>,
}

fn guards<D: BvDomain>(d: &mut D, done: &[D::V]) -> Guards<D::V> {
    let mut mid = vec![d.constant(1, 1)];
    let mut ceq = Vec::with_capacity(done.len());
    for (k, dk) in done.iter().enumerate() {
        ceq.push(d.and(dk, &mid[k]));
        let nd = d.not(dk);
        let next = d.and(&mid[k], &nd);
        mid.push(next);
    }
    Guards { mid, ceq }
}

/// The violation of conjunct `c` of a `refine` obligation (a 1-bit value), `flipped` as
/// described in the module documentation.
fn refine_conj_bad<D: BvDomain>(
    d: &mut D,
    f: &Frame<D::V>,
    g: &Guards<D::V>,
    c: Conj,
    flipped: bool,
) -> D::V {
    let mut terms: Vec<D::V> = Vec::new();
    match c {
        Conj::Done => {
            let m = g.mid[f.k].clone();
            return if flipped { d.not(&m) } else { m };
        }
        Conj::Boundary(j) | Conj::Inv(j) => {
            let table = if matches!(c, Conj::Boundary(_)) {
                &f.bnd
            } else {
                &f.inv
            };
            for (k, row) in table.iter().enumerate().take(f.k + 1).skip(1) {
                let v = viol(d, &row[j], flipped);
                terms.push(d.and(&g.ceq[k - 1], &v));
            }
        }
        Conj::Mid => {
            for k in 1..f.k {
                let b = and_all(d, &f.bnd[k]);
                let v = if flipped { d.not(&b) } else { b };
                terms.push(d.and(&g.mid[k], &v));
            }
        }
        Conj::Field(fi) => {
            for k in 1..=f.k {
                let holds = d.eq(&f.abs[k][fi], &f.step[fi]);
                let v = viol(d, &holds, flipped);
                terms.push(d.and(&g.ceq[k - 1], &v));
            }
        }
        Conj::Port(p) => {
            for k in 1..=f.k {
                let holds = d.eq(&f.out[k - 1][p], &f.obs[k - 1][p]);
                let v = viol(d, &holds, flipped);
                terms.push(d.and(&g.mid[k - 1], &v));
            }
        }
        // (e): the premise state `s` itself, with no guard: it is a conclusion about the
        // states the claim assumes, and holds or not whatever `c` is.
        Conj::SpecInv => match &f.spec_inv {
            Some(v) => return viol(d, &v.clone(), flipped),
            None => return violated_unless(d, flipped),
        },
        // Not a conjunct of a refine obligation: a malformed list fails closed.
        Conj::Init => return violated_unless(d, flipped),
    }
    or_all(d, &terms)
}

/// The violation of conjunct `c` of the second form (`at` = 1: the state after the reset
/// clock) or of the `init` row (`at` = 0: the initial state itself). In the second form
/// `Init_A` is the machine's own `init` after the reset clock; in the `init` row it is
/// `A.init` of the initial state, and (e) is `A.inv` of it.
fn state_conj_bad<D: BvDomain>(
    d: &mut D,
    f: &Frame<D::V>,
    at: usize,
    c: Conj,
    flipped: bool,
) -> D::V {
    match c {
        Conj::Boundary(j) => viol(d, &f.bnd[at][j].clone(), flipped),
        Conj::Inv(j) => viol(d, &f.inv[at][j].clone(), flipped),
        Conj::Init => match &f.init {
            Some(i) => viol(d, &i.clone(), flipped),
            None => violated_unless(d, flipped),
        },
        Conj::SpecInv => match &f.spec_inv {
            Some(i) => viol(d, &i.clone(), flipped),
            None => violated_unless(d, flipped),
        },
        // Not a conjunct of this obligation: a malformed list fails closed.
        _ => violated_unless(d, flipped),
    }
}

// ------------------------------------------------------------------ the build --

/// How the obligation is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RMode {
    /// The real obligation.
    Real,
    /// The real obligation with conjunct `j` (an index into the conjunct list) flipped: its
    /// violation clauses are replaced by their holding counterparts. Every other conjunct is
    /// still the real one, and on a netlist that passed the obligation none can be violated,
    /// so the model of a SAT control is a model of the flipped conjunct.
    Flip(usize),
    /// Conjunct `j` alone: used only to say WHICH part of a refuted obligation failed.
    Only(usize),
}

impl RMode {
    /// Whether the conjunct at position `i` of the list is the flipped one.
    fn flips(self, i: usize) -> bool {
        self == RMode::Flip(i)
    }

    /// The violations `Bad` is made of, out of the list of one per conjunct.
    fn picked(self, all: Vec<BitVec>) -> Vec<BitVec> {
        match self {
            RMode::Only(j) => all.into_iter().skip(j).take(1).collect(),
            RMode::Real | RMode::Flip(_) => all,
        }
    }
}

/// Structural digests of everything the claim's code built in one build. Two builds of the
/// same claim must agree (VER18 14.2 "predicate stability").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RDigests {
    boundary: Vec<String>,
    inv: Vec<String>,
    abs: String,
    rst: String,
    env: Option<String>,
    ext: String,
    done: String,
    obs: String,
    step: String,
    step_probe: String,
    init: String,
    cases: Vec<String>,
    spec_inv: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)] // every role is a satisfiability witness: the suffix is the point
enum Role {
    RstSat,
    NotRstSat,
    BoundarySat,
    InvSat,
    PremiseSat,
    CaseSat(usize),
    /// `c = k` is satisfiable under the premise (VER04y 7.4 (2)): clock count `k` (0-based)
    /// is selected by some input.
    ClockSat(usize),
    /// `I.init` is satisfiable (VER04y 7.4 (3)).
    InitSat,
}

impl Role {
    /// A short, token-safe name of the witness (the `start-set` row's field).
    fn name(self, cases: &[String]) -> String {
        match self {
            Role::RstSat => "rst".to_string(),
            Role::NotRstSat => "not-rst".to_string(),
            Role::BoundarySat => "boundary".to_string(),
            Role::InvSat => "inv".to_string(),
            Role::PremiseSat => "premise".to_string(),
            Role::CaseSat(j) => format!("case-{}", cases.get(j).map_or("?", String::as_str)),
            Role::ClockSat(k) => format!("clock-{}", k + 1),
            Role::InitSat => "init".to_string(),
        }
    }

    fn complaint(self, cases: &[String]) -> String {
        match self {
            Role::RstSat => "the reset predicate (with the environment) is unsatisfiable: no input asserts reset, so every claim under it would hold vacuously".to_string(),
            Role::NotRstSat => "the environment together with not Rst is unsatisfiable: reset is asserted on every input, so the refinement (which asserts not Rst at every clock) would hold vacuously".to_string(),
            Role::BoundarySat => "Boundary is unsatisfiable: there is no boundary state, so the refinement holds vacuously (is Boundary wired to a stuck flop?)".to_string(),
            Role::InvSat => "Inv is unsatisfiable: every state is excluded, so the refinement holds vacuously".to_string(),
            Role::PremiseSat => "Boundary, Inv and the environment (with not Rst) are jointly unsatisfiable: the refinement would hold vacuously".to_string(),
            Role::CaseSat(j) => format!(
                "the specification class {} is empty under Boundary, Inv and Env: a class that Inv or Env accidentally excludes would hold vacuously (VER18 6.4 (ii))",
                echo(cases.get(j).map_or("?", String::as_str))
            ),
            Role::ClockSat(k) => format!(
                "clock count {} is never selected: {} is unsatisfiable under Boundary, Inv and the environment, so K is larger than the machine needs and what is claimed for that clock holds vacuously (VER04y 7.4)",
                k + 1,
                if k == 0 {
                    "done_1".to_string()
                } else {
                    format!("done_{} and not done_1 .. not done_{k}", k + 1)
                },
            ),
            Role::InitSat => "I.init is unsatisfiable: the system has no initial state, so the init row would hold vacuously".to_string(),
        }
    }
}

/// The graph of one obligation.
pub(crate) struct Rb {
    aig: Aig,
    n_i: usize,
    n_s: usize,
    clocks: usize,
    constraints: Vec<Edge>,
    bad: Edge,
    digests: RDigests,
    /// The structural digest of the system's `I.init` (the `init` row only); a row field, not
    /// part of what a control must leave unchanged.
    sys_init: Option<String>,
    witnesses: Vec<(Role, Vec<Edge>)>,
    /// The clock-count witnesses of a **netlist** claim: reported by [`start_set`], never
    /// required (a netlist claim may name a bound larger than the machine needs).
    clock_report: Vec<(Role, Vec<Edge>)>,
}

/// What kind of variable an AIG input index is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Var {
    /// The primary inputs of clock `c` (1-based).
    Input(usize),
    /// State bit `b` (of the premise state `s`).
    State(usize),
}

fn var_of(idx: usize, n_i: usize, n_s: usize) -> Var {
    if idx < n_i {
        Var::Input(1)
    } else if idx < n_i + n_s {
        Var::State(idx - n_i)
    } else {
        Var::Input(2 + (idx - n_i - n_s) / n_i.max(1))
    }
}

/// `value` as one value of `width` bits from the state edges `bits`.
fn field_values(edges: &[Edge], fields: &[(FieldDef, Vec<usize>)]) -> Vec<BitVec> {
    fields
        .iter()
        .map(|(_, bits)| BitVec {
            bits: bits
                .iter()
                .map(|&b| edges.get(b).copied().unwrap_or(Edge::FALSE))
                .collect(),
        })
        .collect()
}

fn bit(e: Edge) -> BitVec {
    BitVec { bits: vec![e] }
}

fn one(v: &BitVec, what: &str) -> Result<Edge, Failure> {
    if v.width() == 1 {
        Ok(v.bits[0])
    } else {
        Err(hw(
            Code::Hw10,
            format!("{what} is {} bits wide, not 1", v.width()),
        ))
    }
}

/// A function of the specification may not misuse the domain: the one fault it may pass on is
/// the size budget (`HW01`).
fn domain_ok(sym: &Symbolic, id: u64) -> Result<(), Failure> {
    ensure_same_domain(sym, id)?;
    match sym.fault() {
        None => Ok(()),
        Some(crate::domain::DomainFault::TooLarge { .. }) => Err(hw(
            Code::Hw01,
            format!(
                "the obligation is over its size budget: {}",
                sym.fault().map(ToString::to_string).unwrap_or_default()
            ),
        )),
        Some(f) => Err(hw(
            Code::Hw10,
            format!("a function of the specification misused an operation: {f}"),
        )),
    }
}

impl Rb {
    /// Build the obligation of `rf` in `form` over the transition `cut`.
    pub(crate) fn build(
        rf: &Refinement<'_>,
        plan: &Plan,
        form: Form,
        cut: &Transition,
        mode: RMode,
        limits: &Limits,
    ) -> Result<Rb, Failure> {
        let refine = form == Form::Refine;
        let (n_i, n_s) = (cut.i().len(), cut.s().len());
        let clocks = if refine { plan.k } else { 1 };
        // (The netlist's own size was checked against this budget by `plan`, which every build
        // follows: the clone below is of a graph already known to fit.)
        let budget = limits.max_refine_ands;
        let mut sym = Symbolic::new(cut.aig().clone(), budget);
        let sym_id = sym.id();

        // The unrolling. The size is checked BEFORE each copy is added.
        let mut ins: Vec<Vec<Edge>> = vec![cut.i().to_vec()];
        let mut outs: Vec<Vec<Edge>> = vec![cut.o().to_vec()];
        let mut nexts: Vec<Vec<Edge>> = vec![cut.d().to_vec()];
        for t in 1..clocks {
            if sym.aig().num_ands().saturating_add(cut.aig().num_ands()) > budget {
                return Err(hw(
                    Code::Hw01,
                    format!("unrolling {clocks} clocks needs more than the budget of {budget} AND nodes"),
                ));
            }
            let fresh: Vec<Edge> = (0..n_i).map(|_| sym.aig_mut().input()).collect();
            let (o, d) = instantiate_both(sym.aig_mut(), cut, &fresh, &nexts[t - 1]);
            ins.push(fresh);
            outs.push(o);
            nexts.push(d);
        }

        // The predicates and the machine: each called ONCE, over clock 1 and the premise state.
        let io0 = io_over(cut, &ins[0], cut.s())?;
        let env0 = predicate_edge(
            &mut sym,
            sym_id,
            rf.env.as_ref().map(|c| &c.sym),
            &io0,
            "environment",
        )?;
        // A system with no reset pin has no `Rst` (`plan` refused one): the predicate that is
        // never true, so that the digest, the cone checks and the `iface` need no second shape.
        let rst0 = if plan.requires_reset {
            predicate_edge(
                &mut sym,
                sym_id,
                rf.rst.as_ref().map(|c| &c.sym),
                &io0,
                "reset",
            )?
            .ok_or_else(|| hw(Code::Hw01, "the obligation is over its size budget"))?
        } else {
            Edge::FALSE
        };
        let mut conj_edges = |list: &[Named<'_>], what: &str| -> Result<Vec<Edge>, Failure> {
            let mut v = Vec::with_capacity(list.len());
            for n in list {
                let e = predicate_edge(&mut sym, sym_id, Some(&n.c.sym), &io0, what)?
                    .ok_or_else(|| hw(Code::Hw01, "the obligation is over its size budget"))?;
                v.push(e);
            }
            Ok(v)
        };
        let bnd_s = conj_edges(&rf.boundary, "Boundary")?;
        let inv_s = conj_edges(&rf.invs, "Inv")?;

        let machine: &dyn MachineObj = rf.machine;
        let ins_io: Vec<SpecIo<BitVec>> = ins
            .iter()
            .map(|i| io_over(cut, i, &[]))
            .collect::<Result<_, _>>()?;
        let abs0 = field_values(cut.s(), &plan.fields);
        let field_widths: Vec<usize> = plan.fields.iter().map(|(d, _)| d.width).collect();
        let shape = |vals: &[BitVec], want: &[usize], what: &str| -> Result<(), Failure> {
            if vals.len() != want.len() || vals.iter().zip(want).any(|(v, w)| v.width() != *w) {
                return Err(hw(
                    Code::Hw10,
                    format!("{what} does not have the shape the claim declared (count and widths)"),
                ));
            }
            Ok(())
        };

        // Machine functions of the refine obligation.
        let mut ext_k: Vec<Vec<BitVec>> = Vec::new();
        let mut done_e: Vec<Edge> = Vec::new();
        let mut obs_k: Vec<Vec<BitVec>> = Vec::new();
        let mut step_v: Vec<BitVec> = Vec::new();
        let mut case_e: Vec<Edge> = Vec::new();
        // `step_A` on the clock-1 `ext` alone: the same function in both forms, so the digest
        // of the machine can be compared between a refine row and its second-form row.
        let step_probe: Vec<BitVec>;
        if refine {
            for k in 1..=clocks {
                ext_k.push(
                    machine
                        .ext_s(&mut sym, k, &ins_io)
                        .map_err(machine_failed)?,
                );
            }
            // The machine's functions run first and the domain is asked afterwards: a fault
            // (the size budget, a misused operation) leaves values of no particular shape, and
            // the fault, not the shape, is what the finding must say.
            let done_raw: Vec<BitVec> = (1..=clocks)
                .map(|k| machine.done_s(&mut sym, k, &abs0, &ins_io))
                .collect::<Result<_, _>>()
                .map_err(machine_failed)?;
            let obs_raw: Vec<Vec<BitVec>> = (1..=clocks)
                .map(|k| machine.obs_s(&mut sym, k, &abs0, &ins_io))
                .collect::<Result<_, _>>()
                .map_err(machine_failed)?;
            domain_ok(&sym, sym_id)?;
            for v in &done_raw {
                done_e.push(one(v, "done_k")?);
            }
            let port_widths: Vec<usize> = plan.obs.iter().map(|p| p.width).collect();
            for v in obs_raw {
                shape(&v, &port_widths, "obs_k")?;
                obs_k.push(v);
            }
            // `e` has one shape for every k.
            let widths: Vec<usize> = ext_k[0].iter().map(BitVec::width).collect();
            for e in &ext_k {
                shape(e, &widths, "ext")?;
            }
            // `e` selected by `done`: e_1 if done_1, else e_2 if done_2, ... else e_K.
            let mut e_sel = ext_k[clocks - 1].clone();
            for k in (0..clocks - 1).rev() {
                let c = bit(done_e[k]);
                for (j, slot) in e_sel.iter_mut().enumerate() {
                    *slot = sym.mux(&c, &ext_k[k][j], slot);
                }
            }
            step_v = machine
                .step_s(&mut sym, &abs0, &e_sel)
                .map_err(machine_failed)?;
            domain_ok(&sym, sym_id)?;
            shape(&step_v, &field_widths, "step_A")?;
            // With K = 1 the selected `e` is `ext_1` itself and the probe is the step.
            step_probe = if clocks == 1 {
                step_v.clone()
            } else {
                let v = machine
                    .step_s(&mut sym, &abs0, &ext_k[0])
                    .map_err(machine_failed)?;
                domain_ok(&sym, sym_id)?;
                shape(&v, &field_widths, "step_A at clock 1")?;
                v
            };
            for j in 0..plan.cases.len() {
                let v = machine
                    .case_s(&mut sym, j, &abs0, &ins_io)
                    .map_err(machine_failed)?;
                case_e.push(one(&v, "a class predicate")?);
            }
        } else {
            // The second form calls `ext` and `step_A` at clock 1 only, to digest the machine
            // the same way the refine claim does.
            let e1 = machine
                .ext_s(&mut sym, 1, &ins_io)
                .map_err(machine_failed)?;
            ext_k.push(e1);
            let v = machine
                .step_s(&mut sym, &abs0, &ext_k[0])
                .map_err(machine_failed)?;
            domain_ok(&sym, sym_id)?;
            shape(&v, &field_widths, "step_A at clock 1")?;
            step_probe = v;
        }
        // `Init_A`: called once, over the abstraction of the *state* variables, in both forms
        // (the refine row's `iface` carries its digest so that the second form that cites it
        // is about the same initial states). The instance at the reset clock's next state is
        // derived below by substitution, never a second call.
        let init_v = machine.init_s(&mut sym, &abs0).map_err(machine_failed)?;
        let init_e: Edge = one(&init_v, "Init_A")?;
        domain_ok(&sym, sym_id)?;
        // `A.inv`, if the machine has one: called once, over the abstraction of the state
        // variables (obligation (e) and the `init` row read it at the premise state).
        let spec_inv_e: Option<Edge> = if plan.spec_inv {
            let v = machine.inv_s(&mut sym, &abs0).map_err(machine_failed)?;
            domain_ok(&sym, sym_id)?;
            Some(one(&v, "A.inv")?)
        } else {
            None
        };
        // The system's own `I.init(s)`, for the `init` row (a predicate over the state
        // variables: `Transition` checked its cone).
        let sys_init_e: Option<Edge> = if matches!(form, Form::Init | Form::InvBase) {
            Some(cut.init_edge().ok_or_else(|| {
                hw(
                    Code::Hw10,
                    "the init row is stated over the system's initial-state predicate I.init, and this system has none",
                )
            })?)
        } else {
            None
        };

        // The claim's code has run, for the last time in this build; nothing it built is
        // trusted yet. The four checks of `Miter::build` and the transition builder, before
        // anything walks the graph:
        //
        //  1. it added no free variable (an extra input would be existentially quantified);
        //  2. the netlist's part of the graph is untouched (the cut's edges index into it);
        //  3. every node it added reads only nodes below itself;
        //  4. every edge it handed back names a node of this graph.
        //
        // Through the public `BvDomain` API none of these can fail (the domain only appends
        // AND nodes, and `domain_ok` has checked its identity); this is the builder's own
        // check of what it is about to trust, kept in step with the other builders.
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
        if !extends(sym.aig(), cut.aig()) {
            return Err(hw(
                Code::Hw10,
                "the claim replaced the netlist's part of the obligation's graph",
            ));
        }
        let nodes = sym.aig().num_nodes();
        let foreign = env0
            .iter()
            .chain([&rst0, &init_e])
            .chain(bnd_s.iter())
            .chain(inv_s.iter())
            .chain(done_e.iter())
            .chain(case_e.iter())
            .chain(spec_inv_e.iter())
            .chain(sys_init_e.iter())
            .chain(
                ext_k
                    .iter()
                    .flatten()
                    .chain(obs_k.iter().flatten())
                    .chain(step_v.iter())
                    .chain(step_probe.iter())
                    .flat_map(|v| v.bits.iter()),
            )
            .any(|e| e.node() >= nodes);
        if foreign || !nodes_are_ordered(sym.aig(), cut.aig().num_nodes()) {
            return Err(hw(
                Code::Hw10,
                "the claim used an edge that is not a node of the obligation's graph (an edge of a foreign AIG?)",
            ));
        }

        // The claim's code has run, for the last time in this build. Everything it built is
        // built through `BvDomain`, whose operations only append AND nodes to the graph the
        // domain owns: the variables, the netlist's own prefix and the order of the nodes are
        // not within its reach (`Symbolic::aig_mut` is crate-private, and the identity of the
        // domain is checked after every call). The cones below are what is checked.
        // VER18 5.4 / 5.5 / 5.6: the cones.
        for e in env0.iter().chain([&rst0]) {
            if !cone_inputs_within(sym.aig(), *e, &(0..n_i)) {
                return Err(hw(
                    Code::Hw10,
                    "Env and Rst are predicates over the input bits of one clock only; one reads a state bit",
                ));
            }
        }
        // VER18 5.6, "no predicate narrows the data inputs". `Env` and `Rst` are the only
        // predicates over INPUT bits that the obligations *assume* rather than prove:
        //
        //   refine        assumes   Env(i_k)  and  NOT Rst(i_k)     at every clock k
        //   second form   assumes   Env(i)    and  Rst(i)
        //
        // A claim that observes a memory port is a statement about every content of the cut
        // memory, that is, about every value of the declared data inputs at every clock. If
        // `Rst` could read a data bit, `NOT Rst` would be an environment by another name:
        //
        //   Rst = rst | rom[3]     =>   the refinement sees only ROM bytes with rom[3] = 0
        //
        // and the second form would only ask the (hostile) netlist to really reset on those
        // bytes. So for such a claim neither cone may hold a data bit. The cones were
        // just shown to lie within the inputs of clock 1, and the instances at clocks 2..K
        // are structural copies of this one call (`Template::over`), so this one check is
        // the check "at any clock". Both forms run it: they share the `Refinement`.
        //
        // What is NOT restricted, and why (each is proved or part of the specification, not
        // assumed): `Boundary` and `Inv` read state bits only (checked next), and are
        // re-established by obligation (b) and by the second form; `done_k` decides `c` but
        // cannot excuse an input (an input on which no `done_k` holds violates (a), and
        // whichever `c` it picks, (b), (c), (d) are compared there); `ext`, `obs`, `step_A`
        // and `Init_A` are compared against the netlist; the class predicates appear only in
        // non-vacuity witnesses, never in a constraint. A specification is *supposed* to read
        // the ROM byte in `done` and `ext`; its identity is the row's `spec`/`mach` digests.
        //
        // `Rst` is held tighter than `Env`. An `Env` shows in the row (and disqualifies it
        // as an ISA basis), so it only has to stay off the data bits here. `Rst` shows only
        // as a digest, and a control pin in it narrows just as a data pin does:
        //
        //   Rst = rst | test       =>   the refinement never sees test = 1
        //
        // (for a CPU whose conditional jump reads TEST, half the branches unchecked). So
        // `Rst` may read **reset inputs only**, the pins the claim declares with
        // `reset_input`; they are written in the row (`reset=`), and the consumer names the
        // pins it accepts as reset.
        if !plan.input_class.is_empty() {
            let class_of = |v: usize| {
                plan.input_class
                    .get(v)
                    .map_or((InClass::Unclassified, "?"), |(c, n)| (*c, n.as_str()))
            };
            for v in reached_inputs(sym.aig(), &[rst0]) {
                let (class, port) = class_of(v);
                if class != InClass::Reset {
                    return Err(hw(
                        Code::Hw10,
                        format!(
                            "Rst reads bit {v} of the primary inputs, a bit of {} input {}, which is not declared a reset input: the refinement assumes not Rst at every clock, so in a claim that observes a memory port Rst may read reset inputs only, or it would narrow the inputs the claim is about (VER18 5.6)",
                            class.word(),
                            echo(port),
                        ),
                    ));
                }
            }
            for e in env0.iter() {
                for v in reached_inputs(sym.aig(), &[*e]) {
                    let (class, port) = class_of(v);
                    if class == InClass::Data {
                        return Err(hw(
                            Code::Hw10,
                            format!(
                                "Env reads bit {v} of the primary inputs, a bit of data input {}: a claim that observes a memory port is about every value of its data inputs, and Env would narrow them (VER18 5.6)",
                                echo(port),
                            ),
                        ));
                    }
                }
            }
        }
        for e in bnd_s.iter().chain(&inv_s) {
            if !cone_inputs_within(sym.aig(), *e, &(n_i..n_i + n_s)) {
                return Err(hw(
                    Code::Hw10,
                    "Boundary and Inv are predicates over state bits only; one reads a primary input bit",
                ));
            }
        }
        // `up_to`: the highest clock whose inputs the function may read.
        let cone_ok = |roots: &[Edge], up_to: usize, what: &str| -> Result<(), Failure> {
            for v in reached_inputs(sym.aig(), roots) {
                match var_of(v, n_i, n_s) {
                    Var::Input(c) if c > up_to => {
                        return Err(hw(
                            Code::Hw10,
                            format!(
                                "{what} is not causal: its cone reads an input of clock {c}, and it may read clocks up to {up_to} only (VER18 5.6)"
                            ),
                        ))
                    }
                    _ => {}
                }
            }
            Ok(())
        };
        if refine {
            for k in 1..=clocks {
                let roots: Vec<Edge> = ext_k[k - 1].iter().flat_map(|v| v.bits.clone()).collect();
                cone_ok(&roots, k, &format!("ext for clock {k}"))?;
                cone_ok(&[done_e[k - 1]], k, &format!("done_{k}"))?;
                let roots: Vec<Edge> = obs_k[k - 1].iter().flat_map(|v| v.bits.clone()).collect();
                cone_ok(
                    &roots,
                    k - 1,
                    &format!(
                        "obs_{k} (it may read the inputs of the clocks before {k}, never its own)"
                    ),
                )?;
            }
            let roots: Vec<Edge> = step_v.iter().flat_map(|v| v.bits.clone()).collect();
            cone_ok(&roots, clocks, "step_A")?;
            cone_ok(&case_e, 1, "a class predicate")?;
        } else {
            let roots: Vec<Edge> = ext_k[0].iter().flat_map(|v| v.bits.clone()).collect();
            cone_ok(&roots, 1, "ext for clock 1")?;
        }
        let roots: Vec<Edge> = step_probe.iter().flat_map(|v| v.bits.clone()).collect();
        cone_ok(&roots, 1, "step_A at clock 1")?;
        // `Init_A` is a predicate over the abstract state: it reads no input at all. Nor
        // does `A.inv`.
        cone_ok(&[init_e], 0, "Init_A")?;
        if let Some(e) = spec_inv_e {
            cone_ok(&[e], 0, "A.inv")?;
        }

        // `D` has a checked meaning (VER18 5.3): a bit declared don't-care is one no claim that
        // reads it can observe, so a Boundary or Inv conjunct may not read it.
        for (what, edges) in [("Boundary", &bnd_s), ("Inv", &inv_s)] {
            // (Every variable in these cones is a state bit: the cone check above refused a
            // primary input, so `v - n_i` is the state bit.)
            if let Some(b) = reached_inputs(sym.aig(), edges)
                .into_iter()
                .map(|v| v - n_i)
                .find(|&b| plan.dont_care[b])
            {
                return Err(hw(
                    Code::Hw10,
                    format!(
                        "a {what} conjunct reads state bit {b}, which is declared don't-care (D): a predicate over a D bit says something about a bit nobody may observe (VER18 5.3)"
                    ),
                ));
            }
        }

        // Instances at the other clocks, derived (never called again).
        let env_t: Vec<Edge> = match env0 {
            None => Vec::new(),
            Some(e) => {
                let t = Template::of(sym.aig(), e);
                let mut v = vec![e];
                for fresh in ins.iter().skip(1) {
                    v.push(t.over(sym.aig_mut(), budget, |k| fresh.get(k).copied())?);
                }
                v
            }
        };
        let rst_t: Vec<Edge> = if plan.requires_reset {
            let t = Template::of(sym.aig(), rst0);
            let mut v = vec![rst0];
            for fresh in ins.iter().skip(1) {
                v.push(t.over(sym.aig_mut(), budget, |k| fresh.get(k).copied())?);
            }
            v
        } else {
            Vec::new()
        };
        let at_state = |sym: &mut Symbolic, t: &Template, next: &[Edge]| -> Result<Edge, Failure> {
            t.over(sym.aig_mut(), budget, |k| {
                k.checked_sub(n_i).and_then(|b| next.get(b).copied())
            })
        };
        // One template per conjunct, made once: an instance per clock is a substitution.
        let bnd_t: Vec<Template> = bnd_s.iter().map(|&e| Template::of(sym.aig(), e)).collect();
        let inv_t: Vec<Template> = inv_s.iter().map(|&e| Template::of(sym.aig(), e)).collect();
        // [clock 0..=K][conjunct]
        let mut bnd_at: Vec<Vec<Edge>> = vec![bnd_s.clone()];
        let mut inv_at: Vec<Vec<Edge>> = vec![inv_s.clone()];
        for next in &nexts {
            let mut b = Vec::new();
            for t in &bnd_t {
                b.push(at_state(&mut sym, t, next)?);
            }
            let mut i = Vec::new();
            for t in &inv_t {
                i.push(at_state(&mut sym, t, next)?);
            }
            bnd_at.push(b);
            inv_at.push(i);
        }

        // Digests, over the edges the claim built.
        let groups = |vs: &[Vec<BitVec>]| -> Vec<Vec<Edge>> {
            vs.iter()
                .flat_map(|k| k.iter().map(|v| v.bits.clone()))
                .collect()
        };
        // (`iinit` is a part of the `init` row only.)
        let sys_init_h = sys_init_e
            .filter(|_| form == Form::Init)
            .map(|e| cone_digest(sym.aig(), e));
        let digests = RDigests {
            boundary: bnd_s.iter().map(|&e| cone_digest(sym.aig(), e)).collect(),
            inv: inv_s.iter().map(|&e| cone_digest(sym.aig(), e)).collect(),
            abs: groups_digest(
                sym.aig(),
                &abs0.iter().map(|v| v.bits.clone()).collect::<Vec<_>>(),
            ),
            rst: cone_digest(sym.aig(), rst0),
            env: env0.map(|e| cone_digest(sym.aig(), e)),
            ext: groups_digest(sym.aig(), &groups(&ext_k)),
            done: groups_digest(
                sym.aig(),
                &done_e.iter().map(|&e| vec![e]).collect::<Vec<_>>(),
            ),
            obs: groups_digest(sym.aig(), &groups(&obs_k)),
            step: groups_digest(
                sym.aig(),
                &step_v.iter().map(|v| v.bits.clone()).collect::<Vec<_>>(),
            ),
            step_probe: groups_digest(
                sym.aig(),
                &step_probe
                    .iter()
                    .map(|v| v.bits.clone())
                    .collect::<Vec<_>>(),
            ),
            init: cone_digest(sym.aig(), init_e),
            cases: case_e.iter().map(|&e| cone_digest(sym.aig(), e)).collect(),
            spec_inv: spec_inv_e.map(|e| cone_digest(sym.aig(), e)),
        };

        // The frame, the constraints, the witnesses and Bad.
        let mut constraints: Vec<Edge> = Vec::new();
        let mut witnesses: Vec<(Role, Vec<Edge>)> = Vec::new();
        let mut clock_report: Vec<(Role, Vec<Edge>)> = Vec::new();
        let env_first: Vec<Edge> = env0.into_iter().collect();
        let bits1 = |e: &[Edge]| -> Vec<BitVec> { e.iter().map(|&x| bit(x)).collect() };
        let nb = bnd_s.len();
        let ni = inv_s.len();
        let conjs = conj_list(form, plan, nb, ni);
        let bad = if refine {
            constraints.extend(&env_t);
            if plan.requires_reset {
                constraints.extend(rst_t.iter().map(|&r| !r));
            }
            constraints.extend(&bnd_s);
            constraints.extend(&inv_s);
            if plan.requires_reset {
                witnesses.push((Role::RstSat, [env_first.clone(), vec![rst0]].concat()));
                witnesses.push((Role::NotRstSat, [env_first.clone(), vec![!rst0]].concat()));
            }
            witnesses.push((Role::BoundarySat, bnd_s.clone()));
            witnesses.push((Role::InvSat, inv_s.clone()));
            witnesses.push((Role::PremiseSat, constraints.clone()));
            for (j, &c) in case_e.iter().enumerate() {
                let mut v = constraints.clone();
                v.push(c);
                witnesses.push((Role::CaseSat(j), v));
            }
            let mut abs_all = vec![abs0.clone()];
            for next in &nexts {
                abs_all.push(field_values(next, &plan.fields));
            }
            let mut out_ports: Vec<Vec<BitVec>> = Vec::new();
            for o in &outs {
                out_ports.push(
                    plan.obs
                        .iter()
                        .map(|p| BitVec {
                            bits: o.get(p.off..p.off + p.width).unwrap_or(&[]).to_vec(),
                        })
                        .collect(),
                );
            }
            let frame = Frame {
                k: clocks,
                bnd: bnd_at.iter().map(|r| bits1(r)).collect(),
                inv: inv_at.iter().map(|r| bits1(r)).collect(),
                done: bits1(&done_e),
                abs: abs_all,
                step: step_v,
                obs: obs_k,
                out: out_ports,
                init: None,
                spec_inv: spec_inv_e.map(bit),
            };
            let g = guards(&mut sym, &frame.done);
            // VER04y 7.4 (2): every clock count a claim names is selected by some input. The
            // guards exist already (nothing is added to the graph here), so the witnesses
            // are edges of the obligation itself. A netlist claim keeps the VER18 behaviour
            // (a bound larger than the machine needs is accepted: tests/refine.rs, K = 3 over a
            // two-clock instruction); the rule is the system's, like `Rst`.
            if !plan.requires_reset {
                for (k, ceq) in g.ceq.iter().enumerate() {
                    let mut v = constraints.clone();
                    v.push(one(ceq, "c = k")?);
                    witnesses.push((Role::ClockSat(k), v));
                }
            } else {
                for (k, ceq) in g.ceq.iter().enumerate() {
                    let mut v = constraints.clone();
                    v.push(one(ceq, "c = k")?);
                    clock_report.push((Role::ClockSat(k), v));
                }
            }
            // One loop for the real obligation and for every control: a control differs from
            // the obligation in the flip of ONE conjunct, so a conjunct this loop leaves out
            // is left out of the control too, and that control is UNSAT (`HW06`).
            let all: Vec<BitVec> = conjs
                .iter()
                .enumerate()
                .map(|(i, &c)| refine_conj_bad(&mut sym, &frame, &g, c, mode.flips(i)))
                .collect();
            one(&or_all(&mut sym, &mode.picked(all)), "Bad")?
        } else if form == Form::Init {
            // The `init` row (VER04y 6.1): for all s with I.init(s), Boundary(s) and A.init(abs s)
            // and A.inv(abs s). No clock is run and no input is read: the one constraint is the
            // system's own initial-state predicate, and the frame is the state itself.
            let sys_init = sys_init_e.ok_or_else(|| {
                Failure::Internal("the init row has no initial-state predicate".to_string())
            })?;
            constraints.push(sys_init);
            witnesses.push((Role::InitSat, vec![sys_init]));
            let frame = Frame {
                k: 1,
                bnd: bnd_at.iter().take(1).map(|r| bits1(r)).collect(),
                inv: inv_at.iter().take(1).map(|r| bits1(r)).collect(),
                done: Vec::new(),
                abs: vec![abs0.clone()],
                step: Vec::new(),
                obs: Vec::new(),
                out: Vec::new(),
                init: Some(bit(init_e)),
                spec_inv: spec_inv_e.map(bit),
            };
            let all: Vec<BitVec> = conjs
                .iter()
                .enumerate()
                .map(|(i, &c)| state_conj_bad(&mut sym, &frame, 0, c, mode.flips(i)))
                .collect();
            one(&or_all(&mut sym, &mode.picked(all)), "Bad")?
        } else if matches!(form, Form::InvBase | Form::InvStep) {
            // VER04y 6.1 (1). Base: for all s with I.init(s), Inv(s). Step: for all s, i with
            // Inv(s), Inv(step(s, i)). Neither reads `Boundary`: `Inv` holds at every clock.
            let at = if form == Form::InvBase {
                let sys_init = sys_init_e.ok_or_else(|| {
                    Failure::Internal("the inv/base row has no initial-state predicate".to_string())
                })?;
                constraints.push(sys_init);
                witnesses.push((Role::InitSat, vec![sys_init]));
                0
            } else {
                constraints.extend(&inv_s);
                witnesses.push((Role::InvSat, inv_s.clone()));
                1
            };
            let frame = Frame {
                k: 1,
                bnd: Vec::new(),
                inv: inv_at.iter().map(|r| bits1(r)).collect(),
                done: Vec::new(),
                abs: Vec::new(),
                step: Vec::new(),
                obs: Vec::new(),
                out: Vec::new(),
                init: None,
                spec_inv: None,
            };
            let all: Vec<BitVec> = conjs
                .iter()
                .enumerate()
                .map(|(i, &c)| state_conj_bad(&mut sym, &frame, at, c, mode.flips(i)))
                .collect();
            one(&or_all(&mut sym, &mode.picked(all)), "Bad")?
        } else {
            constraints.extend(env_first.iter().copied());
            constraints.push(rst0);
            witnesses.push((Role::RstSat, [env_first.clone(), vec![rst0]].concat()));
            witnesses.push((Role::NotRstSat, [env_first.clone(), vec![!rst0]].concat()));
            let abs_d = field_values(&nexts[0], &plan.fields);
            let init_t = Template::of(sym.aig(), init_e);
            let init_d = at_state(&mut sym, &init_t, &nexts[0])?;
            let frame = Frame {
                k: 1,
                bnd: bnd_at.iter().map(|r| bits1(r)).collect(),
                inv: inv_at.iter().map(|r| bits1(r)).collect(),
                done: Vec::new(),
                abs: vec![abs0.clone(), abs_d],
                step: Vec::new(),
                obs: Vec::new(),
                out: Vec::new(),
                init: Some(bit(init_d)),
                spec_inv: None,
            };
            let all: Vec<BitVec> = conjs
                .iter()
                .enumerate()
                .map(|(i, &c)| state_conj_bad(&mut sym, &frame, 1, c, mode.flips(i)))
                .collect();
            one(&or_all(&mut sym, &mode.picked(all)), "Bad")?
        };
        domain_ok(&sym, sym_id)?;
        // (Every growth of the graph is checked against the budget as it happens: by the
        // domain's own guard, by `Template::over`, and before each copy of the netlist.)
        let aig = sym.into_aig();
        Ok(Rb {
            aig,
            n_i,
            n_s,
            clocks,
            constraints,
            bad,
            digests,
            sys_init: sys_init_h,
            witnesses,
            clock_report,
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

    /// A model read back as a point (an input outside every asserted cone reads `false`).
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

    fn assignment(&self, pt: &Point) -> Vec<bool> {
        let mut all: Vec<bool> = pt.is.first().cloned().unwrap_or_default();
        all.extend(&pt.s);
        for later in pt.is.iter().skip(1) {
            all.extend(later);
        }
        all
    }

    /// What the graph itself says at a point: do the constraints hold, is `Bad` true?
    fn edges_say(&self, pt: &Point) -> (bool, bool) {
        let all = self.assignment(pt);
        (
            self.constraints.iter().all(|&e| self.aig.eval(e, &all)),
            self.aig.eval(self.bad, &all),
        )
    }
}

// --------------------------------------------------------------------- replay --

/// A concrete reading of a point.
#[derive(Clone, Debug)]
pub(crate) struct Conc {
    /// `Env(i_k)` per clock.
    env: Vec<bool>,
    /// `Rst(i_k)` per clock.
    rst: Vec<bool>,
    /// `Boundary(s)` and `Inv(s)` (every conjunct).
    bnd0: bool,
    inv0: bool,
    /// The class predicates.
    cases: Vec<bool>,
    /// Per conjunct, the real violation and the flipped one.
    real: Vec<bool>,
    flipped: Vec<bool>,
    /// `c = k` per clock count (a refine obligation).
    ceq: Vec<bool>,
    /// The system's `I.init` holds at the state (the `init` row).
    init_ok: bool,
}

impl Conc {
    /// The constraints of the obligation hold.
    fn holds(&self, form: Form) -> bool {
        match form {
            // Bitwise `&`, so that the forms share one expression with no branch: refine
            // needs `Rst` false at every clock and both conjunct sets at clock 0; the second
            // form needs `Rst` true; the `init` row needs the system's `I.init` and nothing
            // else.
            Form::Refine | Form::ResetSecondForm => {
                let refine = form == Form::Refine;
                let rst_wanted = !refine;
                self.env.iter().all(|&e| e)
                    & self.rst.iter().all(|&r| r == rst_wanted)
                    & (!refine | (self.bnd0 & self.inv0))
            }
            Form::Init | Form::InvBase => self.init_ok,
            Form::InvStep => self.inv0,
        }
    }
}

fn lane0(dom: &Concrete, v: Lanes, what: &str) -> Result<bool, Failure> {
    Ok(one_bit_lanes(dom, v, what)? & 1 == 1)
}

fn lanes_of(bits: &[bool]) -> Vec<Lanes> {
    broadcast(bits).into_iter().map(|w| vec![w]).collect()
}

/// Run a model on the system: the states after each clock and the outputs of each clock. The
/// system's own replay engine when it has one (a netlist: both of its engines), otherwise the
/// transition graph itself.
fn run_system(
    sys: &dyn TransitionSystem,
    s: &[bool],
    is: &[Vec<bool>],
) -> Result<ClockRun, Failure> {
    let (states, outs) = match sys.replay() {
        Some(r) => r.run(s, is)?,
        None => sys.transition().run(s, is)?,
    };
    // A replay engine is the system's own code: its answer is checked for shape before it is
    // indexed, so a short or ragged answer is an internal error and never a panic.
    let t = sys.transition();
    let (n_s, n_o) = (CutShape::s(t).len(), CutShape::o(t).len());
    if states.len() != is.len()
        || outs.len() != is.len()
        || states.iter().any(|x| x.len() != n_s)
        || outs.iter().any(|x| x.len() != n_o)
    {
        return Err(Failure::Internal(
            "the replay engine's answer has the wrong shape (clocks, state bits or output bits)"
                .to_string(),
        ));
    }
    Ok((states, outs))
}

/// Whether the system's `I.init` holds at `s`, by its replay engine or by the graph.
fn init_holds(sys: &dyn TransitionSystem, s: &[bool]) -> Result<bool, Failure> {
    match sys.replay() {
        Some(r) => r.init(s),
        None => sys.transition().init_at(s),
    }
}

/// Replay a point on the concrete side (see the module documentation).
pub(crate) fn conc_eval(
    rf: &Refinement<'_>,
    plan: &Plan,
    form: Form,
    sys: &dyn TransitionSystem,
    pt: &Point,
) -> Result<Conc, Failure> {
    let cut = sys.transition();
    let refine = form == Form::Refine;
    let n_i = cut.i().len();
    let clocks = if refine { plan.k } else { 1 };
    // (A point is made by `Rb::decode` for this very obligation: its shape is the obligation's.
    // The replay refuses a state of the wrong length, and the `clocks` it replays are those
    // of the point. The `init` row runs no clock.)
    let (states, outs) = if matches!(form, Form::Init | Form::InvBase) {
        (Vec::new(), Vec::new())
    } else {
        run_system(sys, &pt.s, &pt.is)?
    };
    let before: Vec<&[bool]> = (0..clocks)
        .map(|t| {
            if t == 0 {
                &pt.s[..]
            } else {
                &states[t - 1][..]
            }
        })
        .collect();
    let zero = vec![false; n_i];

    // The constraints.
    let mut env = Vec::new();
    let mut rst = Vec::new();
    for (is_t, state_t) in pt.is.iter().zip(&before).take(clocks) {
        env.push(match &rf.env {
            Some(c) => eval_pred(c, cut, is_t, state_t, "environment")?,
            None => true,
        });
        // (`plan` refused a netlist claim with no `Rst`; a system with no reset pin has none.)
        rst.push(
            rf.rst
                .as_ref()
                .map_or(Ok(false), |c| eval_pred(c, cut, is_t, state_t, "reset"))?,
        );
    }
    let conj_at = |list: &[Named<'_>], state: &[bool], what: &str| -> Result<Vec<bool>, Failure> {
        list.iter()
            .map(|n| eval_pred(&n.c, cut, &zero, state, what))
            .collect()
    };
    let bnd0v = conj_at(&rf.boundary, &pt.s, "Boundary")?;
    let inv0v = conj_at(&rf.invs, &pt.s, "Inv")?;

    // The machine, in the Concrete domain (it does not call the AIG builder).
    let mut dom = Concrete::new();
    let machine: &dyn MachineObj = rf.machine;
    let ins_io: Vec<SpecIo<Lanes>> = pt
        .is
        .iter()
        .map(|i| io_lanes(cut, &broadcast(i), &[]))
        .collect::<Result<_, _>>()?;
    let fields = |state: &[bool]| -> Vec<Lanes> {
        let w = broadcast(state);
        plan.fields
            .iter()
            .map(|(_, bits)| {
                bits.iter()
                    .map(|&b| w.get(b).copied().unwrap_or(0))
                    .collect()
            })
            .collect()
    };
    let abs0 = fields(&pt.s);
    let conjs = conj_list(form, plan, rf.boundary.len(), rf.invs.len());
    let spec_inv_c = |dom: &mut Concrete| -> Result<Option<Lanes>, Failure> {
        if plan.spec_inv {
            machine.inv_c(dom, &abs0).map(Some).map_err(machine_failed)
        } else {
            Ok(None)
        }
    };
    let (real, flipped, cases, ceq);
    let mut init_ok = false;
    if refine {
        let mut abs_all = vec![abs0.clone()];
        let mut bnd = vec![bnd0v.clone()];
        let mut inv = vec![inv0v.clone()];
        for st in &states {
            abs_all.push(fields(st));
            bnd.push(conj_at(&rf.boundary, st, "Boundary")?);
            inv.push(conj_at(&rf.invs, st, "Inv")?);
        }
        let to_lanes =
            |t: &[Vec<bool>]| -> Vec<Vec<Lanes>> { t.iter().map(|r| lanes_of(r)).collect() };
        let mut ext_k = Vec::new();
        let mut done = Vec::new();
        let mut obs = Vec::new();
        for k in 1..=clocks {
            ext_k.push(
                machine
                    .ext_c(&mut dom, k, &ins_io)
                    .map_err(machine_failed)?,
            );
        }
        for k in 1..=clocks {
            done.push(
                machine
                    .done_c(&mut dom, k, &abs0, &ins_io)
                    .map_err(machine_failed)?,
            );
            obs.push(
                machine
                    .obs_c(&mut dom, k, &abs0, &ins_io)
                    .map_err(machine_failed)?,
            );
        }
        // The machine answered in the concrete domain with the shape it answered with in the
        // symbolic one (the build checked that): `ext` the same at every clock, `done` one
        // bit, `obs` one value per observed port, as wide as the port. A machine that
        // answers differently in the two domains is an internal error, never an index panic.
        let ext_widths: Vec<usize> = ext_k[0].iter().map(Vec::len).collect();
        let port_widths: Vec<usize> = plan.obs.iter().map(|p| p.width).collect();
        let field_widths: Vec<usize> = plan.fields.iter().map(|(d, _)| d.width).collect();
        let shaped = |vals: &[Lanes], want: &[usize]| {
            (vals.len() == want.len()) & vals.iter().zip(want).all(|(v, w)| v.len() == *w)
        };
        if !(ext_k.iter().all(|e| shaped(e, &ext_widths))
            & done.iter().all(|d| d.len() == 1)
            & obs.iter().all(|o| shaped(o, &port_widths)))
        {
            return Err(Failure::Internal(
                "the specification machine answered with another shape in the concrete domain (ext, done or obs)".to_string(),
            ));
        }
        let mut e_sel = ext_k[clocks - 1].clone();
        for k in (0..clocks - 1).rev() {
            for (j, slot) in e_sel.iter_mut().enumerate() {
                *slot = dom.mux(&done[k], &ext_k[k][j], slot);
            }
        }
        let step = machine
            .step_c(&mut dom, &abs0, &e_sel)
            .map_err(machine_failed)?;
        if !shaped(&step, &field_widths) {
            return Err(Failure::Internal(
                "the specification machine answered with another shape in the concrete domain (step_A)".to_string(),
            ));
        }
        let out: Vec<Vec<Lanes>> = outs
            .iter()
            .map(|o| {
                plan.obs
                    .iter()
                    .map(|p| broadcast(o.get(p.off..p.off + p.width).unwrap_or(&[])))
                    .collect()
            })
            .collect();
        let mut case_v = Vec::new();
        for j in 0..plan.cases.len() {
            let v = machine
                .case_c(&mut dom, j, &abs0, &ins_io)
                .map_err(machine_failed)?;
            case_v.push(lane0(&dom, v, "a class predicate")?);
        }
        let spec_inv = spec_inv_c(&mut dom)?;
        let frame = Frame {
            k: clocks,
            bnd: to_lanes(&bnd),
            inv: to_lanes(&inv),
            done,
            abs: abs_all,
            step,
            obs,
            out,
            init: None,
            spec_inv,
        };
        if let Some(f) = dom.fault() {
            return Err(Failure::Internal(format!(
                "the specification machine misused an operation in the concrete domain: {f}"
            )));
        }
        let g = guards(&mut dom, &frame.done);
        let mut r = Vec::new();
        let mut fl = Vec::new();
        for &c in &conjs {
            let v = refine_conj_bad(&mut dom, &frame, &g, c, false);
            r.push(lane0(&dom, v, "a conjunct")?);
            let v = refine_conj_bad(&mut dom, &frame, &g, c, true);
            fl.push(lane0(&dom, v, "a conjunct")?);
        }
        let mut ce = Vec::new();
        for v in &g.ceq {
            ce.push(lane0(&dom, v.clone(), "c = k")?);
        }
        (real, flipped, cases, ceq) = (r, fl, case_v, ce);
    } else if form == Form::Init {
        let init = machine.init_c(&mut dom, &abs0).map_err(machine_failed)?;
        let frame = Frame {
            k: 1,
            bnd: vec![lanes_of(&bnd0v)],
            inv: vec![lanes_of(&inv0v)],
            done: Vec::new(),
            abs: vec![abs0.clone()],
            step: Vec::new(),
            obs: Vec::new(),
            out: Vec::new(),
            init: Some(init),
            spec_inv: spec_inv_c(&mut dom)?,
        };
        if let Some(f) = dom.fault() {
            return Err(Failure::Internal(format!(
                "the specification machine misused an operation in the concrete domain: {f}"
            )));
        }
        let mut r = Vec::new();
        let mut fl = Vec::new();
        for &c in &conjs {
            let v = state_conj_bad(&mut dom, &frame, 0, c, false);
            r.push(lane0(&dom, v, "a conjunct")?);
            let v = state_conj_bad(&mut dom, &frame, 0, c, true);
            fl.push(lane0(&dom, v, "a conjunct")?);
        }
        init_ok = init_holds(sys, &pt.s)?;
        (real, flipped, cases, ceq) = (r, fl, Vec::new(), Vec::new());
    } else if matches!(form, Form::InvBase | Form::InvStep) {
        let mut inv = vec![lanes_of(&inv0v)];
        for st in states.iter().take(1) {
            inv.push(lanes_of(&conj_at(&rf.invs, st, "Inv")?));
        }
        let at = inv.len() - 1;
        let frame = Frame {
            k: 1,
            bnd: Vec::new(),
            inv,
            done: Vec::new(),
            abs: Vec::new(),
            step: Vec::new(),
            obs: Vec::new(),
            out: Vec::new(),
            init: None,
            spec_inv: None,
        };
        let mut r = Vec::new();
        let mut fl = Vec::new();
        for &c in &conjs {
            let v = state_conj_bad(&mut dom, &frame, at, c, false);
            r.push(lane0(&dom, v, "a conjunct")?);
            let v = state_conj_bad(&mut dom, &frame, at, c, true);
            fl.push(lane0(&dom, v, "a conjunct")?);
        }
        if form == Form::InvBase {
            init_ok = init_holds(sys, &pt.s)?;
        }
        (real, flipped, cases, ceq) = (r, fl, Vec::new(), Vec::new());
    } else {
        let d_state = &states[0];
        let abs_d = fields(d_state);
        let init = machine.init_c(&mut dom, &abs_d).map_err(machine_failed)?;
        let frame = Frame {
            k: 1,
            bnd: vec![
                lanes_of(&bnd0v),
                lanes_of(&conj_at(&rf.boundary, d_state, "Boundary")?),
            ],
            inv: vec![
                lanes_of(&inv0v),
                lanes_of(&conj_at(&rf.invs, d_state, "Inv")?),
            ],
            done: Vec::new(),
            abs: vec![abs0.clone(), abs_d],
            step: Vec::new(),
            obs: Vec::new(),
            out: Vec::new(),
            init: Some(init),
            spec_inv: None,
        };
        if let Some(f) = dom.fault() {
            return Err(Failure::Internal(format!(
                "the specification machine misused an operation in the concrete domain: {f}"
            )));
        }
        let mut r = Vec::new();
        let mut fl = Vec::new();
        for &c in &conjs {
            let v = state_conj_bad(&mut dom, &frame, 1, c, false);
            r.push(lane0(&dom, v, "a conjunct")?);
            let v = state_conj_bad(&mut dom, &frame, 1, c, true);
            fl.push(lane0(&dom, v, "a conjunct")?);
        }
        (real, flipped, cases, ceq) = (r, fl, Vec::new(), Vec::new());
    }
    Ok(Conc {
        env,
        rst,
        bnd0: bnd0v.iter().all(|&b| b),
        inv0: inv0v.iter().all(|&b| b),
        cases,
        real,
        flipped,
        ceq,
        init_ok,
    })
}

// --------------------------------------------------------------------- driver --

struct Ctx<'c, 'a> {
    rf: &'c Refinement<'a>,
    plan: &'c Plan,
    form: Form,
    sys: &'c dyn TransitionSystem,
    limits: &'c Limits,
    reference: RDigests,
    conjs: Vec<Conj>,
}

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

/// Two readings of one obligation differ (see [`Failure::Disagreement`]).
fn disagreement(code: Option<Code>, message: &str) -> Failure {
    Failure::Disagreement {
        code,
        message: message.to_string(),
    }
}

/// A SAT model of a non-vacuity set is trusted only when the solver's model satisfies its own
/// formula, the graph agrees, and the concrete predicates agree.
fn witness_concrete(role: Role, c: &Conc) -> bool {
    let first = |v: &[bool]| v.first().copied().unwrap_or(false);
    let premise = c.holds(Form::Refine);
    match role {
        Role::RstSat => first(&c.env) && first(&c.rst),
        Role::NotRstSat => first(&c.env) && !first(&c.rst),
        Role::BoundarySat => c.bnd0,
        Role::InvSat => c.inv0,
        // (These roles are witnesses of the refine obligation only.)
        Role::PremiseSat => premise,
        Role::CaseSat(j) => premise & c.cases.get(j).copied().unwrap_or(false),
        Role::ClockSat(k) => premise & c.ceq.get(k).copied().unwrap_or(false),
        // The `init` row's witness.
        Role::InitSat => c.init_ok,
    }
}

fn nonvacuity(ctx: &Ctx<'_, '_>, rb: &Rb) -> Result<(), Failure> {
    for (role, edges) in &rb.witnesses {
        let enc = rb.encode_edges(edges);
        check_checker_size(&enc.cnf)?;
        let out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, false);
        match out.verdict {
            Verdict::Unknown => {
                return Err(hw(
                    Code::Hw05,
                    "no verdict: the conflict budget ran out checking that the constraints are satisfiable",
                ))
            }
            Verdict::Unsat => return Err(hw(Code::Hw07, role.complaint(&ctx.plan.cases))),
            Verdict::Sat(model) => {
                // The solver's model satisfies its own formula, the graph agrees, and the
                // concrete predicates agree: one verdict of three independent readings.
                let formula_ok = model_satisfies(&enc.cnf, &model);
                let pt = rb.decode(&enc, &model);
                let all = rb.assignment(&pt);
                let edges_hold = edges.iter().all(|&e| rb.aig.eval(e, &all));
                let conc = conc_eval(ctx.rf, ctx.plan, ctx.form, ctx.sys, &pt)?;
                if !(formula_ok & edges_hold & witness_concrete(*role, &conc)) {
                    return Err(disagreement(
                        None,
                        "the non-vacuity model does not satisfy the constraints when replayed (the solver, the graph and the concrete predicates disagree)",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The conjuncts a replayed point violates, as messages (at most 8).
fn violated(ctx: &Ctx<'_, '_>, c: &Conc) -> Vec<String> {
    ctx.conjs
        .iter()
        .zip(&c.real)
        .filter(|(_, &v)| v)
        .take(8)
        .map(|(&j, _)| conj_name(ctx.rf, ctx.plan, ctx.form, j))
        .collect()
}

/// A SAT model of the real obligation: replay it on both engines and the graph, and turn it
/// into a counterexample. A model that does not replay is an internal error.
fn counterexample(
    ctx: &Ctx<'_, '_>,
    rb: &Rb,
    enc: &Encoded,
    model: &[bool],
    row_id: &str,
) -> Failure {
    let pt = rb.decode(enc, model);
    let conc = match conc_eval(ctx.rf, ctx.plan, ctx.form, ctx.sys, &pt) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let (holds, bad) = rb.edges_say(&pt);
    // The constraints hold and a conjunct is violated, by the graph and by the concrete
    // engines alike; any other reading of the solver's model is an internal error.
    if !(conc.holds(ctx.form) & holds & bad & conc.real.iter().any(|&b| b)) {
        return disagreement(
            None,
            "the solver's counterexample does not replay: the constraints or the violation differ between the graph, the concrete predicates and the engines",
        );
    }
    Failure::Counterexample(Box::new(Counterexample {
        claim: row_id.to_string(),
        i: pt.is.iter().flatten().copied().collect(),
        s: pt.s,
        groups: violated(ctx, &conc),
    }))
}

/// A refuted obligation of a system with no reset pin, narrowed to the first of its parts that
/// fails alone, in the order (a), (b), (b'), (c), (d), (e). The solver's first model of the
/// whole obligation may break only a later part (from a state an earlier part would have
/// refused), so the earlier one, which is nearer the cause, would go unsaid.
///
/// `None`: say what the whole obligation's model says (a netlist claim, whose messages are
/// unchanged; or a part that could not be decided on its own). Run only after a refutation.
fn first_failing_part(ctx: &Ctx<'_, '_>, row_id: &str) -> Option<Failure> {
    if ctx.sys.rules().requires_reset {
        return None;
    }
    for j in 0..ctx.conjs.len() {
        let rb = Rb::build(
            ctx.rf,
            ctx.plan,
            ctx.form,
            ctx.sys.transition(),
            RMode::Only(j),
            ctx.limits,
        )
        .ok()?;
        let enc = rb.encode();
        check_checker_size(&enc.cnf).ok()?;
        let out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, true);
        if let Judged::Model(model) = judge(&enc.cnf, &out, ctx.limits).ok()? {
            return Some(counterexample(ctx, &rb, &enc, &model, row_id));
        }
    }
    None
}

/// One control attempt on `sys` (the original system, or a sabotaged copy of it) read as
/// `mode`. `Ok(None)`: UNSAT (a survivor, proof checked). `Ok(Some)`: SAT and every replay
/// passed.
fn attempt(
    ctx: &Ctx<'_, '_>,
    sys: &dyn TransitionSystem,
    mode: RMode,
) -> Result<Option<Point>, Failure> {
    let rb = Rb::build(
        ctx.rf,
        ctx.plan,
        ctx.form,
        sys.transition(),
        mode,
        ctx.limits,
    )?;
    if rb.digests != ctx.reference {
        return Err(hw(
            Code::Hw10,
            "a function of the claim changed between two builds of the same claim: the build of a control does not reproduce the obligation that was solved",
        ));
    }
    let enc = rb.encode();
    check_checker_size(&enc.cnf)?;
    let out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, true);
    let model = match judge(&enc.cnf, &out, ctx.limits)? {
        Judged::Holds(_) => return Ok(None),
        Judged::Model(m) => m,
    };
    let pt = rb.decode(&enc, &model);
    // (b) on the sabotaged side the constraints hold and the violation is true, by the
    // concrete engines and by the graph.
    let conc = conc_eval(ctx.rf, ctx.plan, ctx.form, sys, &pt)?;
    let (holds, bad) = rb.edges_say(&pt);
    let said = match mode {
        RMode::Flip(j) => conc.flipped.get(j).copied().unwrap_or(false),
        // (A control is never built as `Only`, which reads the same conjuncts.)
        RMode::Real | RMode::Only(_) => conc.real.iter().any(|&b| b),
    };
    if !(conc.holds(ctx.form) & holds & said & bad) {
        return Err(disagreement(
            Some(Code::Hw06),
            "the control is SAT but its model does not replay: the constraints, or the violation of the sabotaged obligation, differ between the graph, the concrete predicates and the engines",
        ));
    }
    // (d) the unsabotaged obligation (the original system, the real property) holds there, so
    // the disagreement is caused by the sabotage and not by the harness; for a flipped
    // conjunct, that means no conjunct at all is violated.
    //
    // In the `init` row the constraint (`I.init`) is the system's own, and the sabotage may
    // be exactly an edit of it: the model of the sabotaged obligation need not be an initial
    // state of the original. What must not happen is the original being violated where its
    // own constraint holds. In the other forms the constraints are the claim's (`Env`, `Rst`,
    // `Boundary`, `Inv`), the same on both, so they must hold and nothing may be violated.
    let real = conc_eval(ctx.rf, ctx.plan, ctx.form, ctx.sys, &pt)?;
    let violated = real.real.iter().any(|&b| b);
    let original_fails = if matches!(ctx.form, Form::Init | Form::InvBase) {
        real.holds(ctx.form) && violated
    } else {
        !real.holds(ctx.form) || violated
    };
    if original_fails {
        return Err(disagreement(
            Some(Code::Hw06),
            "the unmutated obligation also fails at the control's model: the mutation did not cause it",
        ));
    }
    Ok(Some(pt))
}

/// The first candidate that makes the obligation SAT (and replay), with the survivors before it.
fn pick_control<'s>(
    ctx: &Ctx<'_, '_>,
    candidates: &'s [Control<'s>],
) -> Result<(usize, &'s Control<'s>, Vec<String>), Failure> {
    let mut survivors = Vec::new();
    for (index, c) in candidates
        .iter()
        .enumerate()
        .take(ctx.limits.max_candidates)
    {
        let mutant = (c.make)()?;
        // A sabotaged copy has the interface of the original: the same input and state
        // variables (the claim's code was built over those).
        let (want, got) = (ctx.sys.transition(), mutant.transition());
        if (want.i().len() != got.i().len()) | (want.s().len() != got.s().len()) {
            return Err(Failure::Internal(format!(
                "candidate {index} ({}) changed the interface",
                c.id
            )));
        }
        if attempt(ctx, mutant.as_ref(), RMode::Real)?.is_some() {
            return Ok((index, c, survivors));
        }
        survivors.push(format!("{index}: {}", c.description));
    }
    Err(hw(
        Code::Hw06,
        format!(
            "no control: none of the {} candidate mutations made the obligation SAT",
            candidates.len().min(ctx.limits.max_candidates)
        ),
    ))
}

fn run_obligation(ctx: &Ctx<'_, '_>, row_id: &str) -> Result<ObOut, Failure> {
    let rb = Rb::build(
        ctx.rf,
        ctx.plan,
        ctx.form,
        ctx.sys.transition(),
        RMode::Real,
        ctx.limits,
    )?;
    if rb.digests != ctx.reference {
        return Err(hw(
            Code::Hw10,
            "a function of the claim changed between two builds of the same claim",
        ));
    }
    // The mandatory control: a sabotaged copy of the system (VER18 7.2 rule 1), from the
    // system's own control provider. The list is made before the first solve, so the total
    // work can be refused before any of it is done.
    let observed: Vec<String> = ctx.plan.obs.iter().map(|o| o.name.clone()).collect();
    let candidates: Vec<Control<'_>> = ctx.sys.controls(&ControlScope {
        form: ctx.form,
        observed: &observed,
        dont_care: &ctx.plan.dont_care,
        k: ctx.plan.k,
        max_candidates: ctx.limits.max_candidates,
    });
    let solves = rb
        .witnesses
        .len()
        .saturating_add(1)
        .saturating_add(candidates.len())
        .saturating_add(ctx.conjs.len());
    if solves > ctx.limits.max_refine_solves {
        return Err(hw(
            Code::Hw01,
            format!(
                "the claim needs {solves} solves (witnesses, the proof, the first-kill candidates and one control per conjunct), over the limit {}",
                ctx.limits.max_refine_solves
            ),
        ));
    }
    nonvacuity(ctx, &rb)?;
    let enc = rb.encode();
    check_checker_size(&enc.cnf)?;
    let mut out = solve_cnf(&enc.cnf, ctx.limits.max_conflicts, true);
    if let Some(drat) = out.drat.as_mut() {
        ctx.sys.certificate_in_transit(drat);
    }
    let evidence = match judge(&enc.cnf, &out, ctx.limits)? {
        Judged::Holds(ev) => ev,
        Judged::Model(model) => {
            return Err(first_failing_part(ctx, row_id)
                .unwrap_or_else(|| counterexample(ctx, &rb, &enc, &model, row_id)))
        }
    };
    let dimacs = write_dimacs(&enc.cnf);
    // A `Bad` that folded to the constant false is reported as such (VER18 6.6), as `prove`
    // and `invariant` do. It can still have a control: the first-kill candidates come from the
    // system's own logic, not from `Bad`, so a mutant can un-fold it.
    let collapse = if rb.bad == Edge::FALSE {
        Some(CollapseReason::ConstantFold)
    } else if propagation_refutes(&enc.cnf) {
        Some(CollapseReason::PropagationOnly)
    } else {
        None
    };

    let (control_index, control, survivors) = pick_control(ctx, &candidates)?;

    // Per-conjunct controls.
    let mut killed = 0usize;
    for j in 0..ctx.conjs.len() {
        if attempt(ctx, ctx.sys, RMode::Flip(j))?.is_none() {
            return Err(hw(
                Code::Hw06,
                format!(
                    "the control for the compared conjunct \"{}\" is UNSAT: it is not really compared, or it is never reached (a vacuous miter)",
                    conj_name(ctx.rf, ctx.plan, ctx.form, ctx.conjs[j])
                ),
            ));
        }
        killed += 1;
    }

    Ok(ObOut {
        ands: rb.aig.num_ands(),
        vars: enc.cnf.num_vars,
        clauses: enc.cnf.clauses.len(),
        cnf: sha256_hex(dimacs.as_bytes()),
        collapse,
        evidence,
        control_index,
        control_is_reset_network: control.reset_network,
        control: control.description.clone(),
        survivors,
        conj: (killed, ctx.conjs.len()),
    })
}

/// A text with its length in front: concatenations of these cannot be re-split differently.
fn lp(bytes: &mut Vec<u8>, text: &str) {
    bytes.extend(format!("{}:{text}\n", text.len()).bytes());
}

/// The digest of the specification machine, the same in a refine row and in the second-form
/// row it cites (VER18 8.8): the model source, the fields (names and widths), and the
/// structural digest of `step_A` at clock 1. `Init_A` has a part of its own in the `iface`.
fn machine_digest(rf: &Refinement<'_>, plan: &Plan, d: &RDigests) -> String {
    let mut bytes = Vec::new();
    lp(&mut bytes, "machine 1");
    lp(&mut bytes, &sha256_hex(rf.source.as_bytes()));
    for (f, _) in &plan.fields {
        lp(&mut bytes, &f.name);
        lp(&mut bytes, &f.width.to_string());
    }
    lp(&mut bytes, &d.step_probe);
    sha256_hex(&bytes)
}

/// The names declared with `class`, sorted, joined with `+` (empty: no names). They passed
/// `id_token` in the plan, so none holds a separator of the `iface` field.
fn port_list(rf: &Refinement<'_>, class: PortClass) -> String {
    let mut v: Vec<&str> = rf
        .ports
        .iter()
        .filter(|(_, c)| *c == class)
        .map(|(n, _)| n.as_str())
        .collect();
    v.sort_unstable();
    v.join("+")
}

/// The `iface` field of a refine or second-form row (VER18 8.2):
///
/// ```text
///   K=<n>,boundary=<h>,bonly=<name>:<h>[+..],inv=<h>,abs=<h>,rst=<h>[,env=<h>],init=<h>,mach=<h>
///        [,ainv=<h>][,iinit=<h>]       (A.inv, if the machine has one; I.init, on an `init` row)
///        [,ext=<h>,done=<h>[,obs=<h>],memory=<names>,optional=<names>,ignored=<names>,
///         data=<names>,reset=<names>,mem=<n>]           (the last group: a refine row only)
/// ```
///
/// The port and data-input names are in clear, like the boundary-only conjuncts: whether a row
/// observed the ports a client needs is read from the row, not taken on the claimant's word.
fn iface(
    rf: &Refinement<'_>,
    plan: &Plan,
    d: &RDigests,
    refine: bool,
    sys_init: Option<&str>,
    (system, description): (bool, Option<&SystemDescription>),
) -> String {
    let mut parts = vec![format!("K={}", if refine { plan.k } else { 1 })];
    parts.push(format!("boundary={}", set_digest(&d.boundary)));
    let mut bonly: Vec<(&str, &String)> = rf
        .boundary
        .iter()
        .map(|n| n.name.as_str())
        .zip(&d.boundary)
        .collect();
    bonly.sort();
    parts.push(format!(
        "bonly={}",
        bonly
            .iter()
            .map(|(n, h)| format!("{n}:{h}"))
            .collect::<Vec<_>>()
            .join("+")
    ));
    // A system with no reset pin may have no invariant, and says so (VER04y 6.1).
    parts.push(if system && d.inv.is_empty() {
        "inv=none".to_string()
    } else {
        format!("inv={}", set_digest(&d.inv))
    });
    parts.push(format!("abs={}", d.abs));
    parts.push(format!("rst={}", d.rst));
    parts.extend(d.env.iter().map(|e| format!("env={e}")));
    parts.push(format!("init={}", d.init));
    parts.push(format!("mach={}", machine_digest(rf, plan, d)));
    // Only a machine that has an `A.inv` says so, and only the `init` row of a system with an
    // `I.init` carries its digest: every older row is byte for byte what it was.
    if let Some(h) = &d.spec_inv {
        parts.push(format!("ainv={h}"));
    }
    if let Some(h) = sys_init {
        parts.push(format!("iinit={h}"));
    }
    if refine {
        parts.push(format!("ext={}", d.ext));
        parts.push(format!("done={}", d.done));
        if !plan.obs.is_empty() {
            parts.push(format!("obs={}", d.obs));
        }
        parts.push(format!("memory={}", port_list(rf, PortClass::Memory)));
        parts.push(format!("optional={}", port_list(rf, PortClass::Optional)));
        parts.push(format!("ignored={}", port_list(rf, PortClass::Ignored)));
        let mut data: Vec<&str> = rf.data_inputs.iter().map(String::as_str).collect();
        data.sort_unstable();
        parts.push(format!("data={}", data.join("+")));
        // The pins `Rst` may read, in clear: the row carries only the digest of `Rst`, so
        // this list is how a consumer learns which pins "not in reset" can depend on.
        let mut reset: Vec<&str> = rf.reset_inputs.iter().map(String::as_str).collect();
        reset.sort_unstable();
        parts.push(format!("reset={}", reset.join("+")));
        parts.push(format!(
            "mem={}",
            plan.obs.iter().filter(|p| p.memory).count()
        ));
    }
    if let Some(s) = description {
        parts.push(format!("impl={}", s.impl_machine));
        parts.push(format!("spec={}", s.spec_machine));
        parts.push(format!("layout={}", s.layout));
        parts.push(if s.shared.is_empty() {
            "shared=none".to_string()
        } else {
            format!("shared={}", s.shared.join("+"))
        });
    }
    parts.join(",")
}

/// The `spec` digest: the model source and everything about the claim that is not a predicate.
/// Every name is length-prefixed, so two different claims cannot hash the same bytes.
fn spec_digest(rf: &Refinement<'_>, plan: &Plan, refine: bool) -> String {
    let mut bytes = Vec::new();
    lp(&mut bytes, "spec 2");
    lp(&mut bytes, &rf.source);
    for (d, _) in &plan.fields {
        lp(&mut bytes, "field");
        lp(&mut bytes, &d.name);
        lp(&mut bytes, &d.width.to_string());
    }
    for c in &plan.cases {
        lp(&mut bytes, "case");
        lp(&mut bytes, c);
    }
    if refine {
        lp(&mut bytes, "K");
        lp(&mut bytes, &plan.k.to_string());
        for (name, class) in &rf.ports {
            let c = match class {
                PortClass::Memory => "memory",
                PortClass::Optional => "optional",
                PortClass::Ignored => "ignored",
            };
            lp(&mut bytes, "port");
            lp(&mut bytes, name);
            lp(&mut bytes, c);
        }
        for n in &rf.data_inputs {
            lp(&mut bytes, "data");
            lp(&mut bytes, n);
        }
        for n in &rf.reset_inputs {
            lp(&mut bytes, "reset-input");
            lp(&mut bytes, n);
        }
    }
    sha256_hex(&bytes)
}

/// Prove a `refine` claim or the second form of a `reset` claim over a netlist: every gate,
/// fail closed. The netlist path of [`prove_over`]; the checks that come before the netlist is
/// touched (a refinement is attached, the citations have the netlist's shape) run first, as
/// they always did.
pub(crate) fn prove_refine(
    claim: &Claim<'_>,
    net: &hnl_flat::FlatNetlist,
    limits: &Limits,
) -> Result<Report, Failure> {
    claim_refinement(claim)?;
    check_citations(claim, true)?;
    let sys = NetlistSystem::new(net)?;
    prove_over(claim, &sys, limits)
}

fn claim_refinement<'c, 'a>(claim: &'c Claim<'a>) -> Result<&'c Refinement<'a>, Failure> {
    claim.refinement.ok_or_else(|| {
        hw(
            Code::Hw10,
            "the second form of the reset claim (Boundary, Inv and Init_A, VER18 5.3) is stated over the edges of a refinement; this claim has none (use Claim::reset_second_form_of)",
        )
    })
}

/// The citations a claim must carry, by the system's rule. A netlist `refine` claim cites an
/// invariant claim and a second-form reset claim and the second form cites neither; a system
/// with no reset pin has neither claim to cite (its `init` row is emitted by the driver).
fn check_citations(claim: &Claim<'_>, requires_reset: bool) -> Result<(), Failure> {
    let refine = claim.kind == Kind::Refine;
    let (inv, rst) = (claim.inv_id.is_some(), claim.reset.is_some());
    if requires_reset {
        if !((refine & inv & rst) | (!refine & !inv & !rst)) {
            return Err(hw(
                Code::Hw10,
                "a refine claim cites an invariant claim and a second-form reset claim; the second form cites nothing",
            ));
        }
    } else if !refine {
        return Err(hw(
            Code::Hw10,
            "the second form of the reset claim belongs to a system with a reset pin; a system with none has an init row instead (VER04y 6.1)",
        ));
    } else if inv | rst {
        return Err(hw(
            Code::Hw10,
            "a refine claim over a system with no reset pin cites no claim: its init row is emitted by the driver (VER04y 7.1)",
        ));
    }
    Ok(())
}

/// One proved obligation: its row and what is not committed.
struct Proved {
    row: Row,
    out: ObOut,
}

/// Plan, build, solve and control one obligation of `rf` in `form` over `sys`, and write its
/// row. `cites` are the ids of rows it rests on (the `init` row, for a system's refine row).
fn prove_form(
    claim: &Claim<'_>,
    rf: &Refinement<'_>,
    sys: &dyn TransitionSystem,
    form: Form,
    row_id: &str,
    (identity, cites): (&SystemIdentity, Vec<String>),
    limits: &Limits,
) -> Result<Proved, Failure> {
    let rules = sys.rules();
    let cut = sys.transition();
    let refine = form == Form::Refine;
    let plan = plan(rf, cut, rules.requires_reset, limits, form)?;
    let conjs = conj_list(form, &plan, rf.boundary.len(), rf.invs.len());
    let first = Rb::build(rf, &plan, form, cut, RMode::Real, limits)?;
    let (reference, sys_init) = (first.digests, first.sys_init);
    let ctx = Ctx {
        rf,
        plan: &plan,
        form,
        sys,
        limits,
        reference,
        conjs,
    };
    let out = run_obligation(&ctx, row_id)?;
    let map: &AbsMap = rf.abs.as_ref().ok_or_else(|| hw(Code::Hw10, "no abs"))?;
    let memory = plan.obs.iter().any(|p| p.memory);
    let induction = matches!(form, Form::InvBase | Form::InvStep);
    let description = sys.description();
    let label = if !rules.requires_reset {
        // A system that is not a netlist says so: the netlist labels would claim a netlist
        // (VER18 8.6; VER04y 7.5 for a document of machines).
        match (form, &description) {
            (Form::Init, _) => LABEL_INIT_SYSTEM.to_string(),
            (Form::InvBase | Form::InvStep, _) => LABEL_INDUCTION_SYSTEM.to_string(),
            (_, Some(d)) => label_warrant(!plan.obs.is_empty(), &d.shared),
            (_, None) => LABEL_REFINE_SYSTEM.to_string(),
        }
    } else if refine {
        if memory && rf.wrapped {
            LABEL_REFINE_WRAPPED.to_string()
        } else if memory {
            LABEL_REFINE_OBS.to_string()
        } else {
            LABEL_REFINE_NO_OBS.to_string()
        }
    } else {
        match out.collapse {
            None => LABEL_SAT_DRAT.to_string(),
            Some(r) => crate::labels::label_sat_collapsed(r),
        }
    };
    let row = Row {
        id: row_id.to_string(),
        netlist: identity.netlist.clone(),
        module: identity.module.clone(),
        module_sha: identity.module_sha.clone(),
        method: if induction {
            Method::Induction
        } else {
            Method::SatDrat
        },
        k: if induction {
            Some(1)
        } else {
            refine.then_some(plan.k as u32)
        },
        domain: "-".to_string(),
        cases: None,
        ands: Some(out.ands),
        vars: Some(out.vars),
        clauses: Some(out.clauses),
        cnf: Some(out.cnf.clone()),
        spec: spec_digest(rf, &plan, refine),
        abs: Some(sha256_hex(&map.canonical())),
        iface: Some(iface(
            rf,
            &plan,
            &ctx.reference,
            refine,
            sys_init.as_deref(),
            (!rules.requires_reset, description.as_ref()),
        )),
        inv: claim.inv_id.clone(),
        reset: claim.reset.clone(),
        env: rf.env.as_ref().map(|c| c.id.clone()),
        verdict: RowVerdict::Unsat,
        collapsed: out.collapse.map_or(Collapsed::No, Collapsed::Reason),
        control: [ControlKind::Sat, ControlKind::SatResetNetwork]
            [usize::from(out.control_is_reset_network)],
        control_index: Some(out.control_index),
        conj_controls: Some(out.conj),
        witness: true,
        diff_start: None,
        label,
        kind: Some(match form {
            Form::Refine => RowKind::Refine,
            Form::ResetSecondForm => RowKind::ResetSecondForm,
            Form::Init => RowKind::Init,
            Form::InvBase => RowKind::InvariantBase,
            Form::InvStep => RowKind::InvariantStep,
        }),
        bounded: None,
        cites,
        brick: None,
    };
    Ok(Proved { row, out })
}

/// Prove a `refine` claim (and, for a netlist, the second form of `reset`) over any
/// [`TransitionSystem`]: every gate, fail closed (VER04y 7.2).
///
/// ```text
///   system with a reset pin (a netlist)       one row: the claim id (refine, or second form)
///   system with I.init (no reset pin)         two rows: <id>/init, then <id>/refine, which cites it
/// ```
///
/// The `init` row is proved first and a failure stops the claim: a refinement is never
/// reported over initial states that were not shown to map.
pub(crate) fn prove_over(
    claim: &Claim<'_>,
    sys: &dyn TransitionSystem,
    limits: &Limits,
) -> Result<Report, Failure> {
    let refine = claim.kind == Kind::Refine;
    let rf = claim_refinement(claim)?;
    let rules = sys.rules();
    check_citations(claim, rules.requires_reset)?;
    let identity = sys.identity()?;
    let engine = match sys.replay() {
        Some(r) => format!("the system's replay engine ({})", r.name()),
        None => "no second engine: the system's own transition graph, Aig::simulate".to_string(),
    };
    let notes = vec![
        format!("control and counterexample models replayed on the AIG evaluator, the concrete predicates and machine, and {engine}; the hardware-vm simulator is a later slice"),
        format!("claim {}", echo(&claim.id)),
    ];
    if rules.requires_reset {
        let form = if refine {
            Form::Refine
        } else {
            Form::ResetSecondForm
        };
        let p = prove_form(
            claim,
            rf,
            sys,
            form,
            &claim.id,
            (&identity, Vec::new()),
            limits,
        )?;
        let ev = RowEvidence {
            id: claim.id.clone(),
            evidence: p.out.evidence.clone(),
            control: p.out.control.clone(),
            survivors: p.out.survivors.clone(),
        };
        return Ok(Report {
            rows: vec![p.row],
            uncommitted: Uncommitted {
                evidence: p.out.evidence,
                control: p.out.control,
                survivors: p.out.survivors,
                notes,
                rows: vec![ev],
            },
            calibration: None,
        });
    }
    // A system with no reset pin: `inv/base` and `inv/step` (when the claim has an `Inv`),
    // then `init`, then `refine` citing them.
    let init_id = format!("{}/init", claim.id);
    let refine_id = format!("{}/refine", claim.id);
    let base_id = format!("{}/inv/base", claim.id);
    let step_id = format!("{}/inv/step", claim.id);
    let inductive = !rf.invs.is_empty();
    for id in [&init_id, &refine_id, &base_id, &step_id] {
        id_token("a claim id", id)?;
    }
    // A bad identity fails here, not when the first row is printed.
    id_token("a module name", &identity.module)?;
    crate::receipt::system_id("a netlist digest", &identity.netlist)?;
    crate::receipt::system_id("a module digest", &identity.module_sha)?;
    if let Some(d) = sys.description() {
        description_grammar(&d)?;
    }
    // VER04y 7.4: vacuity is asked BEFORE any obligation is solved, so a claim with a dead
    // premise says so and never reports a refutation that the same defect caused.
    for form in [Form::Init, Form::Refine] {
        check_vacuity(rf, sys, form, limits)?;
    }
    let mut proved: Vec<(String, Proved)> = Vec::new();
    let mut cites = Vec::new();
    let mut forms = Vec::new();
    if inductive {
        forms.push((Form::InvBase, base_id.clone()));
        forms.push((Form::InvStep, step_id.clone()));
    }
    forms.push((Form::Init, init_id.clone()));
    for (form, id) in forms {
        let p = prove_form(claim, rf, sys, form, &id, (&identity, Vec::new()), limits)?;
        proved.push((id, p));
    }
    cites.push(init_id);
    if inductive {
        cites.extend([base_id, step_id]);
    }
    let step = prove_form(
        claim,
        rf,
        sys,
        Form::Refine,
        &refine_id,
        (&identity, cites),
        limits,
    )?;
    proved.push((refine_id, step));
    let rows_ev: Vec<RowEvidence> = proved
        .iter()
        .map(|(id, p)| RowEvidence {
            id: id.clone(),
            evidence: p.out.evidence.clone(),
            control: p.out.control.clone(),
            survivors: p.out.survivors.clone(),
        })
        .collect();
    // As for an invariant claim: the first row's evidence, the rest in `rows`.
    let first = rows_ev
        .first()
        .cloned()
        .ok_or_else(|| Failure::Internal("a claim with no row".to_string()))?;
    Ok(Report {
        rows: proved.into_iter().map(|(_, p)| p.row).collect(),
        uncommitted: Uncommitted {
            evidence: first.evidence,
            control: first.control,
            survivors: first.survivors,
            notes,
            rows: rows_ev,
        },
        calibration: None,
    })
}

/// The names a system puts in its rows are tokens: they cannot forge a part of the `iface`.
fn description_grammar(d: &SystemDescription) -> Result<(), Failure> {
    for name in [&d.impl_machine, &d.spec_machine]
        .into_iter()
        .chain(&d.shared)
    {
        id_token("a machine or model name", name)?;
        if name.contains(['.', '/', '-']) {
            return Err(hw(
                Code::Hw10,
                "a machine or model name is not an identifier",
            ));
        }
    }
    let hex = d.layout.len() == 64
        && d.layout
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !hex || !d.shared.windows(2).all(|w| w[0] < w[1]) {
        return Err(hw(
            Code::Hw10,
            "a system's layout digest is 64 hex digits and its shared models are sorted",
        ));
    }
    Ok(())
}

/// The non-vacuity witnesses of the obligation of `form`, on their own.
fn check_vacuity(
    rf: &Refinement<'_>,
    sys: &dyn TransitionSystem,
    form: Form,
    limits: &Limits,
) -> Result<(), Failure> {
    let cut = sys.transition();
    let plan = plan(rf, cut, false, limits, form)?;
    let rb = Rb::build(rf, &plan, form, cut, RMode::Real, limits)?;
    let ctx = Ctx {
        rf,
        plan: &plan,
        form,
        sys,
        limits,
        reference: rb.digests.clone(),
        conjs: conj_list(form, &plan, rf.boundary.len(), rf.invs.len()),
    };
    nonvacuity(&ctx, &rb)
}

// Silence an unused import on the `Constraint` alias used only by the doc.
#[allow(dead_code)]
type _Unused<'a> = Constraint<'a>;

/// The solver-only check of a `refine` claim (or the second form of `reset`) on `net`, for
/// mutation adequacy (VER18 7.6): the same plan and miter as [`prove_form`], solved with no
/// proof, no witnesses and no controls. SAT is replayed by the same `counterexample` code as a
/// real obligation (concrete predicates, machine and the cycle model); UNSAT is "still holds".
pub(crate) fn light_refine(
    claim: &Claim<'_>,
    net: &hnl_flat::FlatNetlist,
    limits: &Limits,
) -> crate::adequacy::Full {
    use crate::adequacy::Full;
    let run = || -> Result<Full, Failure> {
        let rf = claim_refinement(claim)?;
        check_citations(claim, true)?;
        let sys = NetlistSystem::new(net)?;
        let rules = sys.rules();
        let cut = sys.transition();
        let form = if claim.kind == Kind::Refine {
            Form::Refine
        } else {
            Form::ResetSecondForm
        };
        let plan = plan(rf, cut, rules.requires_reset, limits, form)?;
        let conjs = conj_list(form, &plan, rf.boundary.len(), rf.invs.len());
        let rb = Rb::build(rf, &plan, form, cut, RMode::Real, limits)?;
        let ctx = Ctx {
            rf,
            plan: &plan,
            form,
            sys: &sys,
            limits,
            reference: rb.digests.clone(),
            conjs,
        };
        let enc = rb.encode();
        check_checker_size(&enc.cnf)?;
        match solve_cnf(&enc.cnf, limits.max_conflicts, false).verdict {
            Verdict::Unsat => Ok(Full::Holds),
            Verdict::Unknown => Ok(Full::Unknown("the conflict budget ran out".to_string())),
            Verdict::Sat(model) => Ok(match counterexample(&ctx, &rb, &enc, &model, &claim.id) {
                Failure::Counterexample(_) => Full::Killed,
                other => Full::Unknown(other.to_string()),
            }),
        }
    };
    run().unwrap_or_else(|e| Full::Unknown(e.to_string()))
}

/// The `spec` digest the rows of a `refine` claim (or the second form of `reset`) print, derived
/// without proving: the same plan, the same function, so a reader can match it with the row.
pub(crate) fn claim_spec_digest(
    claim: &Claim<'_>,
    net: &hnl_flat::FlatNetlist,
    limits: &Limits,
) -> Result<String, Failure> {
    let rf = claim_refinement(claim)?;
    let sys = NetlistSystem::new(net)?;
    let rules = sys.rules();
    let cut = sys.transition();
    let form = if claim.kind == Kind::Refine {
        Form::Refine
    } else {
        Form::ResetSecondForm
    };
    let plan = plan(rf, cut, rules.requires_reset, limits, form)?;
    Ok(spec_digest(rf, &plan, claim.kind == Kind::Refine))
}

/// The non-vacuity witnesses of a `refine` claim (or second-form `reset`), by name: for each,
/// whether it is satisfiable, with the model replayed on the graph (VER18 7.6.4 `start-set`).
/// The engine already requires every witness before it writes a refine row; this reports them.
/// `Ok` is the list in witness order; an unsatisfiable witness is reported `false`, not an error.
pub(crate) fn start_set(
    claim: &Claim<'_>,
    net: &hnl_flat::FlatNetlist,
    limits: &Limits,
) -> Result<Vec<(String, bool)>, Failure> {
    let rf = claim_refinement(claim)?;
    let sys = NetlistSystem::new(net)?;
    let rules = sys.rules();
    let cut = sys.transition();
    let form = if claim.kind == Kind::Refine {
        Form::Refine
    } else {
        Form::ResetSecondForm
    };
    let plan = plan(rf, cut, rules.requires_reset, limits, form)?;
    let rb = Rb::build(rf, &plan, form, cut, RMode::Real, limits)?;
    let mut out = Vec::new();
    for (role, edges) in rb.witnesses.iter().chain(&rb.clock_report) {
        let enc = rb.encode_edges(edges);
        check_checker_size(&enc.cnf)?;
        let name = role.name(&plan.cases);
        match solve_cnf(&enc.cnf, limits.max_conflicts, false).verdict {
            Verdict::Unknown => {
                return Err(hw(
                    Code::Hw05,
                    "no verdict: the conflict budget ran out checking a start-set witness",
                ))
            }
            Verdict::Unsat => out.push((name, false)),
            Verdict::Sat(model) => {
                let pt = rb.decode(&enc, &model);
                let all = rb.assignment(&pt);
                let holds = model_satisfies(&enc.cnf, &model)
                    && edges.iter().all(|&e| rb.aig.eval(e, &all));
                if !holds {
                    return Err(Failure::Internal(
                        "a start-set witness model does not satisfy its constraints when replayed"
                            .to_string(),
                    ));
                }
                out.push((name, true));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mutate::Mutation;
    use crate::system::candidate;
    use hnl_aig::import;
    use hnl_builder::NetlistBuilder;
    use hnl_flat::FlatNetlist;

    fn design(extra_input: bool) -> FlatNetlist {
        let mut b = NetlistBuilder::new("d");
        let clk = b.input_bit("clk");
        let a = b.input_bit("a");
        if extra_input {
            let _ = b.input_bit("extra");
        }
        let q = b.wire("q");
        let n = b.and(q, a);
        b.dff_into(n, clk, q);
        b.output_sig("o", q);
        hnl_flat::from_netlist(&b.finish().unwrap()).unwrap()
    }

    /// No list the builder makes pairs a conjunct with the wrong obligation; if one ever did,
    /// it must read as violated, never as nothing to violate.
    #[test]
    fn a_conjunct_of_the_wrong_obligation_is_a_violation() {
        let mut d = crate::domain::Concrete::new();
        let empty = Frame {
            k: 0,
            bnd: vec![Vec::new()],
            inv: vec![Vec::new()],
            done: Vec::new(),
            abs: Vec::new(),
            step: Vec::new(),
            obs: Vec::new(),
            out: Vec::new(),
            init: None,
            spec_inv: None,
        };
        let g = guards(&mut d, &[]);
        for flipped in [false, true] {
            // Violated in the obligation; never "holds" in a flipped control.
            let violated = d.constant(1, u128::from(!flipped));
            let v = refine_conj_bad(&mut d, &empty, &g, Conj::Init, flipped);
            assert_eq!(v, violated);
            let v = refine_conj_bad(&mut d, &empty, &g, Conj::SpecInv, flipped);
            assert_eq!(v, violated);
            for c in [
                Conj::Done,
                Conj::Mid,
                Conj::Field(0),
                Conj::Port(0),
                Conj::Init,
                Conj::SpecInv,
            ] {
                let v = state_conj_bad(&mut d, &empty, 0, c, flipped);
                assert_eq!(v, violated);
            }
        }
    }

    // ---- the four structural checks of `Rb::build` (VER18 5.6, INFO hardening) ----------
    //
    // A claimant's `Machine` is generic over `BvDomain`, which only appends AND nodes, so no
    // public machine can reach these refusals. `MachineObj` is crate-private and `Symbolic`
    // exposes `aig_mut` to the crate, so a hostile one can: it is the builder's own check of
    // what it is about to trust, and it is tested the way `Ob::build`'s is.

    use crate::claim::{Pred, SpecIo};
    use crate::domain::BvDomain;
    use crate::refine::{Machine, R};

    /// A one-field machine that holds its state; it observes nothing.
    struct Holder;
    impl Machine for Holder {
        fn fields(&self) -> Vec<FieldDef> {
            vec![FieldDef::new("x", 1)]
        }
        fn step<D: BvDomain>(
            &self,
            _: &mut D,
            a: &[D::V],
            _: &[D::V],
        ) -> Result<Vec<D::V>, String> {
            Ok(a.to_vec())
        }
        fn init<D: BvDomain>(&self, d: &mut D, _: &[D::V]) -> Result<D::V, String> {
            Ok(d.constant(1, 1))
        }
        fn ext<D: BvDomain>(
            &self,
            _: &mut D,
            _: usize,
            _: &[SpecIo<D::V>],
        ) -> Result<Vec<D::V>, String> {
            Ok(Vec::new())
        }
        fn done<D: BvDomain>(
            &self,
            d: &mut D,
            _: usize,
            _: &[D::V],
            _: &[SpecIo<D::V>],
        ) -> Result<D::V, String> {
            Ok(d.constant(1, 1))
        }
        fn obs<D: BvDomain>(
            &self,
            _: &mut D,
            _: usize,
            _: &[D::V],
            _: &[SpecIo<D::V>],
        ) -> Result<Vec<D::V>, String> {
            Ok(Vec::new())
        }
    }

    /// A constant predicate (state-only and input-only at once).
    struct Const(u128);
    impl Pred for Const {
        fn eval<D: BvDomain>(&self, d: &mut D, _: &SpecIo<D::V>) -> D::V {
            d.constant(1, self.0)
        }
    }

    /// What the hostile `Init_A` does to the graph.
    #[derive(Clone, Copy)]
    enum Tamper {
        ExtraVariable,
        ReplaceGraph,
        ForeignEdge,
        UnorderedNode,
    }

    /// [`Holder`], except that `Init_A` tampers with the symbolic domain.
    struct Hostile(Tamper);
    impl MachineObj for Hostile {
        fn fields(&self) -> Vec<FieldDef> {
            Machine::fields(&Holder)
        }
        fn cases(&self) -> Vec<String> {
            Vec::new()
        }
        fn step_s(&self, d: &mut Symbolic, a: &[BitVec], e: &[BitVec]) -> R<Vec<BitVec>> {
            Machine::step(&Holder, d, a, e)
        }
        fn step_c(&self, d: &mut Concrete, a: &[Lanes], e: &[Lanes]) -> R<Vec<Lanes>> {
            Machine::step(&Holder, d, a, e)
        }
        fn init_s(&self, d: &mut Symbolic, _: &[BitVec]) -> R<BitVec> {
            // A graph with more nodes than the miter's, whose edges are therefore foreign.
            let mut other = d.aig().clone();
            let (x, y) = (other.input(), other.input());
            let far = other.and(x, y);
            Ok(match self.0 {
                Tamper::ExtraVariable => {
                    let e = d.aig_mut().input();
                    BitVec { bits: vec![e] }
                }
                Tamper::ReplaceGraph => {
                    let mut g = Aig::new();
                    let a = g.input();
                    g.input();
                    *d.aig_mut() = g;
                    BitVec { bits: vec![a] }
                }
                Tamper::ForeignEdge => BitVec { bits: vec![far] },
                Tamper::UnorderedNode => {
                    // An AND whose operand is an edge past the node table.
                    let bad = d.aig_mut().and(far, x);
                    BitVec { bits: vec![bad] }
                }
            })
        }
        fn init_c(&self, d: &mut Concrete, a: &[Lanes]) -> R<Lanes> {
            Machine::init(&Holder, d, a)
        }
        fn ext_s(&self, d: &mut Symbolic, k: usize, i: &[SpecIo<BitVec>]) -> R<Vec<BitVec>> {
            Machine::ext(&Holder, d, k, i)
        }
        fn ext_c(&self, d: &mut Concrete, k: usize, i: &[SpecIo<Lanes>]) -> R<Vec<Lanes>> {
            Machine::ext(&Holder, d, k, i)
        }
        fn done_s(
            &self,
            d: &mut Symbolic,
            k: usize,
            a: &[BitVec],
            i: &[SpecIo<BitVec>],
        ) -> R<BitVec> {
            Machine::done(&Holder, d, k, a, i)
        }
        fn done_c(&self, d: &mut Concrete, k: usize, a: &[Lanes], i: &[SpecIo<Lanes>]) -> R<Lanes> {
            Machine::done(&Holder, d, k, a, i)
        }
        fn obs_s(
            &self,
            d: &mut Symbolic,
            k: usize,
            a: &[BitVec],
            i: &[SpecIo<BitVec>],
        ) -> R<Vec<BitVec>> {
            Machine::obs(&Holder, d, k, a, i)
        }
        fn obs_c(
            &self,
            d: &mut Concrete,
            k: usize,
            a: &[Lanes],
            i: &[SpecIo<Lanes>],
        ) -> R<Vec<Lanes>> {
            Machine::obs(&Holder, d, k, a, i)
        }
        fn case_s(
            &self,
            d: &mut Symbolic,
            j: usize,
            a: &[BitVec],
            i: &[SpecIo<BitVec>],
        ) -> R<BitVec> {
            Machine::case(&Holder, d, j, a, i)
        }
        fn case_c(&self, d: &mut Concrete, j: usize, a: &[Lanes], i: &[SpecIo<Lanes>]) -> R<Lanes> {
            Machine::case(&Holder, d, j, a, i)
        }
    }

    #[test]
    fn a_machine_that_tampers_with_the_graph_is_hw10_in_the_obligation_builder() {
        let net = design(false);
        let system = NetlistSystem::new(&net).unwrap();
        let cut = system.transition();
        let lim = Limits::default();
        let (one, zero) = (Const(1), Const(0));
        let rf = Refinement::new(&Holder, "holder", 1)
            .abs(AbsMap::new().field("x", &[0]))
            .boundary("b", &one)
            .inv(&one)
            .rst(&zero)
            .ignore_output("o");
        let pl = plan(&rf, cut, true, &lim, Form::Refine).unwrap();
        // The honest machine builds.
        assert!(Rb::build(&rf, &pl, Form::Refine, cut, RMode::Real, &lim).is_ok());
        for (t, needle) in [
            (Tamper::ExtraVariable, "free variables"),
            (Tamper::ReplaceGraph, "replaced the netlist's part"),
            (Tamper::ForeignEdge, "not a node of the obligation's graph"),
            (
                Tamper::UnorderedNode,
                "not a node of the obligation's graph",
            ),
        ] {
            let hostile = Hostile(t);
            let mut bad = Refinement::new(&Holder, "holder", 1)
                .abs(AbsMap::new().field("x", &[0]))
                .boundary("b", &one)
                .inv(&one)
                .rst(&zero)
                .ignore_output("o");
            bad.machine = &hostile;
            let e = Rb::build(&bad, &pl, Form::Refine, cut, RMode::Real, &lim)
                .err()
                .expect("the tampering is refused");
            assert_eq!(e.code(), Some(Code::Hw10), "{e}");
            assert!(e.to_string().contains(needle), "{e}");
        }
    }
    /// A first-kill candidate that is not an edit of the netlist, or that changes its
    /// interface, is an internal error, not a candidate that is left out.
    #[test]
    fn a_candidate_that_is_no_valid_edit_is_refused_as_internal() {
        let net = design(false);
        let cut = import(&net).unwrap();
        let good = Mutation::Sibling {
            cell: 0,
            to: hnl_flat::CellKind::Or2,
        };
        assert!(candidate(0, &good, &net, &cut).is_ok());
        let nowhere = Mutation::Sibling {
            cell: 9999,
            to: hnl_flat::CellKind::Or2,
        };
        let e = candidate(3, &nowhere, &net, &cut).unwrap_err();
        assert!(
            matches!(&e, Failure::Internal(m) if m.contains("candidate 3")),
            "{e}"
        );
        // The expected interface is another design's.
        let other = import(&design(true)).unwrap();
        let e = candidate(0, &good, &net, &other).unwrap_err();
        assert!(
            matches!(&e, Failure::Internal(m) if m.contains("changed the interface")),
            "{e}"
        );
    }
    /// The defaults a machine inherits (`case`, `has_inv`, `inv`), in both object forms, and
    /// the accessors a netlist system and its graph answer with.
    #[test]
    fn machine_defaults_and_system_accessors() {
        use crate::system::{CutShape, Replay, TransitionSystem};
        let mut sym = Symbolic::new(Aig::new(), 1000);
        let mut con = Concrete::new();
        let io = SpecIo {
            inputs: Vec::new(),
            state: BitVec { bits: Vec::new() },
        };
        assert!(Machine::case(&Holder, &mut sym, 0, &[], &[io]).is_ok());
        assert!(Machine::inv(&Holder, &mut sym, &[]).is_ok());
        assert!(!Machine::has_inv(&Holder));
        let hostile = Hostile(Tamper::ExtraVariable);
        assert!(!MachineObj::has_inv(&hostile));
        assert!(hostile.inv_s(&mut sym, &[]).is_ok());
        assert!(hostile.inv_c(&mut con, &[]).is_ok());

        let net = design(false);
        let system = NetlistSystem::new(&net).unwrap();
        assert_eq!(system.netlist().flops.len(), net.flops.len());
        let t = system.transition();
        assert!(system.identity().is_ok());
        // Both graph shapes answer the same accessors.
        let cut = import(&net).unwrap();
        assert_eq!(CutShape::s(t).len(), CutShape::s(&cut).len());
        assert_eq!(
            CutShape::output_ports(&cut).len(),
            CutShape::output_ports(t).len()
        );
        // A netlist has no I.init, and the graph evaluator refuses bad lengths.
        let r: &dyn Replay = &system;
        assert!(matches!(r.init(&[]), Err(Failure::Internal(_))));
        assert!(matches!(t.init_at(&[]), Err(Failure::Internal(_))));
        // With an I.init, a state of the wrong length is an internal error, not a panic.
        let mut g = Aig::new();
        let (i, s) = (g.input(), g.input());
        let port = |n: &str, e| hnl_aig::Port {
            name: n.to_string(),
            bits: BitVec { bits: vec![e] },
            clock_bit: None,
        };
        let with_init = Transition::from_parts(crate::system::TransitionParts {
            aig: g,
            i: vec![i],
            s: vec![s],
            d: vec![s],
            o: vec![s],
            input_ports: vec![port("i", i)],
            output_ports: vec![port("o", s)],
            init: Some(!s),
        })
        .unwrap();
        assert!(matches!(with_init.init_at(&[]), Err(Failure::Internal(_))));
        assert!(with_init.init_at(&[false]).unwrap());
        assert!(matches!(t.run(&[], &[]), Err(Failure::Internal(_))));
        let zeros = vec![false; CutShape::s(t).len()];
        assert!(matches!(
            t.run(&zeros, &[vec![]]),
            Err(Failure::Internal(_))
        ));
        assert!(t.run(&zeros, &[]).is_ok());
    }
}
