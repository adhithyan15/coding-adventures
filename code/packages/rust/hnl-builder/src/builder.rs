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
//! * everything the builder stores, and everything `flatten()` would later
//!   expand, is charged to a budget in [`Limits`] before it is stored (see
//!   "Two ledgers" below);
//! * size arithmetic uses `checked_*` or saturating operations.
//!
//! A violation does not panic.  The builder records the **first**
//! [`BuildError`] and becomes inert: every later call returns a harmless
//! placeholder and allocates nothing.  [`NetlistBuilder::finish`] returns the
//! error.  This keeps circuit code readable (no `?` after every gate) while
//! making `finish()` the single, mandatory checkpoint.
//!
//! ## Two ledgers: what is stored, and what flattening would make of it
//!
//! A hierarchical netlist has two sizes, and a hostile caller can make either
//! one large while the other stays tiny:
//!
//! ```text
//!   STORED                               FLATTENED
//!   what sits in memory right now        what flatten() will expand it to
//!
//!   module leaf  { 10 cells }            top: 1000 x 10 = 10 000 cells
//!   module top   { 1000 x leaf }         (1010 stored items, 10 000 flat)
//!
//!   4095 modules x 100 000 cells         top instantiates none of them:
//!   (409 million stored items)           0 flat cells
//! ```
//!
//! So the builder keeps two ledgers.
//!
//! 1. **The storage ledger** is one number for the *whole netlist*: every
//!    module, port, net, cell, instance and pin, in every module, adds its
//!    estimated memory cost (see [`cost`]) to the same counter, which travels
//!    with the module definitions through every nested builder.  It is capped
//!    by [`Limits::max_stored_bytes`].  Sibling modules therefore share one
//!    budget; defining a second module does not start a fresh one.
//!
//! 2. **The flat ledger** is kept per module and *inherited* through
//!    instances: when module `top` instantiates `leaf`, everything `leaf`
//!    flattens to (cells, net bits, elementary steps, bytes, hierarchy depth)
//!    is added to `top`.  These are the quantities `Netlist::flatten()` in
//!    `gate-netlist-format` counts, with the same formulas, so a design the
//!    builder accepts is one `flatten()` can digest.
//!
//! `finish()` then runs `validate()` **and** `flatten()` on the result and
//! returns `Ok` only if both succeed, so `Ok` is a guarantee, not a
//! prediction.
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
//! them.  Definition nesting is bounded by [`Limits::max_module_depth`], the
//! instance hierarchy by the format's `MAX_HIER_DEPTH`, and the flat ledger
//! means a tower of "two instances of the child" cannot hide an exponential
//! blow-up.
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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use gate_netlist_format::{
    CellTypeSig, Direction, Instance, Module, Net, NetSlice, Netlist, Port, BUILTIN_CELL_TYPES,
    MAX_FLAT_BITS, MAX_FLAT_BYTES, MAX_FLAT_CELLS, MAX_FLAT_WORK, MAX_HIER_DEPTH, MAX_MODULES,
    MAX_NAME_LEN, MAX_TOTAL_BITS, MAX_WIDTH,
};

/// Source of builder identities.  Every [`NetlistBuilder`] (and every child
/// builder handed to a `define_module` closure) takes a fresh non-zero id,
/// and every [`Sig`] carries the id of the builder that made it.  The
/// counter only makes handles distinguishable; it never reaches the output.
///
/// It is 64 bits wide and **never wraps**.  A 32-bit counter repeats after
/// 2^32 builders (a few minutes of creating them in a loop), and a repeated
/// id makes a stale handle of a long-dead builder pass as a handle of the
/// current one.  At a billion builders a second, 2^64 takes 584 years; if it
/// is ever reached, [`issue_id`] refuses instead of starting over.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Take the next identity from `counter`, or `None` when it is exhausted.
/// `checked_add` inside `fetch_update` means the counter stops at
/// `u64::MAX` for good: no later call can ever succeed again.
fn issue_id(counter: &AtomicU64) -> Option<u64> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()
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
    owner: u64,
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

/// A [`Sig`] as the builder stores it: without the owner, which was checked
/// when the handle came in.  Eight bytes instead of sixteen, and it is what
/// every stored pin costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Pin {
    net: u32,
    bit: u32,
}

impl From<Sig> for Pin {
    fn from(s: Sig) -> Self {
        Pin {
            net: s.net,
            bit: s.bit,
        }
    }
}

/// Round a payload length up to the allocator's 16-byte granule (the same
/// rounding `gate-netlist-format`'s flatten accounting uses).
fn r16(n: usize) -> u64 {
    (n as u64).div_ceil(16) * 16
}

/// The memory cost model: what one stored thing is charged against
/// [`Limits::max_stored_bytes`], and what one flattened thing is charged
/// against [`Limits::max_flat_bytes`].
///
/// ## Why bytes, and not "cells" and "pins"
///
/// A count is only a memory bound if every counted thing costs the same.
/// They do not: an instance of a module with 4 000 ports costs a thousand
/// times what a `NOT` gate does, and a pin on a port with a 128-byte name
/// costs eight times a pin called `A`.  Charging bytes makes one budget
/// cover all of them, including the names.
///
/// ## Where the numbers come from
///
/// The per-record constants are the ones `gate-netlist-format` measured for
/// its own flatten accounting (`NET_BYTES`, `CONN_BYTES`, `INST_BYTES`,
/// `SET_SLOT_BYTES`, `BIT_BYTES`, `ENTRY_BYTES`): the finished [`Netlist`] is
/// made of exactly those records (`Net`, `Instance`, one `HashMap` entry per
/// connection), whether the builder emits them or `flatten()` copies them.
/// The flat formulas in `FlatAcc` must stay in step with
/// `gate-netlist-format/src/flatten.rs`; the storage formulas add what the
/// builder itself keeps while building (its own net table, name sets and pin
/// arena).  Names are rounded up to 16 bytes, as the allocator does.
pub mod cost {
    /// A net record: `Net`, its name header, bookkeeping.
    pub const NET: u64 = 128;
    /// One entry of a name set (`HashSet<String>`): header, control byte,
    /// load-factor slack.
    pub const SET_SLOT: u64 = 48;
    /// One instance record: the struct, two map headers, the type name.
    pub const INST: u64 = 192;
    /// One connection of an instance: map bucket, key header, `NetSlice`.
    pub const CONN: u64 = 176;
    /// One bound bit held while flattening (`Rc<str>` handle + bit index),
    /// and one net bit while validating.
    pub const BIT: u64 = 24;
    /// One scope entry while flattening (map slot, key header, `Vec` header).
    pub const ENTRY: u64 = 64;
    /// One module: the `Module` record, its entry in the netlist map, the
    /// shared port table and the flat summary (measured: 1.1 to 1.2 KiB
    /// each for 4 094 empty modules).
    pub const MODULE: u64 = 1280;
    /// One port, on top of its net: the `Port` record in the module and in
    /// the shared port table, and the name index entry.
    pub const PORT: u64 = 160;
    /// What a net costs besides its record in the finished netlist: the
    /// builder's own net record while building, then the tables
    /// `validate()` holds for it (measured: 249 000 one-bit wires peak at
    /// about 300 bytes each, during `validate()`).
    pub const BUILD_NET: u64 = 88;
    /// What the builder itself keeps per cell or instance while building:
    /// its own record and the cell-name set entry.
    pub const BUILD_ITEM: u64 = 112;
    /// What the builder keeps per stored pin bit (its 8-byte pin record),
    /// plus the 4-byte bit index in the emitted `NetSlice`.
    pub const PIN_BIT: u64 = 12;
    /// Room left for the decimal counter in a generated name (`usize::MAX`
    /// has 20 digits) plus its `_`.
    pub const COUNTER_DIGITS: usize = 21;
}

