//! `NetlistBuilder`: write a gate netlist the way you would write a circuit
//! diagram, one gate at a time, and get an HNL `Netlist` back.
//!
//! ## The mental model
//!
//! A netlist is a bag of **cells** (gates and flip-flops) joined by **nets**
//! (wires).  The builder hands you a [`Sig`] for every wire bit; you pass
//! `Sig`s into gate methods and each method returns the `Sig` of the gate's
//! output.  Nothing is "evaluated" here: building is purely structural.
//!
//! ```text
//!   let s = b.xor(a, c);        a ──┐
//!                                   XOR2 ── s
//!                               c ──┘
//! ```
//!
//! A multi-bit value is a [`Bus`], a `Vec<Sig>` with **bit 0 first**
//! (`bus[0]` is the least significant bit).  That is the order the HNL spec
//! uses for `NetSlice::bits` ("`bits[i]` is pin bit `i`").
//!
//! ## Bit-order caution
//!
//! `gate_netlist_format::NetSlice::range(msb, lsb)` returns its bits
//! **MSB-first**, which contradicts the spec's `bits[i]` = bit `i`.  This
//! crate never calls it: every slice it emits is an explicit LSB-first list.
//!
//! ## Errors: the builder never panics
//!
//! Widths, depths and names are caller-supplied and therefore untrusted.
//! Every public call validates them **before allocating or looping**:
//!
//! * names must match `[A-Za-z_][A-Za-z0-9_]*` and be at most
//!   [`Limits::max_name_len`] bytes;
//! * widths must be `1 ..= Limits::max_width`;
//! * the total number of cells (counting what hierarchy would expand to on
//!   `flatten()`), nets, modules and the module nesting depth are capped by
//!   [`Limits`];
//! * size arithmetic uses `checked_*` operations.
//!
//! A violation does not panic.  The builder records the **first**
//! [`BuildError`] and becomes inert: every later call returns a harmless
//! placeholder and allocates nothing.  [`NetlistBuilder::finish`] returns the
//! error.  This keeps circuit code readable (no `?` after every gate) while
//! making `finish()` the single, mandatory checkpoint.
//!
//! ## Feedback: pre-allocated Q
//!
//! A counter's next value depends on its own output.  The cure for this
//! chicken-and-egg problem is to allocate the flop's output first and attach
//! the flop later:
//!
//! ```text
//!        ┌────────── +1 ◄─────────┐
//!        ▼                        │
//!   d ─► DFF_R ─► q ──────────────┘
//!
//!   let q = b.wires("q", 4);          // 1. allocate the outputs
//!   let d = increment(&q);            // 2. use them
//!   b.dff_r_bus_into(&d, clk, rst, &q);   // 3. close the loop
//! ```
//!
//! ## Sub-modules (hierarchy)
//!
//! [`NetlistBuilder::define_module`] runs a closure with a fresh child
//! builder (its own ports, nets and cells) and stores the result as one HNL
//! module.  [`NetlistBuilder::instance`] then instantiates it.  The finished
//! [`Netlist`] carries one module per block; `Netlist::flatten()` inlines
//! them.  Definition nesting is bounded by [`Limits::max_module_depth`], and
//! the builder tracks how many cells each module flattens to, so a tower of
//! "two instances of the child" cannot hide an exponential blow-up.
//!
//! ## Naming
//!
//! Every name is `{hint}_{n}` where `n` counts per hint, so building the same
//! circuit twice gives byte-identical names.  A cell is named `u_` plus the
//! name of the net it drives (`u_and2_3` drives `and2_3`).  Port names are
//! used verbatim.
//!
//! ## `finish()` and output ports
//!
//! `output(name, w)` declares a port and `drive_output` says what feeds it.
//! At `finish()` a plain internal wire that feeds an output is simply
//! **renamed** to the port bit, so the common case costs no cells.  A `BUF`
//! is inserted only when renaming is impossible: an input port feeding an
//! output, one signal feeding several outputs, or a signal that is already an
//! output bit.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, Port, BUILTIN_CELL_TYPES, MAX_FLAT_BITS,
    MAX_FLAT_CELLS, MAX_FLAT_WORK, MAX_HIER_DEPTH, MAX_MODULES, MAX_NAME_LEN, MAX_TOTAL_BITS,
    MAX_WIDTH,
};

/// Source of builder identities.  Every [`NetlistBuilder`] (and every child
/// builder handed to a `define_module` closure) takes a fresh non-zero id,
/// and every [`Sig`] carries the id of the builder that made it.  The
/// counter only makes handles distinguishable; it never reaches the output.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn next_id() -> u32 {
    loop {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// One wire bit: bit `bit` of the net numbered `net` inside one builder.
///
/// `Sig`s are cheap `Copy` handles.  They are only meaningful for the builder
/// that created them: each handle carries the identity of its builder (and a
/// child builder inside `define_module` has its own), so a handle used in
/// the wrong builder is rejected with [`BuildError::ForeignSignal`] even when
/// its net number happens to be in range there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sig {
    net: u32,
    bit: u32,
    owner: u32,
}

/// The placeholder returned once the builder has failed.  Owner 0 is never
/// issued, so every check rejects it: it can never alias a real net.
const DUMMY: Sig = Sig {
    net: u32::MAX,
    bit: u32::MAX,
    owner: 0,
};

/// A multi-bit value, **LSB first**: `bus[0]` is bit 0.
pub type Bus = Vec<Sig>;

/// Resource limits.  Every limit is checked before the work it bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest port, bus or register width.
    pub max_width: usize,
    /// Largest number of cells in one module **after flattening**.
    pub max_cells: usize,
    /// Largest number of net **bits** in one module (the sum of the widths
    /// of its ports and wires, counting instance outputs and the gather
    /// nets `finish()` adds).  A net is at least one bit.
    pub max_nets: usize,
    /// Largest number of modules in one netlist.
    pub max_modules: usize,
    /// Deepest nesting of [`NetlistBuilder::define_module`] closures.
    pub max_module_depth: usize,
    /// Longest accepted name, in bytes.
    pub max_name_len: usize,
}

impl Limits {
    /// Defaults: width and cells equal the ceilings `gate-netlist-format`
    /// enforces; net bits are deliberately **tighter** than the format.  The
    /// format's limits are sized at about 10x the largest planned chip
    /// (owner decision 2026-12-07):
    ///
    /// | Builder limit | Default | Source |
    /// |---|---|---|
    /// | `max_width` | 4,096 | `MAX_WIDTH` |
    /// | `max_cells` | 100,000 | `MAX_FLAT_CELLS` |
    /// | `max_nets` (net bits) | 250,000 | 2.5 x `MAX_FLAT_CELLS`, about 10x the ~25k nets of the largest planned chip (Ingot-4, tiny GPU): a design at the cell cap with one output bit per cell still fits |
    ///
    /// The format allows up to `MAX_FLAT_BITS` (1,000,000) net bits per module,
    /// and a caller can raise `max_nets` that far ([`HARD_MAX_NETS`]).  Doing
    /// so costs up to about 300 MB (and ~1.3 s) at `finish()`, mostly the
    /// format's `validate()`: above the 256 MB envelope the defaults keep.
    pub const DEFAULT: Limits = Limits {
        max_width: gate_netlist_format::MAX_WIDTH as usize,
        max_cells: gate_netlist_format::MAX_FLAT_CELLS as usize,
        max_nets: 250_000,
        max_modules: MAX_MODULES,
        max_module_depth: 32,
        max_name_len: 128,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Limits::DEFAULT
    }
}

