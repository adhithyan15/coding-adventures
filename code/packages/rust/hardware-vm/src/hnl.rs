//! # HNL simulator — cycle-accurate gates and flip-flops
//!
//! [`HnlSimulator`] executes a [`gate_netlist_format::Netlist`] (the gate-level
//! output of synthesis) one clock edge at a time.  [`HnlSimulator64`] is the
//! same engine running **64 independent simulations at once** (one per bit of
//! a `u64`), which is how random-stimulus testing of a block becomes cheap.
//!
//! Reference semantics: the Python `HnlSimulator` and `code/specs/hardware-vm.md`
//! ("HNL front end" and "Rust HNL simulator").
//!
//! ## Pipeline
//!
//! ```text
//! Netlist --flatten()--> flat netlist --validate()--> levelize --> run
//!   (hierarchy)           (R8/R9/R10 hold)            (sort once)
//! ```
//!
//! ## Levelization
//!
//! Combinational cells are sorted **once**, at construction, so that every
//! cell comes after the cells that feed it.  Evaluating in that order computes
//! every net exactly once per settle, with no event queue.  A flip-flop's `Q`
//! is a *source* (like an input port): the feedback edge through the flop is
//! cut, which is why validation rule R10 guarantees the rest is a DAG.
//!
//! ```text
//!   a ──┐                level 0: a, b, c, Q   (ports and flop outputs)
//!       AND2 ── t ──┐    level 1: AND2        (reads only level 0)
//!   b ──┘           XOR2 ── y     level 2: XOR2   (reads t and c)
//!   c ──────────────┘
//! ```
//!
//! Evaluation order `AND2, XOR2` is valid; `XOR2, AND2` would read a stale `t`.
//!
//! ## Why flip-flops update in two phases
//!
//! ```text
//!   in ─▶ [A] ─▶ [B] ─▶ out        both clocked by the same CLK
//!
//!   edge #       1       2
//!   in      1   1   1   0   0
//!   A.Q     0   1   1   0   0    (A copies `in` at each edge)
//!   B.Q     0   0   1   1   0    (B copies A's OLD value: one stage per edge)
//! ```
//!
//! If A updated first, B would then see A's *new* value and the bit would race
//! through both stages at edge #1.  So at an edge: **phase 1** every flop
//! samples `D` (nothing changes); **phase 2** all `Q`s update together.
//!
//! ## Asynchronous reset / set
//!
//! `R` and `S` are active-high and *level sensitive*: they act whenever they
//! are 1, edge or not.  Priority is R over S over D:
//!
//! ```text
//!   R S  rising CLK │ Q after
//!   ────────────────┼─────────────────────
//!   1 x      x      │ 0         (reset wins)
//!   0 1      x      │ 1         (set)
//!   0 0      yes    │ D (as sampled before the edge)
//!   0 0      no     │ Q (hold)
//! ```
//!
//! After every change the simulator re-evaluates the logic and re-applies
//! R/S until nothing moves (R/S only *force* `Q`, so this converges quickly;
//! a hard bound turns pathological feedback into [`HnlError::Unstable`]).
//!
//! ## Clocking restriction
//!
//! Every flop's `CLK` must be wired **directly to a top-level input port**
//! (several clock ports are fine).  Gated or divided clocks are rejected with
//! [`HnlError::DerivedClock`].  This keeps the model sound: an edge can only
//! originate from [`HnlSimulatorG::set_input`] / [`HnlSimulatorG::tick`], so
//! "all flops on this clock sample, then all update" is exact.
//!
//! ## Other rules
//!
//! * All nets and flops power up at 0, then the logic settles (so `NOT(0)=1`,
//!   `CONST_1`, and async `S` already show up).  There is no X/Z state.
//! * `DLATCH`, `TBUF` and `INOUT` ports are rejected ([`HnlError::Unsupported`]).
//! * Multi-bit ports: bit `i` of the value is bit `i` of the port (LSB = 0).
//!   Ports wider than 64 bits cannot be read or set as a `u64`.
//! * Connection bit lists are used as net-bit indices; every builtin cell pin
//!   is 1 bit wide, so only `bits[0]` of a pin connection matters.  (Note
//!   `NetSlice::range(msb, lsb)` lists bits MSB-first, while the spec says
//!   `bits[i]` is pin bit `i`; this only matters for multi-bit pins, which do
//!   not exist on builtin cells.)