/// Resource limits.  Every limit is checked before the work it bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest port, bus or register width.
    pub max_width: usize,
    /// Largest number of cells in one module **after flattening** (an
    /// instance counts as itself plus everything its module flattens to,
    /// exactly as `flatten()` counts).
    pub max_cells: usize,
    /// Largest number of net **bits** in one module **after flattening**:
    /// the widths of its own ports and wires (counting instance outputs and
    /// the gather nets `finish()` adds) plus the net bits of every module it
    /// instantiates.  A net is at least one bit.
    pub max_nets: usize,
    /// Largest number of modules in one netlist, **counting the top module**.
    pub max_modules: usize,
    /// Deepest nesting of [`NetlistBuilder::define_module`] closures.
    pub max_module_depth: usize,
    /// Longest accepted name, in bytes.
    pub max_name_len: usize,
    /// Estimated bytes of everything stored in the **whole netlist**: every
    /// module, port, net, cell, instance and pin, charged with the [`cost`]
    /// model.  One budget shared by all modules.
    pub max_stored_bytes: usize,
    /// Bytes `flatten()` would charge for the top module (names, cloned
    /// cells, bound bits), in the units of the format's `MAX_FLAT_BYTES`.
    pub max_flat_bytes: usize,
}

impl Limits {
    /// The defaults.  The owner's rule (2026-12-07) is "about 10x the largest
    /// planned chip (about 25 000 cells), and every input, accepted or
    /// refused, inside 2 s and 256 MB for the whole process".  Where the
    /// format itself allows less than 10x, the format wins.
    ///
    /// | Builder limit | Default | Why this value |
    /// |---|---|---|
    /// | `max_width` | 4,096 | the format's `MAX_WIDTH` |
    /// | `max_cells` | 100,000 | the format's `MAX_FLAT_CELLS` (4x the largest planned chip; `flatten()` refuses more) |
    /// | `max_nets` (flat net bits) | 250,000 | 10x the ~25k nets of the largest planned chip, and 2.5x the cell cap so a design at the cell cap with one output bit per cell still fits |
    /// | `max_modules` | 4,096 | the format's `MAX_MODULES`, counting the top |
    /// | `max_module_depth` | 32 | closure nesting; the instance hierarchy is separately capped at the format's `MAX_HIER_DEPTH` (64) |
    /// | `max_name_len` | 128 | half the format's `MAX_NAME_LEN` |
    /// | `max_flat_bytes` | 100 MiB | the smallest round value at which a flat chain of 99 990 `NOT` cells flattens (it charges 98.6 MiB); the format's own ceiling is 128 MiB |
    /// | `max_stored_bytes` | 112 MiB | the smallest round value that stores that chain (109.1 MiB charged; the 512 x 32 register file charges 104.2 MiB, a 150 000-port instance 104.7 MiB, 249 000 one-bit wires 72.2 MiB) |
    ///
    /// Measured (README, "Worst case at the limits"): the most expensive
    /// design these defaults accept is a flat chain of 70 849 `MUX2` cells,
    /// 202 MB and 0.75 s including the `flatten()` that `finish()` runs.
    /// That leaves about 50 MB of the 256 MB envelope.
    ///
    /// The planned chips are far below both byte limits: 25 000 cells of
    /// three to four pins charge about 35 MiB to each ledger.  The format's
    /// flatten budget (128 MiB, about 90 000 four-pin cells) is what stops
    /// "10x" from being reachable for flat designs; the builder cannot grant
    /// more than `flatten()` will accept.
    ///
    /// Both byte limits can be raised to their hard ceilings
    /// ([`HARD_MAX_STORED_BYTES`], [`HARD_MAX_FLAT_BYTES`]).  The largest
    /// design that then still flattens (90 687 `MUX2` cells) peaks at 255 MB:
    /// the very edge of the envelope, which is why it is not the default.
    pub const DEFAULT: Limits = Limits {
        max_width: gate_netlist_format::MAX_WIDTH as usize,
        max_cells: gate_netlist_format::MAX_FLAT_CELLS as usize,
        max_nets: 250_000,
        max_modules: MAX_MODULES,
        max_module_depth: 32,
        max_name_len: 128,
        max_stored_bytes: 112 * 1024 * 1024,
        max_flat_bytes: 100 * 1024 * 1024,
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
/// Cap on declared net bits summed over **all** modules of one netlist (the
/// format's `MAX_TOTAL_BITS`; `validate()` refuses more).  With the default
/// [`Limits::max_stored_bytes`] the storage ledger stops a netlist long
/// before this.
pub const HARD_MAX_TOTAL_BITS: usize = MAX_TOTAL_BITS as usize;
/// Absolute ceiling on [`Limits::max_stored_bytes`]: 160 MiB.  A flat
/// design that charges the whole of the format's `MAX_FLAT_BYTES` (128 MiB)
/// when flattened stores about 1.1 times that, so more storage than this
/// could only hold a netlist `flatten()` refuses.
pub const HARD_MAX_STORED_BYTES: usize = 160 * 1024 * 1024;
/// Absolute ceiling on [`Limits::max_flat_bytes`]: the format's
/// `MAX_FLAT_BYTES`.
pub const HARD_MAX_FLAT_BYTES: usize = MAX_FLAT_BYTES as usize;
/// Cap on the elementary steps `flatten()` may spend on one top module (the
/// format's `MAX_FLAT_WORK`).
pub const HARD_MAX_FLAT_WORK: u64 = MAX_FLAT_WORK;

/// Why a build failed.  Strings in errors are clipped to 64 characters, and
/// [`fmt::Display`] escapes every one of them (control characters appear as
/// `\u{..}` text), whoever constructed the error.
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
    /// The flattened cell budget ([`Limits::max_cells`]) would be exceeded.
    TooManyCells { limit: usize },
    /// The flattened net-bit budget ([`Limits::max_nets`]) would be exceeded.
    TooManyNets { limit: usize },
    /// The module budget ([`Limits::max_modules`], which counts the top
    /// module) would be exceeded.
    TooManyModules { limit: usize },
    /// Module definitions are nested deeper than [`Limits::max_module_depth`].
    ModuleDepth { limit: usize },
    /// A size computation overflowed.
    Overflow(&'static str),
    /// A signal does not belong to this builder.
    ForeignSignal,
    /// A block parameter is out of its valid range (e.g. zero registers).
    BadParameter(String),
    /// A module or top name is the name of a built-in cell type, which would
    /// silently shadow it.
    ReservedName(String),
    /// The declared net bits summed over all modules would exceed the
    /// format's `MAX_TOTAL_BITS`.
    TooManyTotalBits { limit: usize },
    /// The netlist-wide storage budget ([`Limits::max_stored_bytes`]) would
    /// be exceeded.
    TooMuchStorage { limit: usize },
    /// Flattening would take more elementary steps than the format's
    /// `MAX_FLAT_WORK`.
    TooMuchFlatWork { limit: u64 },
    /// Flattening would charge more bytes than [`Limits::max_flat_bytes`].
    TooManyFlatBytes { limit: usize },
    /// The instance hierarchy would be deeper than the format's
    /// `MAX_HIER_DEPTH` (the top module is level 1).
    HierarchyTooDeep { limit: usize },
    /// A `define_module` closure panicked.  The builder it was called on is
    /// poisoned: nothing more is built and `finish()` returns this.
    Poisoned,
    /// The finished netlist failed `gate_netlist_format`'s `validate()`;
    /// the (escaped, capped) first message is attached.
    Invalid(String),
    /// The finished netlist is valid but `flatten()` refused it; the
    /// (escaped, capped) message is attached.  The ledgers are meant to
    /// refuse first, so this is the safety net (see the README: flattened
    /// names that collide are the known way to reach it).
    Unflattenable(String),
}

fn clip(s: &str) -> String {
    s.chars().take(64).collect()
}

/// A message from the format crate, clipped to 200 characters.  (It is
/// escaped when displayed, like every other string in an error.)
fn foreign_message(s: &str) -> String {
    s.chars().take(200).collect()
}

/// Displays text with everything except printable ASCII escaped: a newline
/// becomes `\n`, an escape character `\u{1b}`, a right-to-left override
/// `\u{202e}`.  Quotes are left alone so messages stay readable.
struct Shown<'a>(&'a str);

impl fmt::Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use fmt::Write;
        for c in self.0.chars() {
            if c == ' ' || c.is_ascii_graphic() {
                f.write_char(c)?;
            } else {
                write!(f, "{}", c.escape_default())?;
            }
        }
        Ok(())
    }
}