/// Absolute ceiling on [`Limits::max_width`]: the format's `MAX_WIDTH`.
pub const HARD_MAX_WIDTH: usize = MAX_WIDTH as usize;
/// Absolute ceiling on [`Limits::max_nets`]: the format's `MAX_FLAT_BITS`.
pub const HARD_MAX_NETS: usize = MAX_FLAT_BITS as usize;
/// Absolute ceiling on [`Limits::max_cells`]: the format's `MAX_FLAT_CELLS`.
pub const HARD_MAX_CELLS: usize = MAX_FLAT_CELLS as usize;
/// Cap on net bits summed over **all** modules of one netlist (the format's
/// `MAX_TOTAL_BITS`).
pub const HARD_MAX_TOTAL_BITS: usize = MAX_TOTAL_BITS as usize;
/// Cap on instance pin bits in one module (the format's `MAX_FLAT_WORK`).
pub const HARD_MAX_PINS: usize = MAX_FLAT_WORK as usize;

/// Why a build failed.  Strings in errors are clipped to 64 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// A name is empty, too long, or has characters outside `[A-Za-z0-9_]`
    /// (or starts with a digit).
    InvalidName(String),
    /// A port or net name is already used in this module.
    DuplicateName(String),
    /// A width of zero.
    ZeroWidth(String),
    /// A width above [`Limits::max_width`].
    WidthTooLarge {
        what: String,
        width: usize,
        max: usize,
    },
    /// Two widths that must agree do not.
    WidthMismatch {
        what: String,
        expected: usize,
        got: usize,
    },
    /// No output port of that name.
    UnknownPort(String),
    /// No module of that name.
    UnknownModule(String),
    /// No built-in cell of that name (or it has several outputs).
    UnknownCellKind(String),
    /// A cell was given the wrong number of input pins.
    BadPinCount {
        kind: String,
        expected: usize,
        got: usize,
    },
    /// An instance did not connect one of the module's inputs.
    Unconnected { instance: String, port: String },
    /// An instance connected a port the module does not have (or an output).
    NoSuchInput { instance: String, port: String },
    /// An output port bit was driven twice.
    DrivenTwice(String),
    /// A module is already defined under this name.
    ModuleExists(String),
    /// The cell budget ([`Limits::max_cells`]) would be exceeded.
    TooManyCells { limit: usize },
    /// The net budget ([`Limits::max_nets`]) would be exceeded.
    TooManyNets { limit: usize },
    /// The module budget ([`Limits::max_modules`]) would be exceeded.
    TooManyModules { limit: usize },
    /// Module definitions are nested deeper than [`Limits::max_module_depth`].
    ModuleDepth { limit: usize },
    /// A size computation overflowed `usize`.
    Overflow(&'static str),
    /// A signal does not belong to this builder.
    ForeignSignal,
    /// A block parameter is out of its valid range (e.g. zero registers).
    BadParameter(String),
    /// A module or top name is the name of a built-in cell type, which would
    /// silently shadow it.
    ReservedName(String),
    /// The net-bit budget summed over all modules would be exceeded.
    TooManyTotalBits { limit: usize },
    /// The instance-pin budget of one module would be exceeded.
    TooManyPins { limit: usize },
    /// The finished netlist failed `gate_netlist_format`'s `validate()`;
    /// the (escaped, capped) first message is attached.
    Invalid(String),
}

fn clip(s: &str) -> String {
    s.chars().take(64).collect()
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::InvalidName(n) => write!(f, "invalid name {n:?}"),
            BuildError::DuplicateName(n) => write!(f, "duplicate name {n:?}"),
            BuildError::ZeroWidth(w) => write!(f, "{w}: width must be >= 1"),
            BuildError::WidthTooLarge { what, width, max } => {
                write!(f, "{what}: width {width} exceeds the limit {max}")
            }
            BuildError::WidthMismatch {
                what,
                expected,
                got,
            } => {
                write!(f, "{what}: expected width {expected}, got {got}")
            }
            BuildError::UnknownPort(p) => write!(f, "no such port {p:?}"),
            BuildError::UnknownModule(m) => write!(f, "no such module {m:?}"),
            BuildError::UnknownCellKind(k) => write!(f, "unknown cell kind {k:?}"),
            BuildError::BadPinCount {
                kind,
                expected,
                got,
            } => {
                write!(f, "{kind} takes {expected} inputs, got {got}")
            }
            BuildError::Unconnected { instance, port } => {
                write!(f, "instance {instance}: input {port:?} unconnected")
            }
            BuildError::NoSuchInput { instance, port } => {
                write!(f, "instance {instance}: no input port {port:?}")
            }
            BuildError::DrivenTwice(p) => write!(f, "output {p} driven twice"),
            BuildError::ModuleExists(m) => write!(f, "module {m:?} already defined"),
            BuildError::TooManyCells { limit } => write!(f, "more than {limit} cells"),
            BuildError::TooManyNets { limit } => write!(f, "more than {limit} nets"),
            BuildError::TooManyModules { limit } => write!(f, "more than {limit} modules"),
            BuildError::ModuleDepth { limit } => write!(f, "modules nested deeper than {limit}"),
            BuildError::Overflow(w) => write!(f, "arithmetic overflow computing {w}"),
            BuildError::ForeignSignal => write!(f, "signal does not belong to this builder"),
            BuildError::BadParameter(p) => write!(f, "bad parameter: {p}"),
            BuildError::ReservedName(n) => write!(f, "name {n:?} is a built-in cell type"),
            BuildError::TooManyTotalBits { limit } => {
                write!(f, "more than {limit} net bits over all modules")
            }
            BuildError::TooManyPins { limit } => write!(f, "more than {limit} instance pin bits"),
            BuildError::Invalid(m) => write!(f, "netlist failed validation: {m}"),
        }
    }
}

impl std::error::Error for BuildError {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Input,
    Output,
    Wire,
}

struct NetInfo {
    name: String,
    width: u32,
    kind: Kind,
}

