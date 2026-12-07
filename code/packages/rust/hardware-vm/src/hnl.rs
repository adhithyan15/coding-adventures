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
//! ### State-independent asynchronous controls (HNLF s1.4, VER18 s3.5)
//!
//! Every `R` and `S` pin must be a function of **constants and non-clock
//! primary inputs only**: its combinational fan-in cone may reach no flop `Q`
//! and no clock.  `new` computes this per signal (in levelized order) and
//! rejects any other design with [`HnlError::Unsupported`].
//!
//! Why: if `R`/`S` could depend on flop outputs, overriding one flop changes
//! another flop's `R`/`S`, and because set and reset are *sticky* the result
//! would depend on evaluation order (a transient value could latch).  With the
//! rule, the controls are fixed before any `Q` is touched, so the effective
//! state is a pure function (`q_eff = R ? 0 : S ? 1 : Q`) and `settle` is a
//! single pass:
//!
//! ```text
//!   evaluate logic -> q_eff for every flop (from that snapshot)
//!                  -> store -> evaluate logic again
//! ```
//!
//! The same masking is applied when a clock edge writes `Q`
//! (`nq = R ? 0 : S ? 1 : sampled D`, with `R`/`S` taken before the edge) and
//! when [`HnlSimulatorG::load_state`] stores a state, so a flop held in reset
//! never exposes `D` or a loaded value, not even for an instant.
//!
//! ## Clocking restriction
//!
//! Every flop's `CLK` must be wired **directly to a top-level input port**
//! (several clock ports are fine).  Gated or divided clocks are rejected with
//! [`HnlError::DerivedClock`].  This keeps the model sound: an edge can only
//! originate from [`HnlSimulatorG::set_input`] / [`HnlSimulatorG::tick`], so
//! "all flops on this clock sample, then all update" is exact.
//!
//! ## Resource budgets (untrusted netlists, untrusted callers)
//!
//! A netlist is untrusted input, so every cost the simulator adds on top of
//! what `gate-netlist-format` already admits is bounded and documented:
//!
//! | Cost | Bound |
//! |------|-------|
//! | memory | linear: one lane word per net bit (1 or 8 bytes), a few words per cell; the netlist itself is capped by `MAX_FLAT_BITS` / `MAX_FLAT_CELLS` |
//! | construction time | linear in cells + bits (hash lookups, Kahn levelization, one pass over the flops for the clock check) |
//! | one `settle` | exactly one pass plus at most one more logic evaluation: O(cells + flops), no iteration |
//! | `load_state_named` | linear in `flops + names` (a name index is built once) |
//!
//! Levelization and every other traversal here is iterative, so a
//! combinational chain a million cells deep costs heap, never stack.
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

/// Longest error message (in characters) [`HnlError`]'s `Display` produces.
pub const MAX_ERROR_CHARS: usize = 512;

/// Make text safe to print or log (CWE-117): every character outside printable
/// ASCII (`0x20..=0x7E`) becomes a `\u{..}` escape, so no control, bidi,
/// zero-width, line-separator, tag or other invisible character survives, and
/// the *output* is cut so it never exceeds [`MAX_ERROR_CHARS`] characters (the
/// final three being `...` when cut).  Port, net and flop names come from
/// untrusted documents and untrusted callers, and appear in error messages.
fn sanitize(s: &str) -> String {
    let budget = MAX_ERROR_CHARS - 3; // room for the "..." marker
    let mut out = String::with_capacity(s.len().min(MAX_ERROR_CHARS) + 8);
    let mut cut = 0; // longest prefix (at an escape boundary) within `budget`
    for c in s.chars() {
        if (' '..='~').contains(&c) {
            out.push(c);
        } else {
            out.extend(c.escape_unicode());
        }
        if out.len() <= budget {
            cut = out.len();
        }
        if out.len() > MAX_ERROR_CHARS {
            // Too long: stop reading (a 5 MB name costs only a prefix).
            out.truncate(cut);
            out.push_str("...");
            return out;
        }
    }
    out
}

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
    /// No such top-level port.
    UnknownPort(String),
    /// No such port or net.
    UnknownSignal(String),
    /// `set_input` on a port that is not an input.
    NotAnInput(String),
    /// The signal is wider than 64 bits, so it cannot be a `u64`.
    WidthTooLarge { name: String, width: u32 },
    /// The value does not fit in the port's width.
    ValueOverflow {
        port: String,
        value: u64,
        width: u32,
    },
    /// `tick` needs a 1-bit clock input port.
    BadClock(String),
    /// Lane index (or lane-vector length) out of range.
    BadLane(String),
    /// Reserved for documented resource budgets.  Nothing in this crate
    /// returns it any more (settling is a single O(cells) pass); it stays so
    /// callers matching on it keep compiling.
    LimitExceeded(String),
    /// An earlier operation was interrupted (a panic unwound out of it, for
    /// example from a custom [`Lane`] type) and may have left the simulator
    /// half-updated.  Every later fallible call fails with this until
    /// [`HnlSimulatorG::reset`], [`HnlSimulatorG::load_state`] or
    /// [`HnlSimulatorG::load_state_named`] succeeds.  ([`HnlSimulatorG::state`]
    /// cannot fail; it returns the stored values, which may be stale.)
    Poisoned,
}