impl fmt::Display for BuildError {
    /// Every string field is printed escaped (names with `{:?}`, labels and
    /// messages through `Shown`), so an error
    /// built from hostile text (a name, or the `what` label of
    /// [`NetlistBuilder::check_width`]) cannot smuggle a newline or a
    /// terminal escape sequence into a log (CWE-117/150).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::InvalidName(n) => write!(f, "invalid name {n:?}"),
            BuildError::DuplicateName(n) => write!(f, "duplicate name {n:?}"),
            BuildError::ZeroWidth(w) => write!(f, "{}: width must be >= 1", Shown(w)),
            BuildError::WidthTooLarge { what, width, max } => {
                write!(f, "{}: width {width} exceeds the limit {max}", Shown(what))
            }
            BuildError::WidthMismatch {
                what,
                expected,
                got,
            } => {
                write!(f, "{}: expected width {expected}, got {got}", Shown(what))
            }
            BuildError::UnknownPort(p) => write!(f, "no such port {p:?}"),
            BuildError::UnknownModule(m) => write!(f, "no such module {m:?}"),
            BuildError::UnknownCellKind(k) => write!(f, "unknown cell kind {k:?}"),
            BuildError::BadPinCount {
                kind,
                expected,
                got,
            } => {
                write!(f, "{} takes {expected} inputs, got {got}", Shown(kind))
            }
            BuildError::Unconnected { instance, port } => {
                write!(
                    f,
                    "instance {}: input {port:?} unconnected",
                    Shown(instance)
                )
            }
            BuildError::NoSuchInput { instance, port } => {
                write!(f, "instance {}: no input port {port:?}", Shown(instance))
            }
            BuildError::DrivenTwice(p) => write!(f, "output {} driven twice", Shown(p)),
            BuildError::ModuleExists(m) => write!(f, "module {m:?} already defined"),
            BuildError::TooManyCells { limit } => write!(f, "more than {limit} cells"),
            BuildError::TooManyNets { limit } => write!(f, "more than {limit} nets"),
            BuildError::TooManyModules { limit } => write!(f, "more than {limit} modules"),
            BuildError::ModuleDepth { limit } => write!(f, "modules nested deeper than {limit}"),
            BuildError::Overflow(w) => write!(f, "arithmetic overflow computing {w}"),
            BuildError::ForeignSignal => write!(f, "signal does not belong to this builder"),
            BuildError::BadParameter(p) => write!(f, "bad parameter: {}", Shown(p)),
            BuildError::ReservedName(n) => write!(f, "name {n:?} is a built-in cell type"),
            BuildError::TooManyTotalBits { limit } => {
                write!(f, "more than {limit} net bits over all modules")
            }
            BuildError::TooMuchStorage { limit } => {
                write!(f, "more than {limit} bytes stored over all modules")
            }
            BuildError::TooMuchFlatWork { limit } => {
                write!(f, "flattening would take more than {limit} steps")
            }
            BuildError::TooManyFlatBytes { limit } => {
                write!(f, "flattening would need more than {limit} bytes")
            }
            BuildError::HierarchyTooDeep { limit } => {
                write!(f, "instance hierarchy deeper than {limit} levels")
            }
            BuildError::Poisoned => write!(f, "a define_module closure panicked"),
            BuildError::Invalid(m) => {
                write!(f, "netlist failed validation: {}", Shown(m))
            }
            BuildError::Unflattenable(m) => {
                write!(f, "netlist cannot be flattened: {}", Shown(m))
            }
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

/// A built-in cell.  Its pins live in the builder's pin arena, inputs first
/// and the single output last, starting at `start`; the count comes from the
/// cell type, so a cell needs no pin list of its own.
struct PCell {
    name: String,
    sig: &'static CellTypeSig,
    start: u32,
}

/// An instance of a user module.  `bits` holds the bits of every port, one
/// port after the other in the module's declaration order, so no port name
/// is copied per instance: the names live once, in the shared [`ModInfo`].
struct PInst {
    name: String,
    info: Arc<ModInfo>,
    bits: Vec<Pin>,
}

enum Item {
    Cell(PCell),
    Inst(PInst),
}

/// What every instance of one module shares: its ports, a name index into
/// them (so matching a connection is one hash lookup, built once per module
/// rather than once per instance), and what the module flattens to.
#[derive(Debug, Default)]
struct ModInfo {
    name: String,
    ports: Vec<Port>,
    index: HashMap<String, u32>,
    flat: FlatSum,
}

/// What one module costs `flatten()` every time it is instantiated: the
/// quantities `gate-netlist-format` counts, computed from the module as it
/// was emitted.
///
/// Counts are exact.  Bytes depend on where the module is instantiated: every
/// name inside it is prefixed with the instance path (`u_alu_u_fa0_`), so a
/// module's byte cost is a straight line in the prefix length `L`:
///
/// ```text
///   persistent(L) = pa + pb * L      names and records that stay
///   scope(L)      = sa + sb * L      bound bits held while the module
///                                    (and the deepest module below it)
///                                    is being expanded
/// ```
///
/// `pb` is simply "how many prefixed names does this module emit, counting
/// everything below it".  Names under a prefix are rounded up by 15 bytes
/// rather than to the next multiple of 16 (the exact rounding depends on
/// `L`), so the line never under-states what `flatten()` charges.
#[derive(Clone, Debug, Default)]
struct FlatSum {
    /// Instances `flatten()` expands: every cell, and every module instance.
    cells: u64,
    /// Net bits `flatten()` creates: the internal nets, recursively.
    bits: u64,
    /// Elementary steps to bind this module's ports and nets and expand its
    /// body.
    work: u64,
    /// Hierarchy levels including this module (a module without instances
    /// of other modules is 1).
    depth: usize,
    pa: u64,
    pb: u64,
    sa: u64,
    sb: u64,
    /// Per port (declaration order): how many flattened cell pins end up on
    /// the net bound to this port.  Each of them is re-emitted with the name
    /// of that net, which only the instantiating module knows.
    port_pins: Vec<u64>,
}

impl FlatSum {
    fn persistent(&self, prefix: usize) -> u64 {
        self.pa
            .saturating_add(self.pb.saturating_mul(prefix as u64))
    }