struct PCell {
    name: String,
    kind: &'static str,
    pins: Vec<(&'static str, Sig)>,
}

struct PInst {
    name: String,
    module: String,
    conns: Vec<(String, Bus)>,
}

enum Item {
    Cell(PCell),
    Inst(PInst),
}

/// Module definitions made so far, with the number of cells each flattens to.
#[derive(Default)]
struct Defs {
    modules: BTreeMap<String, Module>,
    /// Ports of each module, shared so `instance()` need not copy them.
    ports: BTreeMap<String, Arc<Vec<Port>>>,
    flat: BTreeMap<String, usize>,
    /// Net bits allocated so far over every module (capped at
    /// [`HARD_MAX_TOTAL_BITS`]); the same `Defs` travels through every
    /// nested builder, so children share one budget.
    total_bits: usize,
}

/// Outputs of an [`NetlistBuilder::instance`] call, by port name.
#[derive(Debug, Clone, Default)]
pub struct InstOut {
    map: BTreeMap<String, Bus>,
}

impl InstOut {
    /// The bus on output port `port`, if there is one.
    pub fn get(&self, port: &str) -> Option<&Bus> {
        self.map.get(port)
    }
}

/// Builds one module (plus any child modules defined inside it).
pub struct NetlistBuilder {
    name: String,
    /// Identity stamped on every `Sig` this builder issues (never 0).
    id: u32,
    /// Names of the modules whose definitions are in progress around this one.
    ancestors: Vec<String>,
    limits: Limits,
    err: Option<BuildError>,
    depth: usize,
    /// Net bits allocated in this module.
    bits: usize,
    /// Instance pin bits recorded in this module.
    pins: usize,
    nets: Vec<NetInfo>,
    /// Port names (verbatim).  Generated wire names `{hint}_{n}` are unique
    /// by construction (the last `_` splits a name back into hint and n), so
    /// they are never stored in a set; they only have to avoid port names.
    port_names: HashSet<String>,
    cell_names: HashSet<String>,
    counters: HashMap<String, usize>,
    cell_counters: HashMap<String, usize>,
    /// Output port name -> net id (O(1) lookup in `drive_output`).
    out_ports: HashMap<String, u32>,
    items: Vec<Item>,
    /// Cells in this module, counting each instance as what it flattens to.
    flat_cells: usize,
    /// Port net ids in declaration order.
    port_order: Vec<u32>,
    /// `(output port bit, source)` pairs recorded by `drive_output`.
    drives: Vec<(Sig, Sig)>,
    driven: HashSet<Sig>,
    consts: [Option<Sig>; 2],
    defs: Defs,
}

impl NetlistBuilder {
    /// A builder for a module called `name` with the default [`Limits`].
    /// (An invalid name is reported by `finish()`.)
    pub fn new(name: &str) -> Self {
        Self::with_limits(name, Limits::DEFAULT)
    }

    /// A builder with explicit limits (for example, tighter ones when
    /// building from untrusted parameters).
    pub fn with_limits(name: &str, limits: Limits) -> Self {
        // Hard ceilings so that even a caller who raises the limits cannot
        // make a `usize -> u32` cast truncate or ask for a multi-gigabyte
        // bus.  (CWE-190/704.)
        let limits = Limits {
            max_width: limits.max_width.min(HARD_MAX_WIDTH),
            max_nets: limits.max_nets.min(HARD_MAX_NETS),
            max_cells: limits.max_cells.min(HARD_MAX_CELLS),
            max_modules: limits.max_modules.min(MAX_MODULES),
            max_module_depth: limits.max_module_depth.min(MAX_HIER_DEPTH),
            max_name_len: limits.max_name_len.min(MAX_NAME_LEN),
        };
        let mut b = Self {
            name: name.chars().take(limits.max_name_len).collect(),
            id: next_id(),
            ancestors: Vec::new(),
            limits,
            err: None,
            depth: 0,
            bits: 0,
            pins: 0,
            nets: Vec::new(),
            port_names: HashSet::new(),
            cell_names: HashSet::new(),
            counters: HashMap::new(),
            cell_counters: HashMap::new(),
            out_ports: HashMap::new(),
            items: Vec::new(),
            flat_cells: 0,
            port_order: Vec::new(),
            drives: Vec::new(),
            driven: HashSet::new(),
            consts: [None, None],
            defs: Defs::default(),
        };
        b.check_module_name(name);
        b
    }

    /// Name of the module being built.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The limits in force.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    // ---------------------------------------------------------------
    // Error state
    // ---------------------------------------------------------------

    /// Has no error been recorded so far?
    pub fn is_ok(&self) -> bool {
        self.err.is_none()
    }

    /// The first recorded error, if any.
    pub fn error(&self) -> Option<&BuildError> {
        self.err.as_ref()
    }

    /// Record `e` unless an earlier error is already recorded.  Library
    /// blocks call this to report bad parameters.
    pub fn fail(&mut self, e: BuildError) {
        if self.err.is_none() {
            self.err = Some(e);
        }
    }

    fn check_name(&mut self, name: &str) -> bool {
        if self.err.is_some() {
            return false;
        }
        let mut chars = name.chars();
        let first_ok = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let ok = first_ok
            && name.len() <= self.limits.max_name_len
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ok {
            self.fail(BuildError::InvalidName(clip(name)));
        }
        ok
    }

    /// A module name: a valid name that is not a built-in cell type (the
    /// built-in would silently shadow the module).
    fn check_module_name(&mut self, name: &str) -> bool {
        if !self.check_name(name) {
            return false;
        }
        if BUILTIN_CELL_TYPES.contains_key(name) {
            self.fail(BuildError::ReservedName(clip(name)));
        }
        self.err.is_none()
    }

    /// Check `1 <= width <= max_width` for `what`.
    pub fn check_width(&mut self, what: &str, width: usize) -> bool {
        if self.err.is_some() {
            return false;
        }
        if width == 0 {
            self.fail(BuildError::ZeroWidth(clip(what)));
        } else if width > self.limits.max_width {
            self.fail(BuildError::WidthTooLarge {
                what: clip(what),
                width,
                max: self.limits.max_width,
            });
        }
        self.err.is_none()
    }

    /// Require `got == expected` for `what`.
    pub fn check_eq(&mut self, what: &str, expected: usize, got: usize) -> bool {
        if self.err.is_none() && expected != got {
            self.fail(BuildError::WidthMismatch {
                what: clip(what),
                expected,
                got,
            });
        }
        self.err.is_none()
    }

    /// Reserve room for `n` more (flattened) cells; `None` means the size
    /// computation overflowed.  Returns whether the work may proceed.
    pub fn budget(&mut self, n: Option<usize>) -> bool {
        if self.err.is_some() {
            return false;
        }
        match n {
            None => self.fail(BuildError::Overflow("cell count")),
            Some(n) => match self.flat_cells.checked_add(n) {
                Some(t) if t <= self.limits.max_cells => {}
                _ => self.fail(BuildError::TooManyCells {
                    limit: self.limits.max_cells,
                }),
            },
        }
        self.err.is_none()
    }

    fn charge(&mut self, n: usize) -> bool {
        if !self.budget(Some(n)) {
            return false;
        }
        self.flat_cells += n;
        true
    }