use std::collections::HashMap;
use std::fmt;
use std::ops::{BitAnd, BitOr, BitXor, Not};

use gate_netlist_format::{Direction, Instance, Netlist, NetlistError};

/// Everything that can go wrong building or driving an HNL simulator.
#[derive(Debug)]
pub enum HnlError {
    /// Flattening the hierarchy failed.
    Netlist(NetlistError),
    /// The flat netlist failed `validate()` (R8 multiple drivers, R9 undriven
    /// input, R10 combinational loop, ...).  Holds the report's errors.
    Invalid(Vec<String>),
    /// A cell type or port kind this simulator does not model.
    Unsupported(String),
    /// A flop's `CLK` is not driven directly by a top-level input port.
    DerivedClock { instance: String },
    /// Defensive: levelization found a loop even though validation passed.
    CombinationalLoop,
    /// Async R/S feedback did not reach a fixed point.
    Unstable,
    /// No such top-level port.
    UnknownPort(String),
    /// No such port or net.
    UnknownSignal(String),
    /// `set_input` on a port that is not an input.
    NotAnInput(String),
    /// The signal is wider than 64 bits, so it cannot be a `u64`.
    WidthTooLarge { name: String, width: u32 },
    /// The value does not fit in the port's width.
    ValueOverflow { port: String, value: u64, width: u32 },
    /// `tick` needs a 1-bit clock input port.
    BadClock(String),
    /// Lane index (or lane-vector length) out of range.
    BadLane(String),
}

impl fmt::Display for HnlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HnlError::Netlist(e) => write!(f, "flatten failed: {e}"),
            HnlError::Invalid(v) => write!(f, "netlist failed validation: {}", v.join("; ")),
            HnlError::Unsupported(m) => write!(f, "unsupported: {m}"),
            HnlError::DerivedClock { instance } => write!(
                f,
                "flip-flop {instance}: CLK must be driven directly by a top-level input port"
            ),
            HnlError::CombinationalLoop => write!(f, "combinational loop"),
            HnlError::Unstable => write!(f, "asynchronous reset/set did not settle"),
            HnlError::UnknownPort(p) => write!(f, "unknown port {p:?}"),
            HnlError::UnknownSignal(p) => write!(f, "unknown port or net {p:?}"),
            HnlError::NotAnInput(p) => write!(f, "{p:?} is not an input port"),
            HnlError::WidthTooLarge { name, width } => {
                write!(f, "{name:?} is {width} bits wide; at most 64 supported")
            }
            HnlError::ValueOverflow { port, value, width } => {
                write!(f, "value {value:#x} does not fit in {width}-bit port {port:?}")
            }
            HnlError::BadClock(m) => write!(f, "bad clock: {m}"),
            HnlError::BadLane(m) => write!(f, "bad lane: {m}"),
        }
    }
}

impl std::error::Error for HnlError {}

impl From<NetlistError> for HnlError {
    fn from(e: NetlistError) -> Self {
        HnlError::Netlist(e)
    }
}

/// One simulation "lane word": `bool` (a single simulation) or `u64`
/// (64 simulations side by side, bit `k` = lane `k`).
pub trait Lane:
    Copy
    + PartialEq
    + BitAnd<Output = Self>
    + BitOr<Output = Self>
    + BitXor<Output = Self>
    + Not<Output = Self>
{
    /// All lanes 0.
    const ZERO: Self;
    /// All lanes 1.
    const ONES: Self;
    /// Number of simulations in one word.
    const LANES: usize;
    /// Broadcast a bit to every lane.
    fn splat(b: bool) -> Self;
    /// Value of lane `k` (`k < LANES`).
    fn lane(self, k: usize) -> bool;
}

impl Lane for bool {
    const ZERO: Self = false;
    const ONES: Self = true;
    const LANES: usize = 1;
    fn splat(b: bool) -> Self {
        b
    }
    fn lane(self, _k: usize) -> bool {
        self
    }
}