impl fmt::Display for HnlError {
    /// The message is built first and sanitized as a whole (see [`sanitize`]),
    /// so no variant can smuggle a raw control character into a log line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            HnlError::Netlist(e) => format!("flatten failed: {e}"),
            HnlError::Invalid(v) => format!("netlist failed validation: {}", v.join("; ")),
            HnlError::Unsupported(m) => format!("unsupported: {m}"),
            HnlError::DerivedClock { instance } => format!(
                "flip-flop {instance}: CLK must be driven directly by a top-level input port"
            ),
            HnlError::CombinationalLoop => "combinational loop".to_string(),
            HnlError::UnknownPort(p) => format!("unknown port {p:?}"),
            HnlError::UnknownSignal(p) => format!("unknown port or net {p:?}"),
            HnlError::NotAnInput(p) => format!("{p:?} is not an input port"),
            HnlError::WidthTooLarge { name, width } => {
                format!("{name:?} is {width} bits wide; at most 64 supported")
            }
            HnlError::ValueOverflow { port, value, width } => {
                format!("value {value:#x} does not fit in {width}-bit port {port:?}")
            }
            HnlError::BadClock(m) => format!("bad clock: {m}"),
            HnlError::BadLane(m) => format!("bad lane: {m}"),
            HnlError::LimitExceeded(m) => format!("resource limit exceeded: {m}"),
            HnlError::Poisoned => "simulator state is inconsistent after an interrupted \
                                   operation; call reset() or load_state()"
                .to_string(),
        };
        f.write_str(&sanitize(&msg))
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
    /// Value of lane `k`.  Contract: `k >= LANES` is not an error here, it
    /// returns `false` (a lane that does not exist reads as 0); callers that
    /// must reject it check against [`Lane::LANES`] first, as
    /// [`HnlSimulatorG::read_lane`] does.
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
        // `k >= 64` would be a shift overflow (a panic in debug builds);
        // lanes that do not exist read as 0.  The guard also keeps a huge
        // `k` from being truncated by any narrowing cast.
        k < 64 && (self >> k) & 1 == 1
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
    /// Flop name -> index into `flops` (names are unique: `new` rejects
    /// duplicates), built once so `load_state_named` is linear.
    flop_index: HashMap<String, usize>,
    /// Set while a mutating operation is running; if it is still set on the
    /// next call, the operation unwound and the state is untrustworthy.
    poisoned: bool,
    /// Deterministic cost counter, see [`HnlSimulatorG::work`].
    work: u64,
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
        // Warnings are errors here: an undriven output (R13) would silently
        // read 0, and a skipped cycle check (R10) means the design was not
        // fully checked; neither is something a simulator may paper over.
        if !report.ok() || !report.warnings.is_empty() {
            let mut all = report.errors;
            all.extend(report.warnings);
            return Err(HnlError::Invalid(all));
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
            let clash = sigs.insert(
                p.name.clone(),
                Sig {
                    offset: total,
                    width: p.width,
                    dir: Some(p.direction),
                },
            );
            if clash.is_some() {
                return Err(HnlError::Unsupported(format!(
                    "duplicate port name {:?}",
                    p.name
                )));
            }
            total += p.width as usize;
        }
        for n in &module.nets {
            // A net named like a port would shadow it (the port could no
            // longer be driven or read as itself): reject the clash.
            let clash = sigs.insert(
                n.name.clone(),
                Sig {
                    offset: total,
                    width: n.width,
                    dir: None,
                },
            );
            if clash.is_some() {
                return Err(HnlError::Unsupported(format!(
                    "net name {:?} clashes with another port or net",
                    n.name
                )));
            }
            total += n.width as usize;
        }

        let pin = |inst: &Instance, name: &str| -> Result<usize, HnlError> {
            let c = inst.connections.get(name).ok_or_else(|| {
                HnlError::Unsupported(format!("instance {}: pin {name} unconnected", inst.name))
            })?;
            let s = sigs
                .get(&c.net)
                .ok_or_else(|| HnlError::UnknownSignal(c.net.clone()))?;
            let b = *c.bits.first().ok_or_else(|| {
                HnlError::Unsupported(format!(
                    "instance {}: empty connection on {name}",
                    inst.name
                ))
            })?;
            Ok(s.offset + b as usize)
        };

        // Which signal bits are top-level input bits?  Computed once, so the
        // per-flop clock check below is O(1) (it used to scan every signal
        // for every flop: quadratic in the design).
        let mut is_input_bit = vec![false; total];
        for sig in sigs.values() {
            if sig.dir == Some(Direction::Input) {
                is_input_bit[sig.offset..sig.offset + sig.width as usize].fill(true);
            }
        }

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
                comb.push(Comb {
                    kind,
                    ins,
                    n,
                    out: pin(inst, "Y")?,
                });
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
                if !is_input_bit[f.clk] {
                    return Err(HnlError::DerivedClock {
                        instance: inst.name.clone(),
                    });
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

        // State independence (see the module docs): a signal bit is
        // independent iff it is a non-clock primary input or a constant, or
        // a cell output whose inputs all are.  Flop outputs never are.
        let mut independent: Vec<bool> = (0..total)
            .map(|i| is_input_bit[i] && !is_clock[i])
            .collect();
        for c in &comb {
            independent[c.out] = c.kind == Kind::Const0
                || c.kind == Kind::Const1
                || c.ins[..c.n].iter().all(|&i| independent[i]);
        }
        for f in &flops {
            for (pin, sig) in [("R", f.r), ("S", f.s)] {
                if let Some(x) = sig {
                    if !independent[x] {
                        return Err(HnlError::Unsupported(format!(
                            "flip-flop {}: pin {pin} depends on flop state or a clock; \
                             asynchronous controls must be functions of constants and \
                             non-clock primary inputs only (HNLF s1.4)",
                            f.name
                        )));
                    }
                }
            }
        }

        let async_flops: Vec<usize> = (0..flops.len())
            .filter(|&i| flops[i].r.is_some() || flops[i].s.is_some())
            .collect();
        let mut flop_index = HashMap::with_capacity(flops.len());
        for (i, f) in flops.iter().enumerate() {
            if flop_index.insert(f.name.clone(), i).is_some() {
                return Err(HnlError::Unsupported(format!(
                    "duplicate flip-flop instance name {:?}",
                    f.name
                )));
            }
        }
        let mut sim = Self {
            sigs,
            vals: vec![L::ZERO; total],
            comb,
            flops,
            async_flops,
            is_clock,
            flop_index,
            poisoned: false,
            work: 0,
        };
        sim.settle();
        Ok(sim)
    }

    /// Return to the power-up state: every net and flop 0 (inputs too), then
    /// settle.  Also clears the [`HnlError::Poisoned`] condition.
    pub fn reset(&mut self) {
        // Poisoned while mutating, like every other writer: if `settle`
        // unwinds (only a user-defined `Lane` can panic), the half-settled
        // values must not be readable as if healthy.
        self.poisoned = true;
        self.vals.fill(L::ZERO);
        self.settle();
        self.poisoned = false;
    }

    fn check_live(&self) -> Result<(), HnlError> {
        if self.poisoned {
            Err(HnlError::Poisoned)
        } else {
            Ok(())
        }
    }

    /// Deterministic cost counter: cell evaluations, async-flop updates and
    /// edge-sampled flops performed since construction (saturating).  It
    /// exists so tests can assert *operation counts* (for example "a tick
    /// costs a fixed multiple of the cell count") instead of wall time.
    pub fn work(&self) -> u64 {
        self.work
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
    /// word each).  Infallible, so it does not report [`HnlError::Poisoned`]:
    /// after an interrupted call these are the stored values, not a settled
    /// state.
    pub fn state(&self) -> Vec<L> {
        self.flops.iter().map(|f| self.vals[f.q]).collect()
    }

    /// Set every flip-flop's `Q` (in `flop_names()` order), then settle.
    ///
    /// Asynchronous `R`/`S` still win: if a flop's `R` is asserted (in a lane)
    /// when the state is loaded, its effective and *stored* `Q` is 0 there;
    /// else if `S` is asserted, 1 (R beats S).  `R`/`S` cannot depend on any
    /// flop (see the module docs), so the loaded values never feed back into
    /// them.  Read `state()` back to see the effective values.  A successful
    /// call also clears [`HnlError::Poisoned`] (it rewrites every flop).
    pub fn load_state(&mut self, state: &[L]) -> Result<(), HnlError> {
        if state.len() != self.flops.len() {
            return Err(HnlError::BadLane(format!(
                "state has {} entries, design has {} flops",
                state.len(),
                self.flops.len()
            )));
        }
        self.poisoned = true;
        for (f, &v) in self.flops.iter().zip(state) {
            self.vals[f.q] = v;
        }
        self.settle();
        self.poisoned = false;
        Ok(())
    }

    /// Like `load_state`, from `(flop name, value)` pairs; flops not named
    /// keep their current `Q`.  Unknown names are an error.
    ///
    /// Like `load_state` and `reset`, this also clears
    /// [`HnlError::Poisoned`]: it ends in a full `load_state`, which writes
    /// every `Q` and settles from scratch.  Flops not named keep the stored
    /// `Q` they had when the interrupted call unwound; settling is a pure
    /// function of the inputs and the stored `Q`, so the result is a
    /// consistent state, though not necessarily the one the interrupted call
    /// was heading for.
    pub fn load_state_named(&mut self, state: &[(&str, L)]) -> Result<(), HnlError> {
        // Not `check_live`: a poisoned simulator may be repaired by a full
        // `load_state`, and this ends in one.
        let mut staged = self.state();
        for &(name, v) in state {
            let i = *self
                .flop_index
                .get(name)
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
        self.sigs
            .get(name)
            .ok_or_else(|| HnlError::UnknownSignal(name.to_string()))
    }

    /// Evaluate all combinational cells once, in levelized order.
    fn eval_comb(&mut self) {
        self.work = self.work.saturating_add(self.comb.len() as u64);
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

    /// Evaluate the logic, force every asynchronous flop to
    /// `q_eff = R ? 0 : S ? 1 : Q`, and evaluate the logic again.  `R`/`S` are
    /// state independent (checked in `new`), so the first evaluation already
    /// holds their final values and nothing needs to iterate.
    fn settle(&mut self) {
        self.eval_comb();
        self.work = self.work.saturating_add(self.async_flops.len() as u64);
        let mut changed = false;
        for &fi in &self.async_flops {
            let f = &self.flops[fi];
            let r = f.r.map_or(L::ZERO, |x| self.vals[x]);
            let s = f.s.map_or(L::ZERO, |x| self.vals[x]);
            let q = self.vals[f.q];
            let nq = (q | s) & !r; // R beats S
            if nq != q {
                self.vals[f.q] = nq;
                changed = true;
            }
        }
        if changed {
            self.eval_comb();
        }
    }

    /// Drive input port `port` with per-bit lane words (`lanes[i]` = bit `i`),
    /// handling rising clock edges (two-phase update) and settling.
    pub fn set_input_lanes(&mut self, port: &str, lanes: &[L]) -> Result<(), HnlError> {
        self.check_live()?;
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
        self.poisoned = true;
        // Phase 0: the non-clock bits of this write take their new values and
        // settle *before* any edge.  This is HNLF s1.5: a cycle applies the
        // input valuation `u`, then the rising edge samples
        // `R ? 0 : S ? 1 : D` evaluated under that same `u`.  It only matters
        // when one port carries both clock bits and data (or R/S) bits and a
        // single write changes both: `p = 0b10` (R=1) then `p = 0b01` (R
        // falls, clock rises) samples D, exactly as the reference model does.
        // A port with no clock bit skips this phase (the one settle below
        // suffices), and so does a clock-only port (nothing to apply).
        let has_clock = range.clone().any(|b| self.is_clock[b]);
        let mut data_changed = false;
        if has_clock {
            for (b, &l) in range.clone().zip(lanes) {
                if !self.is_clock[b] && self.vals[b] != l {
                    self.vals[b] = l;
                    data_changed = true;
                }
            }
        }
        if data_changed {
            self.settle();
        }
        // Phase 1: sample for every flop whose clock rises.  The state is
        // settled under the new data inputs and the old clock values, so
        // these are the pre-edge values (with several clock bits in one write,
        // every sample sees the old value of all of them).  The asynchronous pins mask the
        // sample: a flop held in reset (or set) never takes D.  R and S cannot
        // depend on a clock bit (checked in `new`) nor on any flop, so their
        // values here are also their values after the edge.
        let mut updates: Vec<(usize, L)> = Vec::new();
        if has_clock {
            self.work = self.work.saturating_add(self.flops.len() as u64);
            for f in &self.flops {
                if range.contains(&f.clk) {
                    let rise = lanes[f.clk - s.offset] & !self.vals[f.clk];
                    let q = self.vals[f.q];
                    let r = f.r.map_or(L::ZERO, |x| self.vals[x]);
                    let st = f.s.map_or(L::ZERO, |x| self.vals[x]);
                    let sampled = (self.vals[f.d] & rise) | (q & !rise);
                    updates.push((f.q, (sampled | st) & !r));
                }
            }
        }
        // Now the clock bits (and, harmlessly, the data bits again).
        for (b, &l) in range.zip(lanes) {
            self.vals[b] = l;
        }
        // Phase 2: all Q update together.
        for (q, v) in updates {
            self.vals[q] = v;
        }
        self.settle();
        self.poisoned = false;
        Ok(())
    }

    /// Drive input `port` with the same `value` in every lane.
    pub fn set_input(&mut self, port: &str, value: u64) -> Result<(), HnlError> {
        self.check_live()?;
        let s = self.sig(port)?;
        if s.width > 64 {
            return Err(HnlError::WidthTooLarge {
                name: port.to_string(),
                width: s.width,
            });
        }
        if s.width < 64 && value >> s.width != 0 {
            return Err(HnlError::ValueOverflow {
                port: port.to_string(),
                value,
                width: s.width,
            });
        }
        let lanes: Vec<L> = (0..s.width)
            .map(|i| L::splat((value >> i) & 1 == 1))
            .collect();
        self.set_input_lanes(port, &lanes)
    }

    /// One full clock cycle on 1-bit input `clk`: low, high (rising edge,
    /// two-phase update), low.
    pub fn tick(&mut self, clk: &str) -> Result<(), HnlError> {
        self.check_live()?;
        let s = self.sig(clk)?;
        if s.dir != Some(Direction::Input) || s.width != 1 {
            return Err(HnlError::BadClock(format!(
                "{clk:?} is not a 1-bit input port"
            )));
        }
        self.set_input(clk, 0)?;
        self.set_input(clk, 1)?;
        self.set_input(clk, 0)
    }

    /// Per-bit lane words of a port or net (`result[i]` = bit `i`).
    pub fn read_lanes(&self, name: &str) -> Result<Vec<L>, HnlError> {
        self.check_live()?;
        let s = self.sig(name)?;
        Ok(self.vals[s.offset..s.offset + s.width as usize].to_vec())
    }

    /// Value of lane `lane` of a port or net as an integer (LSB = bit 0).
    pub fn read_lane(&self, name: &str, lane: usize) -> Result<u64, HnlError> {
        self.check_live()?;
        if lane >= L::LANES {
            return Err(HnlError::BadLane(format!("lane {lane} >= {}", L::LANES)));
        }
        let s = self.sig(name)?;
        if s.width > 64 {
            return Err(HnlError::WidthTooLarge {
                name: name.to_string(),
                width: s.width,
            });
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

// ---------------------------------------------------------------------------
// Unit tests for the private pieces that the public API cannot reach.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn not_cell(input: usize, out: usize) -> Comb {
        Comb {
            kind: Kind::Not,
            ins: [input, 0, 0, 0],
            n: 1,
            out,
        }
    }

    /// `validate()` (rule R10) rejects combinational loops before the
    /// simulator ever levelizes, so `levelize`'s own loop check is
    /// defence in depth: it is exercised here directly, with the cycle
    /// that `validate()` would have caught.
    #[test]
    fn levelize_rejects_a_two_cell_loop() {
        // cell 0: net1 = NOT net0 ; cell 1: net0 = NOT net1
        let cells = vec![not_cell(0, 1), not_cell(1, 0)];
        assert!(matches!(
            levelize(cells, 2),
            Err(HnlError::CombinationalLoop)
        ));
    }

    #[test]
    fn levelize_rejects_a_self_loop_and_a_loop_behind_a_tail() {
        assert!(matches!(
            levelize(vec![not_cell(0, 0)], 1),
            Err(HnlError::CombinationalLoop)
        ));
        // net0 is a source; cell0: net1 = NOT net0; cells 1,2 loop on nets 2,3
        let cells = vec![
            not_cell(0, 1),
            not_cell(1, 2),
            not_cell(2, 3),
            not_cell(3, 2),
        ];
        assert!(matches!(
            levelize(cells, 4),
            Err(HnlError::CombinationalLoop)
        ));
    }

    #[test]
    fn levelize_orders_a_diamond_with_a_join_listed_first() {
        // net0 -> NOT -> net1 ; net0 -> NOT -> net2 ; AND(net1, net2) -> net3,
        // with the join listed first so its in-degree (2) must count down.
        let join = Comb {
            kind: Kind::And,
            ins: [1, 2, 0, 0],
            n: 2,
            out: 3,
        };
        let cells = vec![join, not_cell(0, 1), not_cell(0, 2)];
        let order = levelize(cells, 4).unwrap();
        assert_eq!(order.last().unwrap().out, 3, "the join comes last");
        assert_eq!(order.len(), 3);
    }

    #[test]
    fn levelize_orders_a_reversed_chain() {
        // listed last-to-first: net0 -> net1 -> net2 -> net3
        let cells = vec![not_cell(2, 3), not_cell(1, 2), not_cell(0, 1)];
        let order: Vec<usize> = levelize(cells, 4).unwrap().iter().map(|c| c.out).collect();
        assert_eq!(order, vec![1, 2, 3]);
    }

    #[test]
    fn sanitize_escapes_controls_and_truncates() {
        assert_eq!(sanitize("a\nb\u{202e}c"), "a\\u{a}b\\u{202e}c");
        assert_eq!(sanitize("caf\u{e9}"), "caf\\u{e9}");
        let long = "x".repeat(MAX_ERROR_CHARS + 50);
        let s = sanitize(&long);
        assert_eq!(s.chars().count(), MAX_ERROR_CHARS);
        assert!(s.ends_with("..."));
        // Exactly at the cap: unchanged.
        let exact = "y".repeat(MAX_ERROR_CHARS);
        assert_eq!(sanitize(&exact), exact);
        // Escapes count toward the cap: 2000 controls still fit the cap.
        let s = sanitize(&"\u{1}".repeat(2000));
        assert!(
            s.chars().count() <= MAX_ERROR_CHARS,
            "{}",
            s.chars().count()
        );
        assert!(s.ends_with("..."));
        for c in [
            '\u{2028}',
            '\u{2029}',
            '\u{61C}',
            '\u{2060}',
            '\u{AD}',
            '\u{FFF9}',
            '\u{E0041}',
        ] {
            assert!(sanitize(&c.to_string()).starts_with("\\u{"), "{c:?}");
        }
    }

    #[test]
    fn lane_words_behave() {
        assert!(<u64 as Lane>::lane(1, 0));
        assert!(!<u64 as Lane>::lane(1, 64));
        assert!(<bool as Lane>::lane(true, 7));
    }
}