    /// Reserve `n` net bits in this module and in the whole netlist.
    fn charge_bits(&mut self, n: usize) -> bool {
        if self.err.is_some() {
            return false;
        }
        let module = self.bits.checked_add(n);
        let total = self.defs.total_bits.checked_add(n);
        match (module, total) {
            (Some(m), Some(t)) if m <= self.limits.max_nets && t <= HARD_MAX_TOTAL_BITS => {
                self.bits = m;
                self.defs.total_bits = t;
                true
            }
            (Some(m), _) if m <= self.limits.max_nets => {
                self.fail(BuildError::TooManyTotalBits {
                    limit: HARD_MAX_TOTAL_BITS,
                });
                false
            }
            _ => {
                self.fail(BuildError::TooManyNets {
                    limit: self.limits.max_nets,
                });
                false
            }
        }
    }

    /// Would `n` more net bits fit?  Refuses a request before any loop runs
    /// (the bits are then charged one net at a time as they are allocated).
    fn bits_fit(&mut self, n: usize) -> bool {
        let (b, t) = (self.bits, self.defs.total_bits);
        let ok = self.charge_bits(n);
        if ok {
            self.bits = b;
            self.defs.total_bits = t;
        }
        ok
    }

    /// Reserve `n` instance pin bits in this module.
    fn charge_pins(&mut self, n: usize) -> bool {
        if self.err.is_some() {
            return false;
        }
        match self.pins.checked_add(n) {
            Some(p) if p <= HARD_MAX_PINS => {
                self.pins = p;
                true
            }
            _ => {
                self.fail(BuildError::TooManyPins {
                    limit: HARD_MAX_PINS,
                });
                false
            }
        }
    }

    fn valid_sig(&mut self, s: Sig) -> bool {
        let ok = s.owner == self.id
            && self
                .nets
                .get(s.net as usize)
                .is_some_and(|n| s.bit < n.width);
        if !ok {
            self.fail(BuildError::ForeignSignal);
        }
        ok
    }

    fn valid_bus(&mut self, bus: &[Sig]) -> bool {
        bus.iter().all(|&s| self.valid_sig(s)) && self.err.is_none()
    }

    // ---------------------------------------------------------------
    // Names
    // ---------------------------------------------------------------

    /// Composed names must fit the same bound as caller-supplied ones
    /// (`max_name_len`, itself clamped to the format's `MAX_NAME_LEN`).
    fn fit_name(&mut self, name: String) -> String {
        if name.len() > self.limits.max_name_len {
            self.fail(BuildError::InvalidName(clip(&name)));
        }
        name
    }

    /// Has `name` (of the form `{hint}_{n}`, `n` canonical decimal) already
    /// been handed out by `fresh_net_name`?
    fn generated_already(&self, name: &str) -> bool {
        let Some((hint, digits)) = name.rsplit_once('_') else {
            return false;
        };
        let canonical = !digits.is_empty()
            && digits.bytes().all(|c| c.is_ascii_digit())
            && (digits == "0" || !digits.starts_with('0'));
        match (canonical, digits.parse::<usize>()) {
            (true, Ok(n)) => self.counters.get(hint).is_some_and(|&c| n < c),
            _ => false,
        }
    }

    fn fresh_net_name(&mut self, hint: &str) -> String {
        loop {
            let n = match self.counters.get_mut(hint) {
                Some(n) => n,
                None => self.counters.entry(hint.to_string()).or_insert(0),
            };
            let name = format!("{hint}_{n}");
            *n += 1;
            if !self.port_names.contains(&name) {
                return self.fit_name(name);
            }
        }
    }

    fn fresh_cell_name(&mut self, base: &str) -> String {
        if self.cell_names.insert(base.to_string()) {
            return self.fit_name(base.to_string());
        }
        // A per-base counter makes N clashing names cost O(N) in total, not
        // O(N^2): the search resumes where the last one stopped.
        loop {
            let k = self.cell_counters.entry(base.to_string()).or_insert(0);
            *k += 1;
            let name = format!("{base}_{k}");
            if self.cell_names.insert(name.clone()) {
                return self.fit_name(name);
            }
        }
    }

    // ---------------------------------------------------------------
    // Ports and wires
    // ---------------------------------------------------------------

    /// Add a net of `width` bits; `None` when a limit is hit (error recorded).
    fn add_net(&mut self, name: String, width: usize, kind: Kind) -> Option<u32> {
        if !self.charge_bits(width) {
            return None;
        }
        self.nets.push(NetInfo {
            name,
            width: width as u32,
            kind,
        });
        Some((self.nets.len() - 1) as u32)
    }

    fn net_bus(&self, net: u32, width: usize) -> Bus {
        let owner = self.id;
        (0..width as u32)
            .map(|bit| Sig { net, bit, owner })
            .collect()
    }

    fn add_port(&mut self, name: &str, width: usize, kind: Kind) -> Bus {
        if !self.check_name(name) || !self.check_width(name, width) {
            return Vec::new();
        }
        if self.port_names.contains(name) || self.generated_already(name) {
            self.fail(BuildError::DuplicateName(clip(name)));
            return Vec::new();
        }
        self.port_names.insert(name.to_string());
        match self.add_net(name.to_string(), width, kind) {
            Some(id) => {
                self.port_order.push(id);
                if kind == Kind::Output {
                    self.out_ports.insert(name.to_string(), id);
                }
                self.net_bus(id, width)
            }
            None => Vec::new(),
        }
    }

    /// Declare an input port and return its bits (LSB first).  On error the
    /// result is empty and the error is reported by `finish()`.
    pub fn input(&mut self, name: &str, width: usize) -> Bus {
        self.add_port(name, width, Kind::Input)
    }

    /// Declare a 1-bit input port and return its bit (a placeholder on error).
    pub fn input_bit(&mut self, name: &str) -> Sig {
        self.input(name, 1).first().copied().unwrap_or(DUMMY)
    }

    /// A harmless signal to return from a failed operation.  Never connected
    /// to anything once the builder has failed.
    pub fn placeholder(&self) -> Sig {
        DUMMY
    }

    /// Declare an output port.  Feed it with [`drive_output`](Self::drive_output).
    pub fn output(&mut self, name: &str, width: usize) {
        self.add_port(name, width, Kind::Output);
    }

    /// Declare an output port and drive it from `bus` in one step.
    pub fn output_bus(&mut self, name: &str, bus: &Bus) {
        if !self.check_width(name, bus.len()) {
            return;
        }
        self.output(name, bus.len());
        self.drive_output(name, bus);
    }

    /// Declare a 1-bit output port driven by `sig`.
    pub fn output_sig(&mut self, name: &str, sig: Sig) {
        self.output_bus(name, &vec![sig]);
    }

    /// Say that output port `name` is fed by `bus` (same width, LSB first).
    pub fn drive_output(&mut self, name: &str, bus: &Bus) {
        if self.err.is_some() {
            return;
        }
        let Some(id) = self.out_ports.get(name).map(|&i| i as usize) else {
            self.fail(BuildError::UnknownPort(clip(name)));
            return;
        };
        let width = self.nets[id].width as usize;
        if !self.check_eq(&format!("output {}", clip(name)), width, bus.len())
            || !self.valid_bus(bus)
            || !self.charge(width)
        {
            return;
        }
        for (i, &src) in bus.iter().enumerate() {
            let dst = Sig {
                net: id as u32,
                bit: i as u32,
                owner: self.id,
            };
            if !self.driven.insert(dst) {
                self.fail(BuildError::DrivenTwice(clip(name)));
                return;
            }
            self.drives.push((dst, src));
        }
    }