impl Lane for u64 {
    const ZERO: Self = 0;
    const ONES: Self = !0;
    const LANES: usize = 64;
    fn splat(b: bool) -> Self {
        if b {
            !0
        } else {
            0
        }
    }
    fn lane(self, k: usize) -> bool {
        (self >> k) & 1 == 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Buf,
    Not,
    And,
    Or,
    Nand,
    Nor,
    Xor,
    Xnor,
    Mux2,
    Const0,
    Const1,
}

#[derive(Clone, Debug)]
struct Comb {
    kind: Kind,
    ins: [usize; 4],
    n: usize,
    out: usize,
}

#[derive(Clone, Debug)]
struct Flop {
    name: String,
    d: usize,
    clk: usize,
    q: usize,
    r: Option<usize>,
    s: Option<usize>,
}

#[derive(Clone, Debug)]
struct Sig {
    offset: usize,
    width: u32,
    dir: Option<Direction>,
}

fn comb_kind(ty: &str) -> Option<(Kind, usize)> {
    Some(match ty {
        "BUF" => (Kind::Buf, 1),
        "NOT" => (Kind::Not, 1),
        "MUX2" => (Kind::Mux2, 3),
        "CONST_0" => (Kind::Const0, 0),
        "CONST_1" => (Kind::Const1, 0),
        "AND2" => (Kind::And, 2),
        "AND3" => (Kind::And, 3),
        "AND4" => (Kind::And, 4),
        "OR2" => (Kind::Or, 2),
        "OR3" => (Kind::Or, 3),
        "OR4" => (Kind::Or, 4),
        "NAND2" => (Kind::Nand, 2),
        "NAND3" => (Kind::Nand, 3),
        "NAND4" => (Kind::Nand, 4),
        "NOR2" => (Kind::Nor, 2),
        "NOR3" => (Kind::Nor, 3),
        "NOR4" => (Kind::Nor, 4),
        "XOR2" => (Kind::Xor, 2),
        "XOR3" => (Kind::Xor, 3),
        "XNOR2" => (Kind::Xnor, 2),
        "XNOR3" => (Kind::Xnor, 3),
        _ => return None,
    })
}

const PIN_ORDER: [&str; 4] = ["A", "B", "C", "D"];

/// The simulator, generic over the lane word.  Use the aliases
/// [`HnlSimulator`] (one simulation) and [`HnlSimulator64`] (64 at once).
#[derive(Clone, Debug)]
pub struct HnlSimulatorG<L: Lane> {
    sigs: HashMap<String, Sig>,
    /// One lane word per net bit.
    vals: Vec<L>,
    comb: Vec<Comb>,
    flops: Vec<Flop>,
    /// Indices into `flops` that have an R or S pin.
    async_flops: Vec<usize>,
    /// Per signal bit: is it wired to some flop's CLK?
    is_clock: Vec<bool>,
}

/// One simulation.
pub type HnlSimulator = HnlSimulatorG<bool>;
/// 64 independent simulations sharing clock edges (see module docs).
pub type HnlSimulator64 = HnlSimulatorG<u64>;

fn is_flop(ty: &str) -> bool {
    matches!(ty, "DFF" | "DFF_R" | "DFF_S" | "DFF_RS")
}

impl<L: Lane> HnlSimulatorG<L> {
    /// Flatten, validate, levelize and power up `netlist`.
    pub fn new(netlist: &Netlist) -> Result<Self, HnlError> {
        let flat = netlist.flatten()?;
        let report = flat.validate();
        if !report.ok() {
            return Err(HnlError::Invalid(report.errors));
        }
        let module = flat
            .modules
            .get(&flat.top)
            .ok_or_else(|| HnlError::Netlist(NetlistError::UnknownTop(flat.top.clone())))?;

        let mut sigs = HashMap::new();
        let mut total = 0usize;
        for p in &module.ports {
            if p.direction == Direction::Inout {
                return Err(HnlError::Unsupported(format!("INOUT port {:?}", p.name)));
            }
            sigs.insert(
                p.name.clone(),
                Sig { offset: total, width: p.width, dir: Some(p.direction.clone()) },
            );
            total += p.width as usize;
        }
        for n in &module.nets {
            sigs.insert(n.name.clone(), Sig { offset: total, width: n.width, dir: None });
            total += n.width as usize;
        }

        let pin = |inst: &Instance, name: &str| -> Result<usize, HnlError> {
            let c = inst.connections.get(name).ok_or_else(|| {
                HnlError::Unsupported(format!("instance {}: pin {name} unconnected", inst.name))
            })?;
            let s = sigs.get(&c.net).ok_or_else(|| HnlError::UnknownSignal(c.net.clone()))?;
            let b = *c.bits.first().ok_or_else(|| {
                HnlError::Unsupported(format!("instance {}: empty connection on {name}", inst.name))
            })?;
            Ok(s.offset + b as usize)
        };

        let mut comb = Vec::new();
        let mut flops = Vec::new();
        for inst in &module.instances {
            let ty = inst.cell_type.as_str();
            if let Some((kind, n)) = comb_kind(ty) {
                let mut ins = [0usize; 4];
                if kind == Kind::Mux2 {
                    ins[0] = pin(inst, "A")?;
                    ins[1] = pin(inst, "B")?;
                    ins[2] = pin(inst, "S")?;
                } else {
                    for (i, p) in PIN_ORDER.iter().enumerate().take(n) {
                        ins[i] = pin(inst, p)?;
                    }
                }
                comb.push(Comb { kind, ins, n, out: pin(inst, "Y")? });
            } else if is_flop(ty) {
                let has_r = ty.ends_with("_R") || ty.ends_with("_RS");
                let has_s = ty.ends_with("_S") || ty.ends_with("_RS");
                let f = Flop {
                    name: inst.name.clone(),
                    d: pin(inst, "D")?,
                    clk: pin(inst, "CLK")?,
                    q: pin(inst, "Q")?,
                    r: if has_r { Some(pin(inst, "R")?) } else { None },
                    s: if has_s { Some(pin(inst, "S")?) } else { None },
                };
                // Clock restriction: CLK must be a bit of a top-level input.
                let direct = sigs.values().any(|s| {
                    s.dir == Some(Direction::Input)
                        && f.clk >= s.offset
                        && f.clk < s.offset + s.width as usize
                });
                if !direct {
                    return Err(HnlError::DerivedClock { instance: inst.name.clone() });
                }
                flops.push(f);
            } else {
                return Err(HnlError::Unsupported(format!(
                    "cell type {ty:?} (instance {})",
                    inst.name
                )));
            }
        }

        let mut is_clock = vec![false; total];
        for f in &flops {
            is_clock[f.clk] = true;
        }
        let comb = levelize(comb, total)?;
        let async_flops: Vec<usize> =
            (0..flops.len()).filter(|&i| flops[i].r.is_some() || flops[i].s.is_some()).collect();
        let mut sim = Self { sigs, vals: vec![L::ZERO; total], comb, flops, async_flops, is_clock };
        sim.settle()?;
        Ok(sim)
    }