    fn scope(&self, prefix: usize) -> u64 {
        self.sa
            .saturating_add(self.sb.saturating_mul(prefix as u64))
    }
}

/// Where a pin's net lives, as far as flattening is concerned.
#[derive(Clone, Copy)]
enum NetRef {
    /// An internal net of this module: flattened, it is renamed with the
    /// instance prefix.  Carries the name length.
    Internal(usize),
    /// A port of this module (by position): flattened, it *is* whatever net
    /// the parent bound to it.  Carries the port's name length too, which is
    /// the net's name when this module is the top.
    Port(usize, usize),
}

/// Mirrors the accounting of `Netlist::flatten()` for one module while the
/// module is emitted, in two views at once:
///
/// * **as a child** (`sum`): the [`FlatSum`] its instances will inherit;
/// * **as the top** (`top`, `top_scope`): the exact bytes `flatten()` charges
///   when this module is the one being flattened.  The top has no prefix, so
///   its names are rounded exactly as the format rounds them.
///
/// The formulas below are the ones in `gate-netlist-format/src/flatten.rs`
/// (`fresh_net`, `step`, `flatten_module`); each method names the charge it
/// mirrors.  One thing is **not** modelled: when two flattened names collide
/// (`a_b` + `c` and `a` + `b_c`), the format renames one and charges a little
/// more.  The builder cannot see that without building the flat name set, so
/// `finish()` runs `flatten()` itself as the final word.
#[derive(Default)]
struct FlatAcc {
    sum: FlatSum,
    /// Steps to bind this module's ports and nets when it is instantiated
    /// (not spent when it is the top).
    frame_work: u64,
    /// Scope of the deepest child frame, as a line in this module's prefix.
    child_sa: u64,
    child_sb: u64,
    /// Bytes that stay charged when this module is the top.
    top: u64,
    /// The largest child frame when this module is the top.
    top_scope: u64,
    /// The largest "resolved bits" a single cell holds for a moment.
    transient: u64,
}

impl FlatAcc {
    fn add(slot: &mut u64, n: u64) {
        *slot = slot.saturating_add(n);
    }

    /// A port.  As a child: its bound bits and scope entry live in the frame
    /// (`step`: `resolved_bytes`, `ENTRY_BYTES + r16(port name)`), and binding
    /// costs one step per bit.  As the top: a scope entry and a name-set slot
    /// (`flatten_module`).
    fn port(&mut self, name: usize, width: u32) {
        let w = u64::from(width);
        Self::add(&mut self.sum.sa, cost::BIT * w + cost::ENTRY + r16(name));
        Self::add(&mut self.frame_work, w);
        Self::add(
            &mut self.top,
            cost::ENTRY + r16(name) + cost::BIT * w + cost::SET_SLOT + r16(name),
        );
        self.sum.port_pins.push(0);
    }

    /// An internal net (`fresh_net`): a flat net of the same width, its name
    /// stored twice for good and once in the scope.
    fn net(&mut self, name: usize, width: u32) {
        let (w, n) = (u64::from(width), name as u64);
        Self::add(&mut self.sum.bits, w);
        Self::add(&mut self.frame_work, 1 + w);
        Self::add(&mut self.sum.pa, cost::NET + cost::SET_SLOT + 2 * (n + 15));
        Self::add(&mut self.sum.pb, 2);
        Self::add(&mut self.sum.sa, cost::ENTRY + n + 15 + cost::BIT * w);
        Self::add(&mut self.sum.sb, 1);
        Self::add(
            &mut self.top,
            cost::ENTRY + r16(name) + cost::BIT * w + cost::NET + cost::SET_SLOT + 2 * r16(name),
        );
    }

    /// A built-in cell with one-bit pins (`step`, the built-in branch): one
    /// cloned record, its flat name twice, and per pin a connection, the pin
    /// name, the flat net name and a one-entry bit list.
    fn cell(&mut self, name: usize, pins: impl Iterator<Item = (usize, NetRef)>) {
        let n = name as u64;
        Self::add(&mut self.sum.cells, 1);
        Self::add(&mut self.sum.work, 1);
        Self::add(&mut self.sum.pa, cost::INST + cost::SET_SLOT + 2 * (n + 15));
        Self::add(&mut self.sum.pb, 2);
        Self::add(
            &mut self.top,
            cost::SET_SLOT + r16(name) + cost::INST + r16(name),
        );
        let mut count = 0u64;
        for (pin, net) in pins {
            count += 1;
            let fixed = cost::CONN + r16(pin) + r16(4);
            Self::add(&mut self.sum.pa, fixed);
            Self::add(&mut self.top, fixed);
            match net {
                NetRef::Internal(len) => {
                    Self::add(&mut self.sum.pa, len as u64 + 15);
                    Self::add(&mut self.sum.pb, 1);
                    Self::add(&mut self.top, r16(len));
                }
                NetRef::Port(i, len) => {
                    if let Some(c) = self.sum.port_pins.get_mut(i) {
                        *c = c.saturating_add(1);
                    }
                    Self::add(&mut self.top, r16(len));
                }
            }
        }
        // one step per connection and one per connection bit
        Self::add(&mut self.sum.work, 2 * count);
        self.transient = self.transient.max(cost::BIT * count);
    }

    /// An instance of a user module (`step`, the user-module branch): the
    /// child's whole cost at its prefix (`name` plus the `_` separator), and
    /// every cell pin below that ends on one of the child's ports now ends on
    /// the net connected here.
    fn inst(
        &mut self,
        name: usize,
        child: &FlatSum,
        conns: impl Iterator<Item = (usize, u32, NetRef)>,
    ) {
        let prefix = name + 1;
        Self::add(&mut self.sum.cells, 1 + child.cells);
        Self::add(&mut self.sum.bits, child.bits);
        Self::add(&mut self.sum.work, 1 + child.work);
        self.sum.depth = self.sum.depth.max(child.depth);
        Self::add(&mut self.sum.pa, child.persistent(prefix));
        Self::add(&mut self.sum.pb, child.pb);
        self.child_sa = self.child_sa.max(child.scope(prefix));
        self.child_sb = self.child_sb.max(child.sb);
        Self::add(
            &mut self.top,
            cost::SET_SLOT + r16(name) + child.persistent(prefix),
        );
        self.top_scope = self.top_scope.max(child.scope(prefix));
        for (port, width, net) in conns {
            Self::add(&mut self.sum.work, 1 + u64::from(width));
            let pins = child.port_pins.get(port).copied().unwrap_or(0);
            match net {
                NetRef::Internal(len) => {
                    Self::add(&mut self.sum.pa, pins.saturating_mul(len as u64 + 15));
                    Self::add(&mut self.sum.pb, pins);
                    Self::add(&mut self.top, pins.saturating_mul(r16(len)));
                }
                NetRef::Port(i, len) => {
                    if let Some(c) = self.sum.port_pins.get_mut(i) {
                        *c = c.saturating_add(pins);
                    }
                    Self::add(&mut self.top, pins.saturating_mul(r16(len)));
                }
            }
        }
    }

    /// Bytes `flatten()` charges at its peak when this module is the top.
    fn top_bytes(&self) -> u64 {
        self.top
            .saturating_add(self.top_scope)
            .saturating_add(self.transient)
    }

    /// The summary instances of this module inherit.
    fn into_sum(mut self) -> FlatSum {
        // the prefix string itself is charged once per instance (`step`)
        Self::add(&mut self.sum.pb, 1);
        self.sum.work = self.sum.work.saturating_add(self.frame_work);
        self.sum.depth += 1;
        self.sum.sa = self
            .sum
            .sa
            .saturating_add(self.child_sa)
            .saturating_add(self.transient);
        self.sum.sb = self.sum.sb.saturating_add(self.child_sb);
        self.sum
    }
}

/// Module definitions made so far, and the two netlist-wide counters.  The
/// same `Defs` travels through every nested builder, so children and
/// siblings share one budget.
#[derive(Default)]
struct Defs {
    modules: BTreeMap<String, Module>,
    info: BTreeMap<String, Arc<ModInfo>>,
    /// Declared net bits over every module (capped at
    /// [`HARD_MAX_TOTAL_BITS`]).
    total_bits: usize,
    /// The storage ledger: estimated bytes of everything stored in every
    /// module (capped at [`Limits::max_stored_bytes`]).
    stored: u64,
}

/// Outputs of an [`NetlistBuilder::instance`] call, by port name.  It shares
/// the module's port table instead of copying the port names.
#[derive(Debug, Clone, Default)]
pub struct InstOut {
    info: Option<Arc<ModInfo>>,
    /// `(port position, bus)`, in ascending port position.
    outs: Vec<(u32, Bus)>,
}

impl InstOut {
    /// The bus on output port `port`, if there is one.
    pub fn get(&self, port: &str) -> Option<&Bus> {
        let at = *self.info.as_ref()?.index.get(port)?;
        let i = self.outs.binary_search_by_key(&at, |(p, _)| *p).ok()?;
        self.outs.get(i).map(|(_, bus)| bus)
    }
}

/// How much of each budget a builder has used so far (see
/// [`NetlistBuilder::usage`]).  The flat figures are for the module being
/// built; `stored_bytes` and `total_bits` are for the whole netlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Charged against [`Limits::max_stored_bytes`] (all modules).
    pub stored_bytes: u64,
    /// Declared net bits over all modules.
    pub total_bits: usize,
    /// Charged against [`Limits::max_cells`].
    pub flat_cells: usize,
    /// Charged against [`Limits::max_nets`].
    pub flat_bits: usize,
    /// Charged against the format's `MAX_FLAT_WORK`.
    pub flat_work: u64,
    /// A lower bound of what will be charged against
    /// [`Limits::max_flat_bytes`]: cells and instances only.  The exact
    /// figure needs the final net names and is computed by `finish()`.
    pub flat_bytes: u64,
    /// Hierarchy levels below and including this module.
    pub flat_depth: usize,
}