    /// A fresh 1-bit internal wire named `{hint}_{n}`.
    pub fn wire(&mut self, hint: &str) -> Sig {
        if !self.check_name(hint) {
            return DUMMY;
        }
        let name = self.fresh_net_name(hint);
        match self.add_net(name, 1, Kind::Wire) {
            Some(id) => Sig {
                net: id,
                bit: 0,
                owner: self.id,
            },
            None => DUMMY,
        }
    }

    /// `width` fresh 1-bit wires (LSB first), named `{hint}_{n}`, `{hint}_{n+1}`, ...
    /// Width and net budget are checked before anything is allocated.
    pub fn wires(&mut self, hint: &str, width: usize) -> Bus {
        if !self.check_name(hint) || !self.check_width(hint, width) {
            return Vec::new();
        }
        if !self.bits_fit(width) {
            return Vec::new();
        }
        (0..width).map(|_| self.wire(hint)).collect()
    }

    /// One `width`-bit net (used for multi-bit instance outputs).
    fn wide_net(&mut self, hint: &str, width: usize) -> Bus {
        let name = self.fresh_net_name(hint);
        match self.add_net(name, width, Kind::Wire) {
            Some(id) => self.net_bus(id, width),
            None => Vec::new(),
        }
    }

    // ---------------------------------------------------------------
    // Cells
    // ---------------------------------------------------------------