    /// Number of combinational cells plus flip-flops.
    pub fn cell_count(&self) -> usize {
        self.comb.len() + self.flops.len()
    }

    /// Flattened instance names of all flip-flops, in a stable order (the
    /// order of the flat top module's instances).  `state()` and
    /// `load_state()` use this same order.
    pub fn flop_names(&self) -> Vec<&str> {
        self.flops.iter().map(|f| f.name.as_str()).collect()
    }

    /// Current `Q` of every flip-flop, in `flop_names()` order (one lane
    /// word each).
    pub fn state(&self) -> Vec<L> {
        self.flops.iter().map(|f| self.vals[f.q]).collect()
    }

    /// Set every flip-flop's `Q` (in `flop_names()` order), then settle.
    ///
    /// Asynchronous `R`/`S` still win: if a flop's `R` is asserted (in a lane)
    /// when the state is loaded, its effective `Q` is 0 there; else if `S` is
    /// asserted, 1 (R beats S).  Read `state()` back to see effective values.
    pub fn load_state(&mut self, state: &[L]) -> Result<(), HnlError> {
        if state.len() != self.flops.len() {
            return Err(HnlError::BadLane(format!(
                "state has {} entries, design has {} flops",
                state.len(),
                self.flops.len()
            )));
        }
        for (f, &v) in self.flops.iter().zip(state) {
            self.vals[f.q] = v;
        }
        self.settle()
    }