/// Builds one module (plus any child modules defined inside it).
pub struct NetlistBuilder {
    name: String,
    /// Identity stamped on every `Sig` this builder issues (never 0, unless
    /// the identity counter is exhausted and the builder was born failed).
    id: u64,
    /// Names of the modules whose definitions are in progress around this one.
    ancestors: Vec<String>,
    limits: Limits,
    err: Option<BuildError>,
    depth: usize,
    /// Flat net bits of this module: its own declared bits plus what its
    /// instances flatten to.
    bits: usize,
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
    /// Pins of every built-in cell, one cell after the other.
    cell_pins: Vec<Pin>,
    /// Flat cells of this module, counting each instance as itself plus what
    /// its module flattens to.
    flat_cells: usize,
    /// Flat elementary steps of this module's body.
    flat_work: u64,
    /// Lower bound of the flat bytes (cells and instances).
    flat_bytes: u64,
    /// Deepest hierarchy below this module, counting this module.
    flat_depth: usize,
    /// Port net ids in declaration order.
    port_order: Vec<u32>,
    /// `(output port bit, source)` pairs recorded by `drive_output`.
    drives: Vec<(Pin, Pin)>,
    driven: HashSet<Pin>,
    consts: [Option<Sig>; 2],
    defs: Defs,
}

/// Holds the child builder while a `define_module` closure runs.
///
/// The child carries the module definitions and the netlist-wide counters
/// (they were moved into it so that it can add to them).  If the closure
/// panics and the caller catches the panic, the child is dropped during
/// unwinding; without this guard the parent would be left with **no**
/// modules, a storage ledger reset to zero and no error, and would happily
/// keep building.  The guard's `Drop` runs on that path only: it hands the
/// definitions back and poisons the parent.
struct ChildGuard<'a> {
    parent: &'a mut NetlistBuilder,
    child: Option<NetlistBuilder>,
}