    /// Instantiate built-in cell `kind` with inputs `ins` (in the cell's
    /// declared pin order, e.g. `MUX2` = `[A, B, S]`) driving the existing
    /// wire `out`.  Unknown kinds and wrong pin counts are reported as errors.
    pub fn cell_into(&mut self, kind: &str, ins: &[Sig], out: Sig) {
        if self.err.is_some() {
            return;
        }
        let Some(sig) = BUILTIN_CELL_TYPES
            .get(kind)
            .filter(|s| s.outputs.len() == 1)
        else {
            self.fail(BuildError::UnknownCellKind(clip(kind)));
            return;
        };
        if sig.inputs.len() != ins.len() {
            self.fail(BuildError::BadPinCount {
                kind: clip(kind),
                expected: sig.inputs.len(),
                got: ins.len(),
            });
            return;
        }
        if !self.valid_bus(ins) || !self.valid_sig(out) || !self.charge(1) {
            return;
        }
        let mut pins: Vec<(&'static str, Sig)> = sig
            .inputs
            .iter()
            .copied()
            .zip(ins.iter().copied())
            .collect();
        pins.push((sig.outputs[0], out));
        let net = &self.nets[out.net as usize];
        let base = if net.width > 1 {
            format!("u_{}_{}", net.name, out.bit)
        } else {
            format!("u_{}", net.name)
        };
        let name = self.fresh_cell_name(&base);
        self.items.push(Item::Cell(PCell {
            name,
            kind: sig.name,
            pins,
        }));
    }

    /// Instantiate built-in cell `kind` and return its (new) output wire,
    /// named `{kind lowercase}_{n}`.
    pub fn cell(&mut self, kind: &str, ins: &[Sig]) -> Sig {
        let out = self.wire(&kind.to_lowercase());
        self.cell_into(kind, ins, out);
        out
    }

    /// The shared constant-0 (`false`) or constant-1 (`true`) signal.  One
    /// `CONST_x` cell is created per module on first use.
    pub fn konst(&mut self, bit: bool) -> Sig {
        let i = usize::from(bit);
        if let Some(s) = self.consts[i] {
            return s;
        }
        let s = self.cell(if bit { "CONST_1" } else { "CONST_0" }, &[]);
        self.consts[i] = Some(s);
        s
    }

    /// `BUF`: a plain copy of `a`.
    pub fn buf(&mut self, a: Sig) -> Sig {
        self.cell("BUF", &[a])
    }
    /// `NOT a`.
    pub fn not(&mut self, a: Sig) -> Sig {
        self.cell("NOT", &[a])
    }
    /// `a AND b`.
    pub fn and(&mut self, a: Sig, b: Sig) -> Sig {
        self.cell("AND2", &[a, b])
    }
    /// `a OR b`.
    pub fn or(&mut self, a: Sig, b: Sig) -> Sig {
        self.cell("OR2", &[a, b])
    }
    /// `a XOR b`.
    pub fn xor(&mut self, a: Sig, b: Sig) -> Sig {
        self.cell("XOR2", &[a, b])
    }
    /// `NOT (a AND b)`.
    pub fn nand(&mut self, a: Sig, b: Sig) -> Sig {
        self.cell("NAND2", &[a, b])
    }
    /// `NOT (a OR b)`.
    pub fn nor(&mut self, a: Sig, b: Sig) -> Sig {
        self.cell("NOR2", &[a, b])
    }
    /// `NOT (a XOR b)`: 1 when the inputs are equal.
    pub fn xnor(&mut self, a: Sig, b: Sig) -> Sig {
        self.cell("XNOR2", &[a, b])
    }

    /// Reduce `xs` with the widest available cell of family `fam`
    /// (`AND`/`OR`), grouping up to four at a time so the tree is balanced:
    ///
    /// ```text
    ///   8 inputs:  AND4 ─┐
    ///                    AND2 ── y        (2 levels, 3 cells)
    ///              AND4 ─┘
    /// ```
    ///
    /// Iterative (a loop over levels), never recursive.
    fn reduce_wide(&mut self, fam: &str, xs: &[Sig], identity: bool) -> Sig {
        if xs.is_empty() {
            return self.konst(identity);
        }
        let mut level: Vec<Sig> = xs.to_vec();
        while level.len() > 1 && self.err.is_none() {
            let mut next = Vec::with_capacity(level.len().div_ceil(4));
            for chunk in level.chunks(4) {
                next.push(match chunk {
                    [one] => *one,
                    many => self.cell(&format!("{fam}{}", many.len()), many),
                });
            }
            level = next;
        }
        level.first().copied().unwrap_or(DUMMY)
    }

    /// N-ary AND (balanced tree of AND2/AND3/AND4).  Empty input gives 1.
    pub fn and_n(&mut self, xs: &[Sig]) -> Sig {
        self.reduce_wide("AND", xs, true)
    }

    /// N-ary OR (balanced tree of OR2/OR3/OR4).  Empty input gives 0.
    pub fn or_n(&mut self, xs: &[Sig]) -> Sig {
        self.reduce_wide("OR", xs, false)
    }

    /// N-ary XOR (balanced tree of XOR2): the parity of `xs`.  Empty gives 0.
    pub fn xor_n(&mut self, xs: &[Sig]) -> Sig {
        if xs.is_empty() {
            return self.konst(false);
        }
        let mut level: Vec<Sig> = xs.to_vec();
        while level.len() > 1 && self.err.is_none() {
            let mut next = Vec::with_capacity(level.len().div_ceil(2));
            for chunk in level.chunks(2) {
                next.push(match chunk {
                    [a, b] => self.xor(*a, *b),
                    [one] => *one,
                    _ => DUMMY,
                });
            }
            level = next;
        }
        level.first().copied().unwrap_or(DUMMY)
    }

    /// N-ary NAND: one `NANDk` cell for up to 4 inputs, else `NOT(and_n)`.
    pub fn nand_n(&mut self, xs: &[Sig]) -> Sig {
        match xs.len() {
            2..=4 => self.cell(&format!("NAND{}", xs.len()), xs),
            _ => {
                let a = self.and_n(xs);
                self.not(a)
            }
        }
    }

    /// N-ary NOR: one `NORk` cell for up to 4 inputs, else `NOT(or_n)`.
    pub fn nor_n(&mut self, xs: &[Sig]) -> Sig {
        match xs.len() {
            2..=4 => self.cell(&format!("NOR{}", xs.len()), xs),
            _ => {
                let a = self.or_n(xs);
                self.not(a)
            }
        }
    }

    /// N-ary XNOR: `NOT(xor_n)` (one `XNOR2` for two inputs).
    pub fn xnor_n(&mut self, xs: &[Sig]) -> Sig {
        if let [a, b] = xs {
            return self.xnor(*a, *b);
        }
        let a = self.xor_n(xs);
        self.not(a)
    }

    /// 2-way multiplexer: `s ? b : a` (`MUX2`, pins `A, B, S`).
    ///
    /// ```text
    ///   s │ y
    ///   ──┼───
    ///   0 │ a
    ///   1 │ b
    /// ```
    pub fn mux(&mut self, a: Sig, b: Sig, s: Sig) -> Sig {
        self.cell("MUX2", &[a, b, s])
    }

    /// Apply `f` pairwise to two equal-width buses (error on mismatch).
    fn zip_bus(
        &mut self,
        what: &str,
        a: &Bus,
        b: &Bus,
        mut f: impl FnMut(&mut Self, Sig, Sig) -> Sig,
    ) -> Bus {
        if !self.check_eq(what, a.len(), b.len()) {
            return Vec::new();
        }
        a.iter().zip(b).map(|(&x, &y)| f(self, x, y)).collect()
    }

    /// Bitwise [`mux`](Self::mux) over two equal-width buses with a shared select.
    pub fn mux_bus(&mut self, a: &Bus, b: &Bus, s: Sig) -> Bus {
        self.zip_bus("mux_bus", a, b, |m, x, y| m.mux(x, y, s))
    }

    /// Bitwise NOT of a bus.
    pub fn not_bus(&mut self, a: &Bus) -> Bus {
        a.iter().map(|&x| self.not(x)).collect()
    }

    /// Bitwise AND of two equal-width buses.
    pub fn and_bus(&mut self, a: &Bus, b: &Bus) -> Bus {
        self.zip_bus("and_bus", a, b, |m, x, y| m.and(x, y))
    }

    /// Bitwise OR of two equal-width buses.
    pub fn or_bus(&mut self, a: &Bus, b: &Bus) -> Bus {
        self.zip_bus("or_bus", a, b, |m, x, y| m.or(x, y))
    }

    /// Bitwise XOR of two equal-width buses.
    pub fn xor_bus(&mut self, a: &Bus, b: &Bus) -> Bus {
        self.zip_bus("xor_bus", a, b, |m, x, y| m.xor(x, y))
    }

    /// A constant bus: bit `i` of `value`, `width` bits, LSB first.  Bits
    /// above 63 are 0.
    pub fn konst_bus(&mut self, value: u64, width: usize) -> Bus {
        if !self.check_width("konst_bus", width) {
            return Vec::new();
        }
        (0..width)
            .map(|i| self.konst(i < 64 && (value >> i) & 1 == 1))
            .collect()
    }

    // ---------------------------------------------------------------
    // Flip-flops
    // ---------------------------------------------------------------

    /// `DFF`: `q <- d` on the rising edge of `clk`.  Returns a new `q`.
    pub fn dff(&mut self, d: Sig, clk: Sig) -> Sig {
        self.cell("DFF", &[d, clk])
    }

    /// `DFF` driving the pre-allocated wire `q` (for feedback).
    pub fn dff_into(&mut self, d: Sig, clk: Sig, q: Sig) {
        self.cell_into("DFF", &[d, clk], q);
    }

    /// `DFF_R`: like `DFF` with an asynchronous active-high reset to 0.
    pub fn dff_r(&mut self, d: Sig, clk: Sig, rst: Sig) -> Sig {
        self.cell("DFF_R", &[d, clk, rst])
    }

    /// `DFF_R` driving the pre-allocated wire `q` (for feedback).
    pub fn dff_r_into(&mut self, d: Sig, clk: Sig, rst: Sig, q: Sig) {
        self.cell_into("DFF_R", &[d, clk, rst], q);
    }

    /// One `DFF_R` per bit, driving the pre-allocated bus `q`.
    pub fn dff_r_bus_into(&mut self, d: &Bus, clk: Sig, rst: Sig, q: &Bus) {
        if !self.check_eq("dff_r_bus_into", q.len(), d.len()) {
            return;
        }
        for (&di, &qi) in d.iter().zip(q) {
            self.dff_r_into(di, clk, rst, qi);
        }
    }

    /// Register with write enable and async reset, driving the pre-allocated
    /// bus `q`: per bit a `MUX2` feeding a `DFF_R`.
    ///
    /// ```text
    ///          ┌──── q (hold) ──┐
    ///          │          MUX2 ─┴─► DFF_R ─► q
    ///   d ─────┼──────────►  │       ▲   ▲
    ///   we ────┴──────────►  S      clk  rst
    /// ```
    pub fn reg_we_into(&mut self, d: &Bus, we: Sig, clk: Sig, rst: Sig, q: &Bus) {
        if !self.check_eq("reg_we_into", q.len(), d.len()) {
            return;
        }
        for (&di, &qi) in d.iter().zip(q) {
            let m = self.mux(qi, di, we);
            self.dff_r_into(m, clk, rst, qi);
        }
    }

    /// [`reg_we_into`](Self::reg_we_into) with a freshly allocated `q`, returned.
    pub fn reg_we(&mut self, d: &Bus, we: Sig, clk: Sig, rst: Sig) -> Bus {
        let q = self.wires("q", d.len());
        self.reg_we_into(d, we, clk, rst, &q);
        q
    }

    // ---------------------------------------------------------------
    // Sub-modules
    // ---------------------------------------------------------------

    /// Is a module called `name` already defined (here or in an enclosing scope)?
    pub fn has_module(&self, name: &str) -> bool {
        self.defs.modules.contains_key(name)
    }

    /// Define a child module `name`.  `f` receives a child builder that
    /// already knows every module defined so far (so blocks can nest); its
    /// result becomes one HNL module.  Errors inside the child (or a name
    /// clash, the nesting limit, or the module limit) are recorded here.
    ///
    /// The name must not be the top module, a module whose definition is in
    /// progress around this one, an existing module, or a built-in cell type.
    /// The closure must keep using the builder it is given: replacing it
    /// (`*m = NetlistBuilder::new(..)`) is detected and reported.
    pub fn define_module<F: FnOnce(&mut NetlistBuilder)>(&mut self, name: &str, f: F) {
        if !self.check_module_name(name) {
            return;
        }
        if self.has_module(name) {
            self.fail(BuildError::ModuleExists(clip(name)));
            return;
        }
        if name == self.name || self.ancestors.iter().any(|a| a == name) {
            self.fail(BuildError::DuplicateName(clip(name)));
            return;
        }
        if self.depth >= self.limits.max_module_depth {
            self.fail(BuildError::ModuleDepth {
                limit: self.limits.max_module_depth,
            });
            return;
        }
        if self.defs.modules.len() >= self.limits.max_modules {
            self.fail(BuildError::TooManyModules {
                limit: self.limits.max_modules,
            });
            return;
        }
        let mut child = NetlistBuilder::with_limits(name, self.limits);
        child.depth = self.depth + 1;
        child.ancestors = self.ancestors.clone();
        child.ancestors.push(self.name.clone());
        child.defs = std::mem::take(&mut self.defs);
        let child_id = child.id;
        f(&mut child);
        if child.id != child_id {
            // The closure swapped the child for another builder: its error
            // state and the modules defined so far are gone.  Fail closed.
            self.fail(BuildError::BadParameter(
                "define_module closure replaced its builder".to_string(),
            ));
            return;
        }
        let flat = child.flat_cells;
        let mut child_err = child.err.take();
        let (module, mut defs, into_err) = child.into_module();
        if child_err.is_none() {
            child_err = into_err;
        }
        if defs.modules.contains_key(name) {
            child_err.get_or_insert(BuildError::ModuleExists(clip(name)));
        }
        defs.flat.insert(name.to_string(), flat);
        defs.ports
            .insert(name.to_string(), Arc::new(module.ports.clone()));
        defs.modules.insert(name.to_string(), module);
        self.defs = defs;
        if let Some(e) = child_err {
            self.fail(e);
        }
    }

    /// Instantiate previously defined module `module` as cell `inst`.
    ///
    /// `conns` maps every **input** port to a bus of the same width.  Fresh
    /// wires are created for every output port and returned.  If a connected
    /// bus draws bits from several nets, `finish()` gathers them through
    /// `BUF` cells into one net (a `NetSlice` can only name one net).
    ///
    /// Everything the instance will cost is charged **before** any work is
    /// done: at least one cell (or the module's flattened cell count, if
    /// more), one BUF and one net bit per gathered bit, one pin per connected
    /// bit, and the output nets' bits.
    pub fn instance(&mut self, inst: &str, module: &str, conns: &[(&str, &Bus)]) -> InstOut {
        let mut out = InstOut::default();
        if !self.check_name(inst) {
            return out;
        }
        let Some(ports) = self.defs.ports.get(module).cloned() else {
            self.fail(BuildError::UnknownModule(clip(module)));
            return out;
        };
        let flat = self.defs.flat.get(module).copied().unwrap_or(0);
        if conns.len() > ports.len() {
            self.fail(BuildError::NoSuchInput {
                instance: clip(inst),
                port: "(too many connections)".to_string(),
            });
            return out;
        }
        // Price the instance first (all sizes here are lengths of slices the
        // caller already holds, so this loop is bounded by `ports.len()`).
        let mut conn_bits = 0usize;
        let mut gather = 0usize;
        for (_, bus) in conns {
            conn_bits = conn_bits.saturating_add(bus.len());
            if bus.windows(2).any(|w| w[0].net != w[1].net) {
                gather = gather.saturating_add(bus.len());
            }
        }
        let cost = flat.max(1).checked_add(gather);
        if !self.charge_pins(conn_bits) || !self.budget(cost) || !self.charge_bits(gather) {
            return out;
        }
        // (`charge_bits(gather)` above reserved the gather nets `finish()`
        // will add for buses that span several nets.)
        self.flat_cells += cost.unwrap_or(0);
        let pmap: HashMap<&str, &Port> = ports.iter().map(|p| (p.name.as_str(), p)).collect();
        let mut by_name: HashMap<&str, &Bus> = HashMap::with_capacity(conns.len());
        for (name, bus) in conns {
            match pmap.get(name) {
                Some(p) if p.direction == Direction::Input => {}
                _ => {
                    self.fail(BuildError::NoSuchInput {
                        instance: clip(inst),
                        port: clip(name),
                    });
                    return out;
                }
            }
            if by_name.insert(name, bus).is_some() {
                self.fail(BuildError::DuplicateName(clip(name)));
                return out;
            }
        }
        let cell_name = self.fresh_cell_name(inst);
        let mut pconns: Vec<(String, Bus)> = Vec::new();
        for p in ports.iter() {
            match p.direction {
                Direction::Input => {
                    let Some(bus) = by_name.get(p.name.as_str()) else {
                        self.fail(BuildError::Unconnected {
                            instance: clip(inst),
                            port: clip(&p.name),
                        });
                        return InstOut::default();
                    };
                    if !self.check_eq(
                        &format!("instance {} port {}", clip(inst), clip(&p.name)),
                        p.width as usize,
                        bus.len(),
                    ) || !self.valid_bus(bus)
                    {
                        return InstOut::default();
                    }
                    pconns.push((p.name.clone(), (**bus).clone()));
                }
                _ => {
                    let hint = format!("{inst}_{}", p.name);
                    let bus = if p.width == 1 {
                        vec![self.wire(&hint)]
                    } else {
                        self.wide_net(&hint, p.width as usize)
                    };
                    if self.err.is_some() {
                        return InstOut::default();
                    }
                    pconns.push((p.name.clone(), bus.clone()));
                    out.map.insert(p.name.clone(), bus);
                }
            }
        }
        self.items.push(Item::Inst(PInst {
            name: cell_name,
            module: module.to_string(),
            conns: pconns,
        }));
        out
    }

    /// The output bus `port` of an instance (empty, with an error recorded,
    /// if the module has no such output).
    pub fn out_bus(&mut self, o: &InstOut, port: &str) -> Bus {
        if self.err.is_some() {
            return Vec::new();
        }
        match o.get(port) {
            Some(b) => b.clone(),
            None => {
                self.fail(BuildError::UnknownPort(clip(port)));
                Vec::new()
            }
        }
    }

    /// The single bit on 1-bit output `port` of an instance.
    pub fn out_sig(&mut self, o: &InstOut, port: &str) -> Sig {
        let b = self.out_bus(o, port);
        match b.as_slice() {
            [s] => *s,
            _ => {
                self.fail(BuildError::WidthMismatch {
                    what: clip(port),
                    expected: 1,
                    got: b.len(),
                });
                DUMMY
            }
        }
    }

    // ---------------------------------------------------------------
    // finish
    // ---------------------------------------------------------------

    /// Finish and return the netlist: this module as `top`, plus every
    /// module defined with [`define_module`](Self::define_module), or the
    /// first error recorded while building.
    pub fn finish(mut self) -> Result<Netlist, BuildError> {
        if let Some(e) = self.err.take() {
            return Err(e);
        }
        let top = self.name.clone();
        let (module, mut defs, err) = self.into_module();
        if let Some(e) = err {
            return Err(e);
        }
        defs.modules.insert(top.clone(), module);
        let mut nl = Netlist::new(top);
        nl.modules = defs.modules.into_iter().collect();
        // Fail closed: whatever the builder returns as `Ok` is a netlist the
        // format itself accepts (single driver, rules R1..R10, limits).
        let report = nl.validate();
        if let Some(first) = report.errors.first() {
            let msg: String = first.escape_debug().take(200).collect();
            return Err(BuildError::Invalid(msg));
        }
        Ok(nl)
    }

    fn into_module(mut self) -> (Module, Defs, Option<BuildError>) {
        // 1. Decide which wires get renamed to output-port bits.
        let mut alias: HashMap<Sig, Sig> = HashMap::new();
        let mut bufs: Vec<(Sig, Sig)> = Vec::new();
        let drives = std::mem::take(&mut self.drives);
        // A multi-bit wire (an instance output) can only be renamed
        // all-or-nothing, and only onto bits of one single port net, because
        // the instance's slice names exactly one net.
        let mut wide_ok: HashMap<u32, bool> = HashMap::new();
        let mut first_drive: HashMap<Sig, Sig> = HashMap::new();
        for (d, s) in &drives {
            first_drive.entry(*s).or_insert(*d);
        }
        for net in 0..self.nets.len() as u32 {
            let n = &self.nets[net as usize];
            if n.kind == Kind::Wire && n.width > 1 {
                let mut dst_net = None;
                let mut ok = true;
                for bit in 0..n.width {
                    let src = Sig {
                        net,
                        bit,
                        owner: self.id,
                    };
                    match first_drive.get(&src) {
                        Some(d) if dst_net.is_none_or(|x| x == d.net) => dst_net = Some(d.net),
                        _ => ok = false,
                    }
                }
                wide_ok.insert(net, ok);
            }
        }
        for (dst, src) in drives {
            let n = &self.nets[src.net as usize];
            let renamable = n.kind == Kind::Wire
                && (n.width == 1 || wide_ok.get(&src.net).copied().unwrap_or(false));
            if renamable && !alias.contains_key(&src) {
                alias.insert(src, dst);
            } else {
                bufs.push((dst, src));
            }
        }
        let resolve = |s: Sig| -> Sig { alias.get(&s).copied().unwrap_or(s) };

        // 2. Ports, then surviving wires.
        let mut module = Module::new(self.name.clone());
        for &id in &self.port_order {
            let n = &self.nets[id as usize];
            let dir = if n.kind == Kind::Input {
                Direction::Input
            } else {
                Direction::Output
            };
            module.ports.push(Port::new(n.name.clone(), dir, n.width));
        }
        let mut gather_nets: Vec<Net> = Vec::new();

        // 3. Cells and instances, in creation order.
        let items = std::mem::take(&mut self.items);
        let mut gather_cells: Vec<Instance> = Vec::new();
        let mut buf_counter = 0usize;
        for item in &items {
            match item {
                Item::Cell(c) => {
                    let mut inst = Instance::new(c.name.clone(), c.kind);
                    for &(pin, s) in &c.pins {
                        let r = resolve(s);
                        let name = self.nets[r.net as usize].name.clone();
                        inst = inst.connect(pin, NetSlice::single(name, r.bit));
                    }
                    module.instances.push(inst);
                }
                Item::Inst(pi) => {
                    let mut inst = Instance::new(pi.name.clone(), pi.module.clone());
                    for (port, bus) in &pi.conns {
                        let res: Vec<Sig> = bus.iter().map(|&s| resolve(s)).collect();
                        let first_net = res.first().map(|s| s.net);
                        let same = res.iter().all(|s| Some(s.net) == first_net);
                        let slice = match res.first() {
                            Some(f) if same => NetSlice {
                                net: self.nets[f.net as usize].name.clone(),
                                bits: res.iter().map(|s| s.bit).collect(),
                            },
                            _ => {
                                // Gather bits of different nets into one fresh net.
                                let g = self.fresh_net_name(&format!("{}_{}", pi.name, port));
                                gather_nets.push(Net::new(g.clone(), res.len() as u32));
                                for (i, s) in res.iter().enumerate() {
                                    let bname =
                                        self.fresh_cell_name(&format!("u_gather_{buf_counter}"));
                                    buf_counter += 1;
                                    let src = self.nets[s.net as usize].name.clone();
                                    gather_cells.push(
                                        Instance::new(bname, "BUF")
                                            .connect("A", NetSlice::single(src, s.bit))
                                            .connect("Y", NetSlice::single(g.clone(), i as u32)),
                                    );
                                }
                                NetSlice {
                                    net: g,
                                    bits: (0..res.len() as u32).collect(),
                                }
                            }
                        };
                        inst = inst.connect(port.clone(), slice);
                    }
                    module.instances.push(inst);
                }
            }
        }
        module.instances.extend(gather_cells);

        // 4. BUFs for outputs that could not be renamed.
        for (n, (dst, src)) in bufs.into_iter().enumerate() {
            let s = resolve(src);
            let sname = self.nets[s.net as usize].name.clone();
            let dname = self.nets[dst.net as usize].name.clone();
            let cname = self.fresh_cell_name(&format!("u_buf_out_{n}"));
            module.instances.push(
                Instance::new(cname, "BUF")
                    .connect("A", NetSlice::single(sname, s.bit))
                    .connect("Y", NetSlice::single(dname, dst.bit)),
            );
        }
        // 5. Surviving wires last: by now every instance pin has looked up
        // the names it needs, so the names can be MOVED into the module
        // instead of copied (halving peak memory for netlists of millions
        // of one-bit nets).  Gather nets follow the wires, as before.
        let owner = self.id;
        module.nets.reserve(self.nets.len() + gather_nets.len());
        for (id, n) in self.nets.iter_mut().enumerate() {
            if n.kind != Kind::Wire {
                continue;
            }
            let renamed = alias.contains_key(&Sig {
                net: id as u32,
                bit: 0,
                owner,
            });
            if !renamed {
                module
                    .nets
                    .push(Net::new(std::mem::take(&mut n.name), n.width));
            }
        }
        module.nets.extend(gather_nets);
        let err = self.err.take();
        (module, std::mem::take(&mut self.defs), err)
    }
}