    /// Like `load_state`, from `(flop name, value)` pairs; flops not named
    /// keep their current `Q`.  Unknown names are an error.
    pub fn load_state_named(&mut self, state: &[(&str, L)]) -> Result<(), HnlError> {
        let mut staged = self.state();
        for &(name, v) in state {
            let i = self
                .flops
                .iter()
                .position(|f| f.name == name)
                .ok_or_else(|| HnlError::UnknownSignal(format!("flop {name}")))?;
            staged[i] = v;
        }
        self.load_state(&staged)
    }

    /// Number of flip-flops.
    pub fn flop_count(&self) -> usize {
        self.flops.len()
    }

    fn sig(&self, name: &str) -> Result<&Sig, HnlError> {
        self.sigs.get(name).ok_or_else(|| HnlError::UnknownSignal(name.to_string()))
    }

    /// Evaluate all combinational cells once, in levelized order.
    fn eval_comb(&mut self) {
        for c in &self.comb {
            let v = &self.vals;
            let i = |k: usize| v[c.ins[k]];
            let fold = |f: fn(L, L) -> L| (1..c.n).fold(i(0), |acc, k| f(acc, i(k)));
            let out = match c.kind {
                Kind::Buf => i(0),
                Kind::Not => !i(0),
                Kind::And => fold(|a, b| a & b),
                Kind::Or => fold(|a, b| a | b),
                Kind::Nand => !fold(|a, b| a & b),
                Kind::Nor => !fold(|a, b| a | b),
                Kind::Xor => fold(|a, b| a ^ b),
                Kind::Xnor => !fold(|a, b| a ^ b),
                // S ? B : A, lane-wise.
                Kind::Mux2 => (i(2) & i(1)) | (!i(2) & i(0)),
                Kind::Const0 => L::ZERO,
                Kind::Const1 => L::ONES,
            };
            self.vals[c.out] = out;
        }
    }

    /// Evaluate logic, apply async R/S, repeat until stable.
    fn settle(&mut self) -> Result<(), HnlError> {
        let limit = 4 * self.flops.len() + 16;
        for _ in 0..limit {
            self.eval_comb();
            let mut changed = false;
            for &fi in &self.async_flops {
                let f = &self.flops[fi];
                let r = f.r.map_or(L::ZERO, |x| self.vals[x]);
                let s = f.s.map_or(L::ZERO, |x| self.vals[x]);
                let q = self.vals[f.q];
                // R beats S: set bits, then clear reset bits.
                let nq = (q | s) & !r;
                if nq != q {
                    self.vals[f.q] = nq;
                    changed = true;
                }
            }
            if !changed {
                return Ok(());
            }
        }
        Err(HnlError::Unstable)
    }

    /// Drive input port `port` with per-bit lane words (`lanes[i]` = bit `i`),
    /// handling rising clock edges (two-phase update) and settling.
    pub fn set_input_lanes(&mut self, port: &str, lanes: &[L]) -> Result<(), HnlError> {
        let s = self.sig(port)?.clone();
        match s.dir {
            Some(Direction::Input) => {}
            Some(_) => return Err(HnlError::NotAnInput(port.to_string())),
            None => return Err(HnlError::UnknownPort(port.to_string())),
        }
        if lanes.len() != s.width as usize {
            return Err(HnlError::BadLane(format!(
                "port {port:?} has {} bits, got {} lane words",
                s.width,
                lanes.len()
            )));
        }
        let range = s.offset..s.offset + s.width as usize;
        // Phase 1: sample D for every flop whose clock rises.  The state is
        // settled here, so these are the pre-edge values.
        let mut updates: Vec<(usize, L)> = Vec::new();
        if range.clone().any(|b| self.is_clock[b]) {
            for f in &self.flops {
                if range.contains(&f.clk) {
                    let rise = lanes[f.clk - s.offset] & !self.vals[f.clk];
                    let q = self.vals[f.q];
                    updates.push((f.q, (self.vals[f.d] & rise) | (q & !rise)));
                }
            }
        }
        for (b, &l) in range.zip(lanes) {
            self.vals[b] = l;
        }
        // Phase 2: all Q update together.
        for (q, v) in updates {
            self.vals[q] = v;
        }
        self.settle()
    }