impl Drop for ChildGuard<'_> {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            self.parent.defs = std::mem::take(&mut child.defs);
            self.parent.fail(BuildError::Poisoned);
        }
    }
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
        Self::with_counter(name, limits, &NEXT_ID)
    }

    fn with_counter(name: &str, limits: Limits, counter: &AtomicU64) -> Self {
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
            max_stored_bytes: limits.max_stored_bytes.min(HARD_MAX_STORED_BYTES),
            max_flat_bytes: limits.max_flat_bytes.min(HARD_MAX_FLAT_BYTES),
        };
        let id = issue_id(counter);
        let mut b = Self {
            name: name.chars().take(limits.max_name_len).collect(),
            id: id.unwrap_or(0),
            ancestors: Vec::new(),
            limits,
            // Out of identities: refuse to build rather than reuse one.
            err: match id {
                Some(_) => None,
                None => Some(BuildError::Overflow("builder identity")),
            },
            depth: 0,
            bits: 0,
            nets: Vec::new(),
            port_names: HashSet::new(),
            cell_names: HashSet::new(),
            counters: HashMap::new(),
            cell_counters: HashMap::new(),
            out_ports: HashMap::new(),
            items: Vec::new(),
            cell_pins: Vec::new(),
            flat_cells: 0,
            flat_work: 0,
            flat_bytes: 0,
            flat_depth: 1,
            port_order: Vec::new(),
            drives: Vec::new(),
            driven: HashSet::new(),
            consts: [None, None],
            defs: Defs::default(),
        };
        // The top module is a module too: it is charged like any other.
        if b.check_module_name(name) {
            b.charge_store(cost::MODULE + 3 * r16(name.len()));
        }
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

    /// How much of each budget has been used so far.
    pub fn usage(&self) -> Usage {
        Usage {
            stored_bytes: self.defs.stored,
            total_bits: self.defs.total_bits,
            flat_cells: self.flat_cells,
            flat_bits: self.bits,
            flat_work: self.flat_work,
            flat_bytes: self.flat_bytes,
            flat_depth: self.flat_depth,
        }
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
    ///
    /// `what` is a label for the error message.  It is clipped to 64
    /// characters when stored and escaped when the error is displayed, so it
    /// may safely be built from untrusted text.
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

    /// Require `got == expected` for `what` (a label, treated like the one
    /// of [`check_width`](Self::check_width)).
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

    /// Charge the flat ledger of this module: `cells` more flattened cells,
    /// `work` more elementary steps and `bytes` more (lower-bound) flat
    /// bytes.  All three are checked before anything is recorded.
    fn charge_flat(&mut self, cells: Option<usize>, work: u64, bytes: u64) -> bool {
        if !self.budget(cells) {
            return false;
        }
        let work = self.flat_work.saturating_add(work);
        let bytes = self.flat_bytes.saturating_add(bytes);
        if work > HARD_MAX_FLAT_WORK {
            self.fail(BuildError::TooMuchFlatWork {
                limit: HARD_MAX_FLAT_WORK,
            });
        } else if bytes > self.limits.max_flat_bytes as u64 {
            self.fail(BuildError::TooManyFlatBytes {
                limit: self.limits.max_flat_bytes,
            });
        } else {
            self.flat_cells += cells.unwrap_or(0);
            self.flat_work = work;
            self.flat_bytes = bytes;
        }
        self.err.is_none()
    }

    /// Charge `bytes` to the netlist-wide storage ledger, **before** the
    /// thing they pay for is stored.
    fn charge_store(&mut self, bytes: u64) -> bool {
        if self.err.is_some() {
            return false;
        }
        let total = self.defs.stored.saturating_add(bytes);
        if total > self.limits.max_stored_bytes as u64 {
            self.fail(BuildError::TooMuchStorage {
                limit: self.limits.max_stored_bytes,
            });
            return false;
        }
        self.defs.stored = total;
        true
    }

    /// Reserve `n` declared net bits in this module and in the whole netlist.
    fn charge_bits(&mut self, n: usize) -> bool {
        self.charge_net_bits(n, n)
    }

    /// Reserve `flat` net bits in this module's flat ledger, of which
    /// `declared` are declared here (and so also count towards the
    /// netlist-wide total; inherited bits were counted where they were
    /// declared).
    fn charge_net_bits(&mut self, flat: usize, declared: usize) -> bool {
        if self.err.is_some() {
            return false;
        }
        let module = self.bits.checked_add(flat);
        let total = self.defs.total_bits.checked_add(declared);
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

    /// Length of the name of net `net` (0 for a net that does not exist).
    fn net_name_len(&self, net: u32) -> usize {
        self.nets.get(net as usize).map_or(0, |n| n.name.len())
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
    ///
    /// The storage charge is the net record in the finished netlist, what
    /// the builder and `validate()` hold for it, four copies of the name
    /// (measured with 120-byte names: 3.5 copies at the peak) and, per bit,
    /// what `validate()` holds for it.
    fn add_net(&mut self, name: String, width: usize, kind: Kind) -> Option<u32> {
        let mut bytes = cost::NET
            + cost::BUILD_NET
            + 4 * r16(name.len())
            + cost::BIT.saturating_mul(width as u64);
        if kind != Kind::Wire {
            bytes += cost::PORT + 3 * r16(name.len());
        }
        if !self.charge_bits(width) || !self.charge_store(bytes) {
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
        match self.add_net(name.to_string(), width, kind) {
            Some(id) => {
                self.port_names.insert(name.to_string());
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
    ///
    /// The name is checked first, then the width: a bad name must be
    /// reported as a bad name (quoted and escaped), not echoed as the label
    /// of a width error.
    pub fn output_bus(&mut self, name: &str, bus: &Bus) {
        if !self.check_name(name) || !self.check_width(name, bus.len()) {
            return;
        }
        self.output(name, bus.len());
        self.drive_output(name, bus);
    }

    /// Declare a 1-bit output port driven by `sig`.
    pub fn output_sig(&mut self, name: &str, sig: Sig) {
        self.output_bus(name, &vec![sig]);
    }

    /// Storage and flat cost of `n` `BUF` cells that `finish()` may add
    /// (output buffers, gather buffers): each is a two-pin cell with a short
    /// generated name.
    fn charge_bufs(&mut self, n: usize) -> bool {
        let n64 = n as u64;
        // u_gather_{n} / u_buf_out_{n}: at most 32 bytes; nets counted apart
        let each = cost::INST + cost::BUILD_ITEM + 2 * 32 + 2 * (cost::CONN + 16 + 32 + 16);
        // flat: one step for the cell, two connections, two bits
        self.charge_flat(Some(n), n64.saturating_mul(5), 0)
            && self.charge_store(n64.saturating_mul(each))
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
        if bus.len() != width {
            let what = format!("output {}", clip(name));
            self.check_eq(&what, width, bus.len());
            return;
        }
        // One BUF per bit is charged even though most bits end up renamed
        // instead: which ones is only known at `finish()`.
        if !self.valid_bus(bus) || !self.charge_bufs(width) {
            return;
        }
        for (i, &src) in bus.iter().enumerate() {
            let dst = Pin {
                net: id as u32,
                bit: i as u32,
            };
            if !self.driven.insert(dst) {
                self.fail(BuildError::DrivenTwice(clip(name)));
                return;
            }
            self.drives.push((dst, src.into()));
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
    ///
    /// The cell is charged to both ledgers before it is stored: one flat
    /// cell, its flatten steps and bytes, and the bytes of its record, its
    /// name (twice: netlist and name set) and its pins.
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
        if !self.valid_bus(ins) || !self.valid_sig(out) {
            return;
        }
        let net = &self.nets[out.net as usize];
        let base = if net.width > 1 {
            format!("u_{}_{}", net.name, out.bit)
        } else {
            format!("u_{}", net.name)
        };
        let pins = ins.len() as u64 + 1;
        // The name may still grow a `_{k}` clash suffix; `k` counts cells,
        // which the storage ledger keeps far below 10^7.
        let mut store = cost::INST
            + cost::BUILD_ITEM
            + 2 * r16(base.len() + 8)
            + pins * (cost::CONN + 16 + r16(4) + cost::PIN_BIT);
        for s in ins.iter().chain(std::iter::once(&out)) {
            store += r16(self.net_name_len(s.net));
        }
        // flat lower bound: the top-level formula with the shortest names
        let flat = cost::SET_SLOT + cost::INST + 32 + pins * (cost::CONN + 48);
        if !self.charge_flat(Some(1), 1 + 2 * pins, flat) || !self.charge_store(store) {
            return;
        }
        let name = self.fresh_cell_name(&base);
        let start = self.cell_pins.len() as u32;
        self.cell_pins.extend(ins.iter().map(|&s| Pin::from(s)));
        self.cell_pins.push(out.into());
        self.items.push(Item::Cell(PCell { name, sig, start }));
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
    ///
    /// The child shares the netlist-wide storage ledger: what it stores is
    /// charged to the same budget as everything stored before it.
    ///
    /// If `f` panics and the panic is caught further up, this builder is
    /// **poisoned** ([`BuildError::Poisoned`]): the half-built child is gone,
    /// so nothing more is built and `finish()` reports it.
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
        // The top module (and every module still being defined around this
        // one) will be in the netlist too, so they count: `finish()` never
        // has to refuse a netlist for having one module too many.
        if self.defs.modules.len() + self.depth + 1 >= self.limits.max_modules {
            self.fail(BuildError::TooManyModules {
                limit: self.limits.max_modules,
            });
            return;
        }
        let defs = std::mem::take(&mut self.defs);
        let mut child = NetlistBuilder::with_limits(name, self.limits);
        // `with_limits` charged the child's module record to an empty
        // ledger; move that charge onto the shared one.
        let module_bytes = child.defs.stored;
        child.defs = defs;
        child.depth = self.depth + 1;
        child.ancestors = self.ancestors.clone();
        child.ancestors.push(self.name.clone());
        child.charge_store(module_bytes);
        let child_id = child.id;
        let mut guard = ChildGuard {
            parent: self,
            child: Some(child),
        };
        if let Some(c) = guard.child.as_mut() {
            f(c);
        }
        // The closure returned: disarm the guard and take the child back.
        let child = guard.child.take();
        drop(guard);
        if let Some(child) = child {
            self.adopt(name, child, child_id);
        }
    }

    /// Turn the finished child builder into a module and take back the
    /// shared definitions.
    fn adopt(&mut self, name: &str, mut child: NetlistBuilder, child_id: u64) {
        if child.id != child_id {
            // The closure swapped the child for another builder: its error
            // state and the modules defined so far are gone.  Fail closed.
            self.fail(BuildError::BadParameter(
                "define_module closure replaced its builder".to_string(),
            ));
            return;
        }
        let mut child_err = child.err.take();
        let (module, acc, mut defs, into_err) = child.into_module();
        if child_err.is_none() {
            child_err = into_err;
        }
        if defs.modules.contains_key(name) {
            child_err.get_or_insert(BuildError::ModuleExists(clip(name)));
        }
        let index = module
            .ports
            .iter()
            .enumerate()
            .map(|(i, p)| (p.name.clone(), i as u32))
            .collect();
        defs.info.insert(
            name.to_string(),
            Arc::new(ModInfo {
                name: name.to_string(),
                ports: module.ports.clone(),
                index,
                flat: acc.into_sum(),
            }),
        );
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
    /// Everything the instance will cost is charged **before** anything is
    /// stored, to both ledgers:
    ///
    /// * flat: the instance itself plus everything its module flattens to
    ///   (cells, net bits, steps, bytes), one level of hierarchy, and one
    ///   `BUF` and one net bit per gathered bit;
    /// * stored: the instance record, and for **every** port, input or
    ///   output, one connection with its port name, net name and bits.
    pub fn instance(&mut self, inst: &str, module: &str, conns: &[(&str, &Bus)]) -> InstOut {
        let mut out = InstOut::default();
        if !self.check_name(inst) {
            return out;
        }
        let Some(info) = self.defs.info.get(module).cloned() else {
            self.fail(BuildError::UnknownModule(clip(module)));
            return out;
        };
        if conns.len() > info.ports.len() {
            self.fail(BuildError::NoSuchInput {
                instance: clip(inst),
                port: "(too many connections)".to_string(),
            });
            return out;
        }
        // 1. Match every connection to its port: one hash lookup each, in a
        //    table as long as the module's port list (which was charged when
        //    the module was defined).
        let mut slots: Vec<Option<&Bus>> = vec![None; info.ports.len()];
        for (name, bus) in conns {
            let slot = info
                .index
                .get(*name)
                .map(|&i| i as usize)
                .filter(|&i| info.ports[i].direction == Direction::Input)
                .and_then(|i| slots.get_mut(i));
            let Some(slot) = slot else {
                self.fail(BuildError::NoSuchInput {
                    instance: clip(inst),
                    port: clip(name),
                });
                return out;
            };
            if slot.replace(bus).is_some() {
                self.fail(BuildError::DuplicateName(clip(name)));
                return out;
            }
        }
        // 2. Check every input and price the instance.  The loops run over
        //    the port list and over buses the caller already holds.
        let name_len = inst.len();
        let mut gather = 0usize;
        let mut pin_bits = 0u64;
        let mut out_bits = 0usize;
        let mut store = cost::INST + cost::BUILD_ITEM + 3 * r16(name_len + 8) + r16(module.len());
        for (p, slot) in info.ports.iter().zip(&slots) {
            let width = p.width as usize;
            pin_bits += u64::from(p.width);
            // The net this port will name: an existing net, or a net the
            // builder names `{inst}_{port}_{n}` (an output, or a gather net).
            let generated = name_len + 1 + p.name.len() + cost::COUNTER_DIGITS;
            let mut net_name = generated;
            if p.direction == Direction::Input {
                let Some(bus) = slot else {
                    self.fail(BuildError::Unconnected {
                        instance: clip(inst),
                        port: clip(&p.name),
                    });
                    return out;
                };
                if bus.len() != width {
                    // (the label is only built when it is needed)
                    let what = format!("instance {} port {}", clip(inst), clip(&p.name));
                    self.check_eq(&what, width, bus.len());
                    return out;
                }
                if !self.valid_bus(bus) {
                    return out;
                }
                if bus.windows(2).any(|w| w[0].net != w[1].net) {
                    // A gather net: `finish()` adds one net of this width,
                    // named `{inst}_{port}_{n}`, and one BUF per bit (the
                    // BUFs are charged below).  If the bits turn out to be
                    // renamed onto one output port instead, the connection
                    // names that port: charge the longest name there is.
                    gather = gather.saturating_add(width);
                    net_name = self.limits.max_name_len;
                    store = store.saturating_add(
                        cost::NET
                            + cost::BUILD_NET
                            + 4 * r16(generated)
                            + cost::BIT.saturating_mul(u64::from(p.width)),
                    );
                } else {
                    net_name = bus.first().map_or(0, |s| self.net_name_len(s.net));
                }
            } else {
                out_bits = out_bits.saturating_add(width);
            }
            store = store.saturating_add(
                cost::CONN
                    + r16(p.name.len())
                    + r16(net_name)
                    + cost::PIN_BIT.saturating_mul(u64::from(p.width)),
            );
        }
        // 3. Charge.  Flat: this instance, its module's flattened contents
        //    and one more level of hierarchy.
        let flat = &info.flat;
        if flat.depth >= MAX_HIER_DEPTH {
            self.fail(BuildError::HierarchyTooDeep {
                limit: MAX_HIER_DEPTH,
            });
            return out;
        }
        let cells = usize::try_from(flat.cells)
            .ok()
            .and_then(|c| c.checked_add(1));
        let work = 1 + info.ports.len() as u64 + pin_bits;
        let inherited_bits = usize::try_from(flat.bits).unwrap_or(usize::MAX);
        if !self.charge_flat(
            cells,
            work.saturating_add(flat.work),
            flat.persistent(name_len + 1),
        ) || !self.charge_bufs(gather)
            || !self.charge_net_bits(inherited_bits.saturating_add(gather), gather)
            || !self.bits_fit(out_bits)
            || !self.charge_store(store)
        {
            return out;
        }
        self.flat_depth = self.flat_depth.max(flat.depth + 1);
        // 4. Store: the bits of every port in port order, with fresh nets
        //    for the outputs (each net is charged as it is allocated).
        let cell_name = self.fresh_cell_name(inst);
        let mut bits: Vec<Pin> = Vec::with_capacity(pin_bits as usize);
        let mut outs: Vec<(u32, Bus)> = Vec::new();
        for (i, (p, slot)) in info.ports.iter().zip(&slots).enumerate() {
            match slot {
                Some(bus) => bits.extend(bus.iter().map(|&s| Pin::from(s))),
                None => {
                    let hint = format!("{inst}_{}", p.name);
                    let bus = if p.width == 1 {
                        vec![self.wire(&hint)]
                    } else {
                        self.wide_net(&hint, p.width as usize)
                    };
                    if self.err.is_some() {
                        return out;
                    }
                    bits.extend(bus.iter().map(|&s| Pin::from(s)));
                    outs.push((i as u32, bus));
                }
            }
        }
        self.items.push(Item::Inst(PInst {
            name: cell_name,
            info: Arc::clone(&info),
            bits,
        }));
        out.info = Some(info);
        out.outs = outs;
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
    ///
    /// ## What `Ok` promises
    ///
    /// `Ok(netlist)` means `netlist.validate()` reports no error **and**
    /// `netlist.flatten()` succeeds.  That is not a prediction: `finish()`
    /// runs both on the netlist it is about to return and fails closed
    /// ([`BuildError::Invalid`], [`BuildError::Unflattenable`]) if either
    /// objects.
    ///
    /// The flat ledger exists so that this last step is cheap and almost
    /// never the one that refuses: a design whose flattened size is over a
    /// limit is refused with a typed error by the call that pushed it over,
    /// or here by the exact byte check, before `flatten()` is even tried.
    pub fn finish(mut self) -> Result<Netlist, BuildError> {
        if let Some(e) = self.err.take() {
            return Err(e);
        }
        let top = self.name.clone();
        let limit = self.limits.max_flat_bytes;
        let (module, acc, mut defs, err) = self.into_module();
        if let Some(e) = err {
            return Err(e);
        }
        // The exact figure `flatten()` will charge for this top module (the
        // running `flat_bytes` was a lower bound: it could not know the
        // final net names).
        if acc.top_bytes() > limit as u64 {
            return Err(BuildError::TooManyFlatBytes { limit });
        }
        defs.modules.insert(top.clone(), module);
        let mut nl = Netlist::new(top);
        nl.modules = defs.modules.into_iter().collect();
        // Fail closed, twice.  Whatever the builder returns as `Ok` is a
        // netlist the format itself accepts (single driver, rules R1..R10,
        // limits) ...
        let report = nl.validate();
        if let Some(first) = report.errors.first() {
            return Err(BuildError::Invalid(foreign_message(first)));
        }
        // ... and one it can flatten.  The flat netlist is dropped again:
        // only the verdict is wanted here.
        if let Err(e) = nl.flatten() {
            return Err(BuildError::Unflattenable(foreign_message(&e.to_string())));
        }
        Ok(nl)
    }

    /// Emit this builder's module, and mirror what `flatten()` will count
    /// for it (see [`FlatAcc`]).
    fn into_module(mut self) -> (Module, FlatAcc, Defs, Option<BuildError>) {
        // 1. Decide which wires get renamed to output-port bits.
        let mut alias: HashMap<Pin, Pin> = HashMap::new();
        let mut bufs: Vec<(Pin, Pin)> = Vec::new();
        let drives = std::mem::take(&mut self.drives);
        // A multi-bit wire (an instance output) can only be renamed
        // all-or-nothing, and only onto bits of one single port net, because
        // the instance's slice names exactly one net.
        let mut wide_ok: HashMap<u32, bool> = HashMap::new();
        let mut first_drive: HashMap<Pin, Pin> = HashMap::new();
        for (d, s) in &drives {
            first_drive.entry(*s).or_insert(*d);
        }
        for net in 0..self.nets.len() as u32 {
            let n = &self.nets[net as usize];
            if n.kind == Kind::Wire && n.width > 1 {
                let mut dst_net = None;
                let mut ok = true;
                for bit in 0..n.width {
                    match first_drive.get(&Pin { net, bit }) {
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
        drop(first_drive);
        drop(wide_ok);
        let resolve = |s: Pin| -> Pin { alias.get(&s).copied().unwrap_or(s) };

        // 2. Ports.  `port_at[net]` is a port's position in the port list.
        let mut acc = FlatAcc::default();
        let mut module = Module::new(self.name.clone());
        let mut port_at: Vec<u32> = vec![u32::MAX; self.nets.len()];
        for (at, &id) in self.port_order.iter().enumerate() {
            let n = &self.nets[id as usize];
            let dir = if n.kind == Kind::Input {
                Direction::Input
            } else {
                Direction::Output
            };
            port_at[id as usize] = at as u32;
            acc.port(n.name.len(), n.width);
            module.ports.push(Port::new(n.name.clone(), dir, n.width));
        }
        let mut gather_nets: Vec<Net> = Vec::new();

        // 3. Cells and instances, in creation order.  The items are consumed
        //    so that their names move into the module instead of being
        //    copied.
        let items = std::mem::take(&mut self.items);
        let cell_pins = std::mem::take(&mut self.cell_pins);
        module.instances.reserve(items.len());
        let mut gather_cells: Vec<Instance> = Vec::new();
        let mut buf_counter = 0usize;
        for item in items {
            if self.err.is_some() {
                break;
            }
            match item {
                Item::Cell(c) => {
                    let names = c.sig.inputs.iter().chain(c.sig.outputs.iter());
                    let pins = cell_pins.iter().skip(c.start as usize);
                    let mut refs: Vec<(usize, NetRef)> = Vec::with_capacity(5);
                    let name_len = c.name.len();
                    let mut inst = Instance::new(c.name, c.sig.name);
                    for (&pin, &s) in names.zip(pins) {
                        let r = resolve(s);
                        self.top_up(s, r);
                        refs.push((pin.len(), self.net_ref(&port_at, r.net)));
                        let name = self.nets[r.net as usize].name.clone();
                        inst = inst.connect(pin, NetSlice::single(name, r.bit));
                    }
                    acc.cell(name_len, refs.into_iter());
                    module.instances.push(inst);
                }
                Item::Inst(pi) => {
                    let mut inst = Instance::new(pi.name.clone(), pi.info.name.clone());
                    let mut conns: Vec<(usize, u32, NetRef)> =
                        Vec::with_capacity(pi.info.ports.len());
                    let mut rest = pi.bits.as_slice();
                    for (at, port) in pi.info.ports.iter().enumerate() {
                        let (bus, tail) = rest.split_at(rest.len().min(port.width as usize));
                        rest = tail;
                        let res: Vec<Pin> = bus.iter().map(|&s| resolve(s)).collect();
                        let first_net = res.first().map(|s| s.net);
                        let same = res.iter().all(|s| Some(s.net) == first_net);
                        let slice = match (bus.first(), res.first()) {
                            (Some(&was), Some(&now)) if same => {
                                self.top_up(was, now);
                                conns.push((at, port.width, self.net_ref(&port_at, now.net)));
                                NetSlice {
                                    net: self.nets[now.net as usize].name.clone(),
                                    bits: res.iter().map(|s| s.bit).collect(),
                                }
                            }
                            _ => {
                                // Gather bits of different nets into one fresh net.
                                let g = self.fresh_net_name(&format!("{}_{}", pi.name, port.name));
                                acc.net(g.len(), port.width);
                                conns.push((at, port.width, NetRef::Internal(g.len())));
                                gather_nets.push(Net::new(g.clone(), res.len() as u32));
                                for (i, s) in res.iter().enumerate() {
                                    let bname =
                                        self.fresh_cell_name(&format!("u_gather_{buf_counter}"));
                                    buf_counter += 1;
                                    let src = self.nets[s.net as usize].name.clone();
                                    acc.cell(
                                        bname.len(),
                                        [
                                            (1, self.net_ref(&port_at, s.net)),
                                            (1, NetRef::Internal(g.len())),
                                        ]
                                        .into_iter(),
                                    );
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
                        inst = inst.connect(port.name.clone(), slice);
                    }
                    acc.inst(pi.name.len(), &pi.info.flat, conns.into_iter());
                    module.instances.push(inst);
                }
            }
        }
        drop(cell_pins);
        module.instances.extend(gather_cells);

        // 4. BUFs for outputs that could not be renamed.
        for (n, (dst, src)) in bufs.into_iter().enumerate() {
            let s = resolve(src);
            let sname = self.nets[s.net as usize].name.clone();
            let dname = self.nets[dst.net as usize].name.clone();
            let cname = self.fresh_cell_name(&format!("u_buf_out_{n}"));
            acc.cell(
                cname.len(),
                [
                    (1, self.net_ref(&port_at, s.net)),
                    (1, self.net_ref(&port_at, dst.net)),
                ]
                .into_iter(),
            );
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
        module.nets.reserve(self.nets.len() + gather_nets.len());
        for (id, n) in self.nets.iter_mut().enumerate() {
            if n.kind != Kind::Wire {
                continue;
            }
            let renamed = alias.contains_key(&Pin {
                net: id as u32,
                bit: 0,
            });
            if !renamed {
                acc.net(n.name.len(), n.width);
                module
                    .nets
                    .push(Net::new(std::mem::take(&mut n.name), n.width));
            }
        }
        module.nets.extend(gather_nets);
        let err = self.err.take();
        (module, acc, std::mem::take(&mut self.defs), err)
    }

    /// How flattening sees net `net` of this module (see [`NetRef`]).
    fn net_ref(&self, port_at: &[u32], net: u32) -> NetRef {
        let len = self.net_name_len(net);
        match port_at.get(net as usize) {
            Some(&at) if at != u32::MAX => NetRef::Port(at as usize, len),
            _ => NetRef::Internal(len),
        }
    }

    /// A pin was charged, when it was stored, for the name of the net it
    /// was on then (`was`).  If `finish()` renamed that wire to an output
    /// port with a longer name (`now`), every pin on it now carries the
    /// longer name: charge the difference before the name is copied.
    fn top_up(&mut self, was: Pin, now: Pin) {
        if was.net != now.net {
            let extra =
                r16(self.net_name_len(now.net)).saturating_sub(r16(self.net_name_len(was.net)));
            self.charge_store(extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identity counter stops at `u64::MAX`: it never wraps to an id
    /// that was issued before, and it never issues 0 (the placeholder's
    /// owner).
    #[test]
    fn identity_counter_refuses_instead_of_wrapping() {
        let c = AtomicU64::new(u64::MAX - 2);
        assert_eq!(issue_id(&c), Some(u64::MAX - 2));
        assert_eq!(issue_id(&c), Some(u64::MAX - 1));
        for _ in 0..3 {
            assert_eq!(issue_id(&c), None);
        }
        assert_eq!(c.load(Ordering::Relaxed), u64::MAX);
    }

    /// A builder that could not get an identity is born failed and inert.
    #[test]
    fn a_builder_without_an_identity_is_born_failed() {
        let c = AtomicU64::new(u64::MAX);
        let mut b = NetlistBuilder::with_counter("top", Limits::DEFAULT, &c);
        assert_eq!(b.error(), Some(&BuildError::Overflow("builder identity")));
        assert!(b.input("a", 4).is_empty());
        let w = b.wire("w");
        assert_eq!(w, b.placeholder());
        b.define_module("m", |_| panic!("an inert builder never runs a closure"));
        assert_eq!(
            b.finish().unwrap_err(),
            BuildError::Overflow("builder identity")
        );
    }

    /// Ids are distinct and non-zero in normal use.
    #[test]
    fn identities_are_distinct_and_non_zero() {
        let a = NetlistBuilder::new("a");
        let b = NetlistBuilder::new("b");
        assert!(a.id != 0 && b.id != 0 && a.id != b.id);
    }
}