    /// Drive input `port` with the same `value` in every lane.
    pub fn set_input(&mut self, port: &str, value: u64) -> Result<(), HnlError> {
        let s = self.sig(port)?;
        if s.width > 64 {
            return Err(HnlError::WidthTooLarge { name: port.to_string(), width: s.width });
        }
        if s.width < 64 && value >> s.width != 0 {
            return Err(HnlError::ValueOverflow { port: port.to_string(), value, width: s.width });
        }
        let lanes: Vec<L> = (0..s.width).map(|i| L::splat((value >> i) & 1 == 1)).collect();
        self.set_input_lanes(port, &lanes)
    }

    /// One full clock cycle on 1-bit input `clk`: low, high (rising edge,
    /// two-phase update), low.
    pub fn tick(&mut self, clk: &str) -> Result<(), HnlError> {
        let s = self.sig(clk)?;
        if s.dir != Some(Direction::Input) || s.width != 1 {
            return Err(HnlError::BadClock(format!("{clk:?} is not a 1-bit input port")));
        }
        self.set_input(clk, 0)?;
        self.set_input(clk, 1)?;
        self.set_input(clk, 0)
    }

    /// Per-bit lane words of a port or net (`result[i]` = bit `i`).
    pub fn read_lanes(&self, name: &str) -> Result<Vec<L>, HnlError> {
        let s = self.sig(name)?;
        Ok(self.vals[s.offset..s.offset + s.width as usize].to_vec())
    }

    /// Value of lane `lane` of a port or net as an integer (LSB = bit 0).
    pub fn read_lane(&self, name: &str, lane: usize) -> Result<u64, HnlError> {
        if lane >= L::LANES {
            return Err(HnlError::BadLane(format!("lane {lane} >= {}", L::LANES)));
        }
        let s = self.sig(name)?;
        if s.width > 64 {
            return Err(HnlError::WidthTooLarge { name: name.to_string(), width: s.width });
        }
        let mut v = 0u64;
        for i in 0..s.width as usize {
            if self.vals[s.offset + i].lane(lane) {
                v |= 1 << i;
            }
        }
        Ok(v)
    }
}

impl HnlSimulatorG<bool> {
    /// Current value of a port or net (LSB = bit 0).
    pub fn read(&self, name: &str) -> Result<u64, HnlError> {
        self.read_lane(name, 0)
    }
}

/// Kahn's algorithm over combinational cells; sources are ports, undriven
/// nets and flop outputs.
fn levelize(cells: Vec<Comb>, total: usize) -> Result<Vec<Comb>, HnlError> {
    let mut driver: Vec<Option<usize>> = vec![None; total];
    for (i, c) in cells.iter().enumerate() {
        driver[c.out] = Some(i);
    }
    let mut indeg = vec![0usize; cells.len()];
    let mut fanout: Vec<Vec<usize>> = vec![Vec::new(); cells.len()];
    for (i, c) in cells.iter().enumerate() {
        for &inp in &c.ins[..c.n] {
            if let Some(d) = driver[inp] {
                indeg[i] += 1;
                fanout[d].push(i);
            }
        }
    }
    let mut ready: Vec<usize> = (0..cells.len()).filter(|&i| indeg[i] == 0).collect();
    let mut order = Vec::with_capacity(cells.len());
    while let Some(i) = ready.pop() {
        order.push(i);
        for &j in &fanout[i] {
            indeg[j] -= 1;
            if indeg[j] == 0 {
                ready.push(j);
            }
        }
    }
    if order.len() != cells.len() {
        return Err(HnlError::CombinationalLoop);
    }
    Ok(order.into_iter().map(|i| cells[i].clone()).collect())
}
