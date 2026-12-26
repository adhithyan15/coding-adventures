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
//! ## The third ledger: what reuse costs
//!
//! [`NetlistBuilder::define_once`] reuses a module only after building it a
//! second time, in a throw-away **reference** builder, and comparing.  That
//! rebuild is real work, yet it stores nothing in the netlist, so neither
//! ledger above sees it.  Left alone, a caller could ask for the same module
//! 100 000 times, or nest modules that each ask for their child twice (2^k
//! leaf builds for k levels), and no limit would notice.
//!
//! So everything a reference builder stores is also added to a **reuse
//! meter**.  So is everything stored by any builder that a `define_once`
//! build creates for itself (`NetlistBuilder::new` inside the closure): while
//! a `define_once` is running on this thread, a new builder takes that
//! netlist's meter and keeps it for life.  Otherwise a build could do
//! unlimited reuse work in builders of its own.
//!
//! ```text
//!   caller ──┬── reference 1 ──┬── nested reference ...
//!            │                 └── child modules
//!            └── reference 2
//!        one counter, shared by all of them, never refunded,
//!        capped at Limits::max_reuse_bytes (4 x max_stored_bytes)
//! ```
//!
//! A repeat therefore costs what the first build cost (in the same
//! storage-ledger bytes), and the pattern that runs away stops with
//! [`BuildError::TooMuchReuseWork`].  Three properties follow:
//!
//! * **time** spent on reuse is bounded, by that of building four netlists
//!   of the largest accepted size (charged builder work, that is: whatever
//!   else a closure computes, or builds on a thread it starts itself, is
//!   outside the bound);
//! * **memory** held by all the references alive at one moment (they nest,
//!   and each is suspended while the next one runs) is capped separately at
//!   `max_stored_bytes`: at most one more storage ledger;
//! * the netlist's own ledgers, and so [`NetlistBuilder::usage`] and every
//!   emitted byte, are exactly what they would be without the meter.
//!
//! Why four times?  The ordinary way to use a block is a helper that asks
//! for its module and then instantiates it, once per instance.  Rebuilding
//! the Ingot-4 ALU costs about as many bytes as one instance of it adds to
//! the flat ledger, so a budget of one storage ledger would refuse an ALU
//! farm (712 ALUs) that the netlist's own limits accept.  Four leaves that
//! room, and 100 000 requests for a module of any size are still refused.
//!
//! The meter is separate from the storage ledger on purpose: reference
//! builds are gone by the time `finish()` runs, so counting them as stored
//! would refuse designs for memory they never hold.
//!
//! Re-entrancy is the other hazard: a build that asks for the very name it
//! is defining would recurse until the stack overflows.  The names whose
//! `define_once` is in progress are kept on a stack that follows the
//! definitions into every child and reference builder; asking for one of
//! them is [`BuildError::RecursiveDefinition`], and the stack may be no
//! deeper than [`Limits::max_module_depth`] (which also stops a build that
//! invents a fresh name at every level).
//!
//! A closure can also *replace* the builder it was given
//! (`*b = NetlistBuilder::new("top")`), and a new builder remembers nothing.
//! So the names in progress are kept a second time **per thread**, one stack
//! for `define_once` and one for `define_module`, with the same two
//! refusals.  The per-thread stacks see every builder on the thread, so a
//! builder a closure creates on the side may not reuse a name that is being
//! defined around it either.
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

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::mem::size_of;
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
/// The counter only moves when `checked_add` succeeds, so it stops at
/// `u64::MAX` for good: no later call can ever succeed again.
///
/// This is the classic compare-and-swap loop, written out by hand.  (The
/// standard library's one-call form of it, `fetch_update`, is deprecated
/// in newer toolchains and its replacement, `try_update`, does not exist
/// in older ones; the hand-written loop compiles warning-free on both.)
///
/// ```text
///   read n ── n == MAX? ──yes──▶ None (exhausted, counter untouched)
///      ▲          │no
///      │          ▼
///      └─lost─ CAS(n → n+1) ──won──▶ Some(n)
/// ```
fn issue_id(counter: &AtomicU64) -> Option<u64> {
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let next = current.checked_add(1)?;
        match counter.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(previous) => return Some(previous),
            Err(seen) => current = seen,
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
/// ## The storage model counts allocations, not payload
///
/// Review round 3 measured a netlist of 199 650 one-port instances at 1.11
/// times what the previous model charged for it.  That model priced the
/// *payload* (a name of 1 byte costs 16) and an average hash-map entry.
/// Memory is not spent that way:
///
/// * **Every separate heap block has a floor.**  The allocator hands out
///   blocks of at least 32 bytes, in steps of 16, with 8 bytes of header:
///   [`cost::chunk`].  A one-byte name costs 32 bytes, not 16, and a finished
///   instance is made of many such blocks (its name, its type, and per
///   connection the pin name, the net name and the bit list).
/// * **A hash table is sized in powers of two and never smaller than four
///   buckets.**  The `connections` map of an instance with a single
///   connection is a 320-byte block, not "one entry":
///   [`cost::table`].
/// * **A growing `Vec` or hash table holds up to twice what it uses**, and
///   a hash table that is being regrown holds the old and the new table at
///   once: [`cost::grown`].  The builder's own tables are charged at that worst
///   point.  The vectors of the finished module are allocated at their
///   exact size, so they have no such slack.
///
/// Record sizes are not typed in: they are `size_of` the real types, so the
/// model follows the format if a field is added.
///
/// ## Three figures per stored thing
///
/// Memory is not all alive at once, so one thing is charged three figures
/// (the private `Cost`):
///
/// ```text
///   netlist  what it occupies in the finished `Netlist`, for good
///   build    what the builder keeps for it until its module is emitted
///   check    what `validate()` keeps for it while `finish()` checks it
/// ```
///
/// and the ledger compares `netlist + max(build, check)` with the limit:
/// the builder's tables are gone before `validate()` builds its own.
/// Adding all three would refuse a 100 000-cell design for memory that is
/// never alive together.
///
/// ## The flat model: the format's charge, and real memory
///
/// The flat constants ([`cost::NET`], [`cost::SET_SLOT`], [`cost::INST`],
/// [`cost::CONN`], [`cost::BIT`], [`cost::ENTRY`]) are the ones
/// `gate-netlist-format` charges in its own flatten accounting; the
/// formulas in `FlatAcc` must stay in step with
/// `gate-netlist-format/src/flatten.rs`.  The format's charge is itself a
/// payload model, so the flat ledger keeps a second figure built from the
/// allocator arithmetic above and compares the **larger** of the two with
/// [`Limits::max_flat_bytes`] (see `FlatAcc`, "two estimates").
pub mod cost {
    use gate_netlist_format::{Instance, Net, NetSlice, Port};
    use std::mem::size_of;

    // ------------------------------------------------------------------
    // Flat ledger: the format's own constants (flatten.rs).
    // ------------------------------------------------------------------

    /// Flat: a net record (`NET_BYTES`).
    pub const NET: u64 = 128;
    /// Flat: one entry of a name set (`SET_SLOT_BYTES`).
    pub const SET_SLOT: u64 = 48;
    /// Flat: one cloned instance record (`INST_BYTES`).
    pub const INST: u64 = 192;
    /// Flat: one cloned connection (`CONN_BYTES`).
    pub const CONN: u64 = 176;
    /// Flat: one bound bit held while flattening (`BIT_BYTES`).
    pub const BIT: u64 = 24;
    /// Flat: one scope entry while flattening (`ENTRY_BYTES`).
    pub const ENTRY: u64 = 64;
    /// Flat: the longest suffix `flatten()` appends to a colliding name
    /// (`_` and a `u32` counter), rounded up to the allocator's granule.
    pub const CLASH_SUFFIX: u64 = 16;

    // ------------------------------------------------------------------
    // Storage ledger: allocator arithmetic.
    // ------------------------------------------------------------------

    /// Bytes the allocator really uses for one heap block of `payload`
    /// bytes: an 8-byte header, rounded up to 16, never less than 32.
    /// Nothing is allocated for an empty payload.
    ///
    /// ```text
    ///   payload   0    1..=24   25..=40   41..=56   120    4 096
    ///   chunk     0    32       48        64        128    4 112
    /// ```
    pub const fn chunk(payload: usize) -> u64 {
        if payload == 0 {
            return 0;
        }
        let n = (payload as u64).saturating_add(8 + 15) / 16 * 16;
        if n < 32 {
            32
        } else {
            n
        }
    }

    /// Bytes of a hash table (`HashMap`/`HashSet`) holding `entries`
    /// entries of `slot` bytes each, allocated at its final size: the
    /// bucket count is the next power of two above `entries * 8 / 7` and
    /// at least 4, each bucket has one control byte, and 16 more control
    /// bytes trail the table.
    ///
    /// ```text
    ///   entries   1..=3   4..=7   8..=14   15..=28
    ///   buckets   4       8       16       32
    /// ```
    pub const fn table(entries: usize, slot: usize) -> u64 {
        if entries == 0 {
            return 0;
        }
        let buckets = if entries < 4 {
            4
        } else if entries < 8 {
            8
        } else {
            match entries
                .saturating_mul(8)
                .div_ceil(7)
                .checked_next_power_of_two()
            {
                Some(n) => n,
                None => usize::MAX,
            }
        };
        chunk(
            buckets
                .saturating_mul(slot.saturating_add(1))
                .saturating_add(16),
        )
    }

    /// Bytes per entry of a hash table that grows one entry at a time, at
    /// its worst moment: just after it doubled it is 7/16 full, and while
    /// it doubles the old table (half the size) is still there.  That is
    /// `3 * (slot + 1)` bytes of buckets for `7/8` of an entry.
    pub const fn grown(slot: usize) -> u64 {
        (slot as u64)
            .saturating_add(1)
            .saturating_mul(24)
            .div_ceil(7)
    }

    /// One `Net` of the finished module (its name is a separate block).
    pub const NET_REC: u64 = size_of::<Net>() as u64;
    /// One `Port` record (its name is a separate block).
    pub const PORT_REC: u64 = size_of::<Port>() as u64;
    /// One `Instance` of the finished module: two `String` headers and two
    /// map headers.  Its name, type and connection table are separate
    /// blocks.
    pub const INST_REC: u64 = size_of::<Instance>() as u64;
    /// One bucket of an instance's `connections` map: the key `String` and
    /// the `NetSlice` (two more headers).
    pub const CONN_SLOT: usize = size_of::<(String, NetSlice)>();

    /// One module: the `Module` record, its entries in the builder's
    /// module tables and in the netlist's module map (at its worst
    /// fill), the shared port table and flat summary, and the child
    /// builder itself while the module is open.  Measured: 4 094 empty
    /// modules use 0.3 to 0.6 KiB each.
    pub const MODULE: u64 = 1280;
    /// What `validate()` keeps per net while it checks a module, on top of
    /// its bits and of what grows with the name (see [`check_net`]).
    pub const CHECK_NET: u64 = 152;
    /// What `validate()` keeps per cell or instance record.
    pub const CHECK_RECORD: u64 = 24;

    /// What `validate()` keeps for one net of `width` bits whose name has
    /// `name` bytes.  Measured on one-bit wires at the table sizes where
    /// the cost per net is highest (just past a power of two): 241 bytes
    /// with 3-byte names, 292 with 52, 444 with 122.  The slope is about
    /// two bytes per name byte, so the model charges a block holding the
    /// name twice plus 70 bytes of text.
    ///
    /// ```text
    ///   name bytes    3     52     122
    ///   measured      241   292    444
    ///   charged       256   352    496
    /// ```
    pub const fn check_net(name: usize, width: u64) -> u64 {
        CHECK_NET
            .saturating_add(chunk(name.saturating_mul(2).saturating_add(70)))
            .saturating_add(CHECK_BIT.saturating_mul(width))
    }
    /// What `validate()` keeps per net bit.
    pub const CHECK_BIT: u64 = 24;
    /// What `validate()` keeps per connected pin bit.
    pub const CHECK_PIN: u64 = 12;
    /// What the builder keeps per driven output bit until the module is
    /// emitted: the drive pair (in a growing `Vec`), its entry in the
    /// "already driven" set and in the two rename maps, and the buffer
    /// list.
    pub const DRIVE: u64 = 2 * 16 + grown(8) + 2 * grown(16) + 2 * 16;
    /// Room left for the decimal counter in a generated name (`usize::MAX`
    /// has 20 digits) plus its `_`.
    pub const COUNTER_DIGITS: usize = 21;
}

/// What one stored thing costs, in the three figures of the [`cost`] model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cost {
    /// Bytes in the finished netlist.
    netlist: u64,
    /// Bytes the builder holds until the module is emitted.
    build: u64,
    /// Bytes `validate()` holds while checking.
    check: u64,
}

impl Cost {
    fn new(netlist: u64, build: u64, check: u64) -> Self {
        Cost {
            netlist,
            build,
            check,
        }
    }

    fn plus(self, o: Cost) -> Cost {
        Cost {
            netlist: self.netlist.saturating_add(o.netlist),
            build: self.build.saturating_add(o.build),
            check: self.check.saturating_add(o.check),
        }
    }

    fn times(self, n: u64) -> Cost {
        Cost {
            netlist: self.netlist.saturating_mul(n),
            build: self.build.saturating_mul(n),
            check: self.check.saturating_mul(n),
        }
    }

    /// The figure compared with the limit: the netlist plus whichever of
    /// the two transient tables is larger (they are never alive together).
    fn peak(self) -> u64 {
        self.netlist.saturating_add(self.build.max(self.check))
    }
}

/// `{hint}_{n}` built at its exact length.  `format!` grows its buffer by
/// doubling, so a name made with it can hold up to twice its length for as
/// long as it lives; a stored name must cost what the model charges.
fn joined(hint: &str, n: usize) -> String {
    let digits = n.to_string();
    let mut s = String::with_capacity(hint.len() + 1 + digits.len());
    s.push_str(hint);
    s.push('_');
    s.push_str(&digits);
    s
}

/// Room for the `_{k}` suffix a cell or instance name may get when the
/// name is already taken; `k` counts cells, which the ledgers keep far
/// below 10^7.
const NAME_SUFFIX: usize = 8;

/// What a wire costs: its `Net` and name in the module, the builder's own
/// record (in a growing `Vec`; the name moves into the module, so it is
/// counted once), and what `validate()` holds for it.
fn wire_cost(name: usize, width: u64) -> Cost {
    Cost::new(
        cost::NET_REC + cost::chunk(name),
        // (+ its slot in the port-position table and, for a wide wire, in
        // the rename table that `into_module` builds)
        2 * size_of::<NetInfo>() as u64 + 4 + cost::grown(size_of::<(u32, bool)>()),
        cost::check_net(name, width),
    )
}

/// What a port costs.  Its name is stored six times: in the module's port
/// list, in the shared port table and that table's index, in the builder's
/// net record and port-name set, and (outputs) in the output index.
fn port_cost(name: usize, width: u64) -> Cost {
    let c = cost::chunk(name);
    Cost::new(
        // module port, shared port table, its name index, its pin counter
        2 * cost::PORT_REC + 3 * c + cost::grown(size_of::<(String, u32)>()) + 8,
        // net record, port-name set, port order, output index
        2 * size_of::<NetInfo>() as u64
            + 3 * c
            + cost::grown(size_of::<String>())
            + 2 * 4
            + cost::grown(size_of::<(String, u32)>()),
        cost::check_net(name, width),
    )
}

/// What a new name-counter entry costs (one per distinct hint or clashing
/// base name): a slot of a growing map and the key.
fn counter_cost(key: usize) -> Cost {
    Cost::new(
        0,
        cost::grown(size_of::<(String, usize)>()) + cost::chunk(key),
        0,
    )
}

/// What a cell or instance record costs **without its connections**: the
/// `Instance`, its name and type, and the connection table sized for
/// `conns` entries; in the builder its own record (in a growing `Vec`) and
/// a second copy of the name in the name set.
fn record_cost(name: usize, type_name: usize, conns: usize) -> Cost {
    let name = cost::chunk(name + NAME_SUFFIX);
    Cost::new(
        cost::INST_REC + name + cost::chunk(type_name) + cost::table(conns, cost::CONN_SLOT),
        2 * size_of::<Item>() as u64 + cost::grown(size_of::<String>()) + name,
        cost::CHECK_RECORD,
    )
}

/// What one connection of `width` bits costs: three separate blocks in the
/// netlist (pin name, net name, bit list), the builder's 8-byte pin record
/// per bit (`doubled` when it sits in the growing pin arena of built-in
/// cells; an instance's pins are allocated at their exact size and charged
/// by the caller), and what `validate()` holds per pin bit.
fn conn_cost(pin: usize, net: usize, width: u64, doubled: bool) -> Cost {
    let bits = usize::try_from(width).unwrap_or(usize::MAX);
    Cost::new(
        cost::chunk(pin) + cost::chunk(net) + cost::chunk(bits.saturating_mul(4)),
        if doubled {
            width.saturating_mul(2 * size_of::<Pin>() as u64)
        } else {
            0
        },
        cost::CHECK_PIN.saturating_mul(width),
    )
}

/// Resource limits.  Every limit is checked before the work it bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest port, bus or register width.
    pub max_width: usize,
    /// Largest number of cells in one module **after flattening** (an
    /// instance counts as itself plus everything its module flattens to,
    /// as `flatten()` counts, or slightly more: see [`Usage::flat_cells`]).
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
    ///
    /// [`NetlistBuilder::define_once`] derives its own, separate budget
    /// from this figure: see [`Limits::max_reuse_bytes`].
    pub max_stored_bytes: usize,
    /// Bytes flattening the top module needs: the larger of what
    /// `flatten()` would charge against the format's `MAX_FLAT_BYTES`
    /// (assuming every prefixed name collides) and an estimate of what it
    /// really allocates (names, cloned cells, bound bits, tables).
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
    /// | `max_flat_bytes` | 120 MiB | the smallest round value at which the 512 x 32 register file flattens (the ledger estimates 116.6 MiB, 113.7 MiB really allocated; a flat chain of 99 990 `NOT` cells is estimated at 111.1 MiB) |
    /// | `max_stored_bytes` | 112 MiB | the smallest round value that stores that chain (109.2 MiB charged; the register file charges about 107 MiB, 249 000 one-bit wires 79.8 MiB) |
    ///
    /// The two ledgers are spent by the same process, and a caller can fill
    /// both: the storage ledger with modules nobody instantiates, the flat
    /// ledger with a small design that flattens to a lot.  Measured (README,
    /// "Worst case at the limits"): the worst such combination these defaults
    /// accept, with both ledgers on their accept boundary, peaks at 209 MiB
    /// and 0.66 s for the whole process; the most expensive single design is
    /// a flat chain of 70 031 `MUX2` cells at 196 MiB.  The release tests
    /// bind both at 230 MiB.
    ///
    /// The planned chips are far below both byte limits: 25 000 cells of
    /// three to four pins charge about 35 MiB to each ledger.  Memory, not
    /// the cell count, is what stops "10x" from being reachable for every
    /// flat design: 100 000 two-pin cells fit, 100 000 four-pin cells do not.
    ///
    /// Both byte limits can be raised to their hard ceilings
    /// ([`HARD_MAX_STORED_BYTES`], [`HARD_MAX_FLAT_BYTES`]).  The worst
    /// combination that is then accepted peaks at 223 MiB; the ceilings are
    /// set so that it stays inside 256 MB, which is why the storage ceiling
    /// is only 8 MiB above the default.
    pub const DEFAULT: Limits = Limits {
        max_width: gate_netlist_format::MAX_WIDTH as usize,
        max_cells: gate_netlist_format::MAX_FLAT_CELLS as usize,
        max_nets: 250_000,
        max_modules: MAX_MODULES,
        max_module_depth: 32,
        max_name_len: 128,
        max_stored_bytes: 112 * 1024 * 1024,
        max_flat_bytes: 120 * 1024 * 1024,
    };
}

impl Limits {
    /// The bytes [`NetlistBuilder::define_once`] may rebuild, over a whole
    /// netlist, to check that a module can be reused: four times
    /// [`max_stored_bytes`](Self::max_stored_bytes).
    pub fn max_reuse_bytes(&self) -> usize {
        self.max_stored_bytes.saturating_mul(4)
    }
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
/// Absolute ceiling on [`Limits::max_stored_bytes`]: 120 MiB.  It was
/// 160 MiB until review round 3 showed that the two byte ledgers add up in
/// one process: with both limits at their ceilings, a full storage ledger
/// beside a full flat ledger then peaked at 310 MiB.  With this ceiling the
/// same combination peaks at 223 MiB, and the largest flat design that fits
/// both ledgers (75 935 `MUX2` cells) at 211 MiB.
pub const HARD_MAX_STORED_BYTES: usize = 120 * 1024 * 1024;
/// Absolute ceiling on [`Limits::max_flat_bytes`]: the format's
/// `MAX_FLAT_BYTES`.
pub const HARD_MAX_FLAT_BYTES: usize = MAX_FLAT_BYTES as usize;
/// Cap on the elementary steps `flatten()` may spend on one top module (the
/// format's `MAX_FLAT_WORK`).
pub const HARD_MAX_FLAT_WORK: u64 = MAX_FLAT_WORK;

/// Why a build failed.  Strings in errors are clipped to 64 characters, and
/// [`fmt::Display`] escapes every one of them (control characters appear as
/// `\u{..}` text), whoever constructed the error.
///
/// New kinds of refusal may be added, so a `match` outside this crate needs
/// a wildcard arm.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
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
    /// The work spent rebuilding modules to check their reuse
    /// ([`NetlistBuilder::define_once`]) would exceed
    /// [`Limits::max_reuse_bytes`], or the reference builds alive at once
    /// would hold more than [`Limits::max_stored_bytes`].  `limit` is the
    /// one that was hit.
    TooMuchReuseWork { limit: usize },
    /// A [`NetlistBuilder::define_once`] or
    /// [`NetlistBuilder::define_module`] closure asked for a module whose own
    /// definition is still in progress.
    RecursiveDefinition(String),
    /// A `define_module` or `define_once` closure panicked.  The builder it
    /// was called on is poisoned: nothing more is built and `finish()`
    /// returns this.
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

/// Displays a name in double quotes with the same escaping as [`Shown`],
/// plus `"` and `\\` themselves.  (`{:?}` is not enough: it leaves
/// invisible but "printable" characters such as U+3164 HANGUL FILLER,
/// U+115F and U+2800 BRAILLE BLANK as they are, so two different names
/// could look the same in a log.)
struct Quoted<'a>(&'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use fmt::Write;
        f.write_char('"')?;
        for c in self.0.chars() {
            if c != '"' && c != '\\' && (c == ' ' || c.is_ascii_graphic()) {
                f.write_char(c)?;
            } else {
                write!(f, "{}", c.escape_default())?;
            }
        }
        f.write_char('"')
    }
}

impl fmt::Display for BuildError {
    /// Every string field is printed escaped (names through `Quoted`,
    /// labels and messages through `Shown`: only printable ASCII is ever
    /// written as it is), so an error
    /// built from hostile text (a name, or the `what` label of
    /// [`NetlistBuilder::check_width`]) cannot smuggle a newline or a
    /// terminal escape sequence into a log (CWE-117/150).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::InvalidName(n) => write!(f, "invalid name {}", Quoted(n)),
            BuildError::DuplicateName(n) => write!(f, "duplicate name {}", Quoted(n)),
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
            BuildError::UnknownPort(p) => write!(f, "no such port {}", Quoted(p)),
            BuildError::UnknownModule(m) => write!(f, "no such module {}", Quoted(m)),
            BuildError::UnknownCellKind(k) => write!(f, "unknown cell kind {}", Quoted(k)),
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
                    "instance {}: input {} unconnected",
                    Shown(instance),
                    Quoted(port)
                )
            }
            BuildError::NoSuchInput { instance, port } => {
                write!(
                    f,
                    "instance {}: no input port {}",
                    Shown(instance),
                    Quoted(port)
                )
            }
            BuildError::DrivenTwice(p) => write!(f, "output {} driven twice", Shown(p)),
            BuildError::ModuleExists(m) => write!(f, "module {} already defined", Quoted(m)),
            BuildError::TooManyCells { limit } => write!(f, "more than {limit} cells"),
            BuildError::TooManyNets { limit } => write!(f, "more than {limit} nets"),
            BuildError::TooManyModules { limit } => write!(f, "more than {limit} modules"),
            BuildError::ModuleDepth { limit } => write!(f, "modules nested deeper than {limit}"),
            BuildError::Overflow(w) => write!(f, "arithmetic overflow computing {w}"),
            BuildError::ForeignSignal => write!(f, "signal does not belong to this builder"),
            BuildError::BadParameter(p) => write!(f, "bad parameter: {}", Shown(p)),
            BuildError::ReservedName(n) => write!(f, "name {} is a built-in cell type", Quoted(n)),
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
            BuildError::TooMuchReuseWork { limit } => {
                write!(f, "more than {limit} bytes rebuilt to check module reuse")
            }
            BuildError::RecursiveDefinition(m) => {
                write!(f, "module {} is defined in terms of itself", Quoted(m))
            }
            BuildError::Poisoned => write!(f, "a define_module or define_once closure panicked"),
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
/// Counts are upper bounds, exact for most designs: `cells`, `bits` and
/// `work` are what `flatten()` counts, except that an output driven by a
/// signal that already has a name is charged the `BUF` and the steps of the
/// general case when it is driven (the builder may later emit a rename
/// instead), and that the top module's own ports count as flat bits.
/// Bytes depend on where the module is instantiated: every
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
    /// Nets `flatten()` creates for one instance of this module (its own
    /// wires and everything below).
    nets: u64,
    /// The same two lines in **real** bytes (see [`FlatAcc`], "two
    /// estimates"): `rpa + rpb * L` and `rsa + rsb * L`.
    rpa: u64,
    rpb: u64,
    rsa: u64,
    rsb: u64,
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

    fn real_persistent(&self, prefix: usize) -> u64 {
        self.rpa
            .saturating_add(self.rpb.saturating_mul(prefix as u64))
    }

    fn real_scope(&self, prefix: usize) -> u64 {
        self.rsa
            .saturating_add(self.rsb.saturating_mul(prefix as u64))
    }
}

/// `chunk(x + L) <= chunk(x) + 15 + L`: the block of a name of `x` bytes
/// that will be prefixed with `L` more, as a line in `L`.  `x` already
/// includes room for the clash suffix `flatten()` may append.
fn prefixed(x: usize) -> u64 {
    cost::chunk(x + CLASH) + 15
}

/// The longest suffix `flatten()` appends to a colliding name: `_` and a
/// `u32` counter.
const CLASH: usize = 11;

/// One entry of `flatten()`'s clash-counter map (a growing map keyed by the
/// colliding name), on top of the key itself.
const CLASH_ENTRY: u64 = cost::grown(size_of::<(String, u32)>());

/// One entry of a `flatten()` scope (a growing map from a local name to
/// its bound bits), on top of the key and the bit list.
const SCOPE_ENTRY: u64 = cost::grown(size_of::<(String, Vec<u8>)>());

/// One bound bit in a scope: an `Rc<str>` handle and a bit index.
const BOUND_BIT: usize = 24;

/// What `flatten()` allocates whatever the design: the output netlist's
/// maps and module record, the walker's stacks and sets at their first
/// size, the formatted prefixes of the top.  Measured at about 10 KiB on
/// one-cell designs (`tests/flat_ledger_alloc.rs`); priced at 16 KiB.
const FLATTEN_BASE: u64 = 16 * 1024;

/// One bucket of `flatten()`'s per-instance `resolved` table: a borrowed
/// pin name and that pin's bit list (`(&str, Vec<FlatBit>)`).
const RESOLVED_SLOT: usize = size_of::<(&str, Vec<u8>)>();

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
/// mirrors.
///
/// ## Two estimates
///
/// Review round 3 found the mirror 21% under what really happens for one
/// family of designs, and the format's charge itself under real memory.
/// The ledger therefore computes two figures and uses the larger:
///
/// * **E, the format's charge, collisions included.**  When two flattened
///   names collide (`a_b` + `c` against `a` + `b_c`), the format renames
///   one, and charges one more name-set entry and one more copy of the
///   name.  The builder cannot know which names will collide without
///   building the flat name set, so it charges that extra for **every**
///   name that gets a prefix (every net and every cell below the top), and
///   [`cost::CLASH_SUFFIX`] more for every pin that might name a renamed
///   net.  E is therefore never below what `flatten()` charges; for a
///   hierarchical design it is up to about twice that.  A flat top module
///   has no prefixed names, cannot collide, and is charged exactly.
/// * **R, the real allocations** (`rtop`, `rpa`, ...): every `String`,
///   `Vec` and hash table `flatten()` allocates, priced with
///   [`cost::chunk`], [`cost::table`] and [`cost::grown`], including the
///   result vectors at their final capacity, the name tables and the clash
///   counters, the per-instance pin list and `resolved` table, and a fixed
///   [`FLATTEN_BASE`].  Measured against a counting allocator
///   (`tests/flat_ledger_alloc.rs` asserts it), R is 1.02 to 1.03 times
///   the real peak of `flatten()` for large flat designs, about 1.05 for
///   one instance with tens of thousands of ports, and 1.2 to 1.8 for
///   hierarchical designs, where it over-charges.
///
/// `finish()` still runs `flatten()` itself as the final word; with E an
/// upper bound, `Unflattenable` is a safety net and not an expected
/// answer.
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
    // ---- the real estimate (see "two estimates" above) ----
    /// Real bytes that stay allocated when this module is the top, without
    /// the tables whose size depends on totals (`real_top_bytes` adds them).
    rtop: u64,
    /// The largest child frame, in real bytes, when this module is the top.
    rtop_scope: u64,
    /// Real scope of the deepest child frame, as a line in the prefix.
    rchild_sa: u64,
    rchild_sb: u64,
    /// This module's own ports, wires, items (cells and instances) and
    /// built-in cells; and the nets and cells its instances flatten to.
    own_ports: u64,
    own_nets: u64,
    own_items: u64,
    own_cells: u64,
    child_nets: u64,
    child_cells: u64,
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
        // real: the bound-bit list and the scope entry with its key; as the
        // top also the name in the used-names set and the `Rc<str>` name
        let bits = cost::chunk(BOUND_BIT.saturating_mul(width as usize));
        Self::add(&mut self.sum.rsa, SCOPE_ENTRY + cost::chunk(name) + bits);
        Self::add(
            &mut self.rtop,
            2 * cost::chunk(name) + cost::chunk(name + 16) + bits,
        );
        Self::add(&mut self.own_ports, 1);
    }

    /// An internal net (`fresh_net`): a flat net of the same width, its name
    /// stored twice for good and once in the scope.
    fn net(&mut self, name: usize, width: u32) {
        let (w, n) = (u64::from(width), name as u64);
        Self::add(&mut self.sum.bits, w);
        Self::add(&mut self.frame_work, 1 + w);
        // ... and, if the prefixed name collides with one already used,
        // one more name-set entry and a third copy of the name: charged
        // for EVERY net, because nearly every one can be made to collide.
        Self::add(
            &mut self.sum.pa,
            cost::NET + 2 * cost::SET_SLOT + 3 * (n + 15),
        );
        Self::add(&mut self.sum.pb, 3);
        Self::add(&mut self.sum.sa, cost::ENTRY + n + 15 + cost::BIT * w);
        Self::add(&mut self.sum.sb, 1);
        Self::add(
            &mut self.top,
            cost::ENTRY + r16(name) + cost::BIT * w + cost::NET + cost::SET_SLOT + 2 * r16(name),
        );
        // real, as a child: the name in the flat `Net` and in the used-names
        // set, a clash-counter entry keyed by the name; in the scope an
        // entry keyed by the LOCAL name, the `Rc<str>` flat name and the
        // bound bits.  As the top: the name three times (net, set, scope
        // key), the `Rc<str>` and the bits.  (`Net` records and the name
        // tables themselves are sized from the totals in `real_top_bytes`.)
        let bits = cost::chunk(BOUND_BIT.saturating_mul(width as usize));
        Self::add(&mut self.sum.nets, 1);
        Self::add(&mut self.own_nets, 1);
        Self::add(
            &mut self.sum.rpa,
            2 * prefixed(name) + CLASH_ENTRY + prefixed(name),
        );
        Self::add(&mut self.sum.rpb, 3);
        Self::add(
            &mut self.sum.rsa,
            SCOPE_ENTRY + cost::chunk(name) + prefixed(name + 16) + bits,
        );
        Self::add(&mut self.sum.rsb, 1);
        Self::add(
            &mut self.rtop,
            3 * cost::chunk(name) + cost::chunk(name + 16) + bits,
        );
    }

    /// A built-in cell with one-bit pins (`step`, the built-in branch): one
    /// cloned record, its flat name twice, and per pin a connection, the pin
    /// name, the flat net name and a one-entry bit list.
    fn cell(&mut self, name: usize, kind: usize, pins: impl Iterator<Item = (usize, NetRef)>) {
        let n = name as u64;
        let (mut real_child, mut real_top, mut real_names) = (0u64, 0u64, 0u64);
        Self::add(&mut self.sum.cells, 1);
        Self::add(&mut self.sum.work, 1);
        // (as for nets: the third name copy and second set entry are what
        // a collision of the prefixed cell name costs)
        Self::add(
            &mut self.sum.pa,
            cost::INST + 2 * cost::SET_SLOT + 3 * (n + 15),
        );
        Self::add(&mut self.sum.pb, 3);
        Self::add(
            &mut self.top,
            cost::SET_SLOT + r16(name) + cost::INST + r16(name),
        );
        let mut count = 0u64;
        for (pin, net) in pins {
            count += 1;
            let fixed = cost::CONN + r16(pin) + r16(4);
            // Under a prefix, the net this pin ends on may have been
            // renamed with a clash suffix, wherever in the hierarchy it
            // was created.
            Self::add(&mut self.sum.pa, fixed + cost::CLASH_SUFFIX);
            Self::add(&mut self.top, fixed);
            // real: the pin name and the one-entry bit list are blocks of
            // their own, and so is the net name
            let fixed = cost::chunk(pin) + cost::chunk(4);
            real_child += fixed;
            real_top += fixed;
            match net {
                NetRef::Internal(len) => {
                    Self::add(&mut self.sum.pa, len as u64 + 15);
                    Self::add(&mut self.sum.pb, 1);
                    Self::add(&mut self.top, r16(len));
                    real_child += prefixed(len);
                    real_names += 1;
                    real_top += cost::chunk(len);
                }
                NetRef::Port(i, len) => {
                    if let Some(c) = self.sum.port_pins.get_mut(i) {
                        *c = c.saturating_add(1);
                    }
                    Self::add(&mut self.top, r16(len));
                    real_top += cost::chunk(len);
                }
            }
        }
        // real: the type name and the connection table of the copy; its
        // flat name twice (the copy and the used-names set) and, under a
        // prefix, a clash-counter entry keyed by it.  (The `Instance`
        // records and the name table are sized from the totals.)
        let record = cost::chunk(kind) + cost::table(count as usize, cost::CONN_SLOT);
        Self::add(
            &mut self.sum.rpa,
            record + real_child + 2 * prefixed(name) + CLASH_ENTRY + prefixed(name),
        );
        Self::add(&mut self.sum.rpb, 3 + real_names);
        Self::add(&mut self.rtop, record + real_top + 2 * cost::chunk(name));
        Self::add(&mut self.own_items, 1);
        Self::add(&mut self.own_cells, 1);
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
        // real: the same inheritance, in real bytes; as the top, also the
        // instance's own name in the used-names set
        Self::add(&mut self.sum.nets, child.nets);
        Self::add(&mut self.child_nets, child.nets);
        Self::add(&mut self.child_cells, child.cells);
        Self::add(&mut self.own_items, 1);
        Self::add(&mut self.sum.rpa, child.real_persistent(prefix));
        Self::add(&mut self.sum.rpb, child.rpb);
        self.rchild_sb = self.rchild_sb.max(child.rsb);
        Self::add(
            &mut self.rtop,
            cost::chunk(name) + child.real_persistent(prefix),
        );
        // real: what `step` holds for this instance alone while the child's
        // scope is built (review round 4, LOW-1): the sorted pin-name list
        // (one `&String` per connection), the `resolved` table (one growing
        // bucket per connection) and each connection's bit list.
        let mut n_conns = 0usize;
        let mut bit_lists = 0u64;
        for (port, width, net) in conns {
            n_conns += 1;
            Self::add(
                &mut bit_lists,
                cost::chunk((width as usize).saturating_mul(BOUND_BIT)),
            );
            Self::add(&mut self.sum.work, 1 + u64::from(width));
            let pins = child.port_pins.get(port).copied().unwrap_or(0);
            match net {
                NetRef::Internal(len) => {
                    Self::add(&mut self.sum.pa, pins.saturating_mul(len as u64 + 15));
                    Self::add(&mut self.sum.pb, pins);
                    Self::add(&mut self.top, pins.saturating_mul(r16(len)));
                    Self::add(&mut self.sum.rpa, pins.saturating_mul(prefixed(len)));
                    Self::add(&mut self.sum.rpb, pins);
                    Self::add(&mut self.rtop, pins.saturating_mul(cost::chunk(len)));
                }
                NetRef::Port(i, len) => {
                    if let Some(c) = self.sum.port_pins.get_mut(i) {
                        *c = c.saturating_add(pins);
                    }
                    Self::add(&mut self.top, pins.saturating_mul(r16(len)));
                    Self::add(&mut self.rtop, pins.saturating_mul(cost::chunk(len)));
                }
            }
        }
        let resolved = cost::table(n_conns, RESOLVED_SLOT);
        let per_instance = cost::chunk(n_conns.saturating_mul(size_of::<&String>()))
            .saturating_add(resolved.saturating_add(resolved / 2))
            .saturating_add(bit_lists);
        let scope = child.real_scope(prefix).saturating_add(per_instance);
        self.rchild_sa = self.rchild_sa.max(scope);
        self.rtop_scope = self.rtop_scope.max(scope);
    }

    /// Bytes `flatten()` charges at its peak when this module is the top.
    fn top_bytes(&self) -> u64 {
        self.top
            .saturating_add(self.top_scope)
            .saturating_add(self.transient)
    }

    /// Real bytes `flatten()` allocates at its peak when this module is the
    /// top: the per-item blocks counted so far, plus the tables and record
    /// vectors whose size is a step function of the **totals** (a hash
    /// table holds a power of two of buckets, a pushed-to vector a power of
    /// two of records).  `shared` is what the cell-type table costs, which
    /// depends on every module of the netlist.
    ///
    /// ```text
    ///   Vec<Net>        32 B  x capacity (doubles while fresh nets arrive)
    ///   Vec<Instance>   144 B x next power of two of the flat cells
    ///   used net names  one 25 B bucket per name, next power of two / (7/8)
    ///   used cell names the same
    ///   top scope       one 49 B bucket per top port and net
    /// ```
    ///
    /// A table that grew is charged 1.5 times its final size: while it
    /// doubles, the old half is still allocated.
    fn real_top_bytes(&self, shared: u64) -> u64 {
        let grew = |entries: u64, slot: usize, grows: bool| {
            let t = cost::table(usize::try_from(entries).unwrap_or(usize::MAX), slot);
            if grows {
                t.saturating_add(t / 2)
            } else {
                t
            }
        };
        let nets = self.own_nets.saturating_add(self.child_nets);
        let net_cap = if self.child_nets == 0 {
            self.own_nets
        } else {
            nets.saturating_mul(2)
        };
        let cells = self.own_cells.saturating_add(self.child_cells);
        let cell_cap = match cells {
            0 => 0,
            n => n.checked_next_power_of_two().unwrap_or(u64::MAX).max(4),
        };
        let own_names = self.own_ports.saturating_add(self.own_nets);
        self.rtop
            .saturating_add(FLATTEN_BASE)
            .saturating_add(self.rtop_scope)
            .saturating_add(self.real_transient())
            .saturating_add(cost::NET_REC.saturating_mul(net_cap))
            .saturating_add(cost::INST_REC.saturating_mul(cell_cap))
            .saturating_add(grew(
                own_names.saturating_add(self.child_nets),
                size_of::<String>(),
                self.child_nets > 0,
            ))
            .saturating_add(grew(
                self.own_items.saturating_add(self.child_cells),
                size_of::<String>(),
                self.child_cells > 0,
            ))
            .saturating_add(grew(own_names, size_of::<(String, Vec<u8>)>(), true))
            .saturating_add(shared)
    }

    /// What one cell holds for a moment while it is copied: its resolved
    /// bits (a block per pin) and a small map of them.
    fn real_transient(&self) -> u64 {
        self.transient.saturating_mul(3).saturating_add(1024)
    }

    /// The figure compared with [`Limits::max_flat_bytes`]: the larger of
    /// what the format will charge and what it will really allocate.
    fn flat_bytes(&self, shared: u64) -> u64 {
        self.top_bytes().max(self.real_top_bytes(shared))
    }

    /// The summary instances of this module inherit.
    fn into_sum(mut self) -> FlatSum {
        // real: the frame of this module holds its prefix string (built
        // with `format!`, so up to twice its length) and the deepest frame
        // below it
        self.sum.rsa = self
            .sum
            .rsa
            .saturating_add(self.rchild_sa)
            .saturating_add(self.real_transient())
            .saturating_add(32);
        self.sum.rsb = self
            .sum
            .rsb
            .saturating_add(self.rchild_sb)
            .saturating_add(2);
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
    /// For a reference build: the modules of the builders it stands in for,
    /// which [`NetlistBuilder::instance`] may look up and which every nested
    /// reuse is compared with (see [`Outer`]).
    outer: Option<Arc<Outer>>,
    /// Declared net bits over every module (capped at
    /// [`HARD_MAX_TOTAL_BITS`]).
    total_bits: usize,
    /// The storage ledger: estimated bytes of everything stored in every
    /// module (its `peak()` is capped at [`Limits::max_stored_bytes`]).
    stored: Cost,
    /// Ports over every module: `flatten()` builds a pin table of all of
    /// them, whichever module is the top.
    total_ports: u64,
    /// The reuse meter (see [`Meter`]).  It is **shared** behind an `Arc`,
    /// not copied, so a nested reference, a child module and a build that
    /// panics all leave their charge behind.  `None` until the first
    /// `define_once`, so that a builder costs no allocation for it.
    reused: Option<Arc<Meter>>,
    /// Do this ledger's charges also go to the reuse meter?  True for a
    /// reference build and for a builder created inside a `define_once`.
    metered: bool,
    /// For a reference build: the bytes held by the references suspended
    /// around it (each entered this one, so none of them can grow).
    held: u64,
    /// Names whose `define_once` is in progress, outermost first.  At most
    /// [`Limits::max_module_depth`] long.
    defining: Vec<String>,
}

impl Defs {
    /// Real bytes of the cell-type table `flatten()` builds first: per
    /// port a pin record, an input index and a name-index bucket; per
    /// module a bucket of the type map and three small headers.
    fn pin_table_bytes(&self) -> u64 {
        const PER_PORT: u64 = 96;
        const PER_MODULE: u64 = 320;
        PER_PORT
            .saturating_mul(self.total_ports)
            .saturating_add(PER_MODULE.saturating_mul(self.modules.len() as u64 + 1))
            .saturating_add(4096)
    }
}

/// The reuse meter of one netlist: the storage bytes charged so far by every
/// builder whose work counts as reuse, and the most they may add up to.  The
/// limit travels with the counter, so that a builder with more generous
/// limits of its own cannot raise it.
struct Meter {
    spent: AtomicU64,
    limit: usize,
}

impl Meter {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Meter {
            spent: AtomicU64::new(0),
            limit,
        })
    }
}

/// The modules of the builders a reference build stands in for.  A reference
/// reads them for two things only: to **instantiate** a module that was
/// defined before the one being checked, and to **compare** what it (or a
/// reference inside it) creates.
///
/// ```text
///   reference R2 ── outer ──▶ modules of R1      (R2 checks "b")
///                               │ outer
///                               ▼
///                             modules of top     (R1 checks "a")
/// ```
///
/// Nothing is copied: the caller's two tables are moved behind an `Arc` for as
/// long as its reference runs (they cannot change meanwhile) and moved back
/// after (see [`Lent`]).  A builder that never reuses a module pays nothing for
/// this.
///
/// ## The invariant
///
/// **A reuse at any nesting depth succeeds only if a first build at that point,
/// in a netlist without the modules the build itself creates, would succeed and
/// make modules identical to the ones the netlist holds under those names.**
///
/// ("Without the modules the build creates": `define_module` refuses any name
/// that is taken, and a reuse exists precisely to run such a build again.  A
/// module the build creates that no enclosing builder holds is dropped with the
/// reference, as it is for a reuse in a first build.)
///
/// Why it holds.  When a reference returns, every module it created is compared
/// with the module of that name in the **nearest** enclosing builder that has
/// one: its caller, else that caller's caller, and so on to the netlist.
///
/// * Looking only at the caller is not enough.  A caller that is itself a
///   reference holds only what its own build has made so far, so a module that
///   exists further out would be compared with nothing and silently dropped.
/// * The nearest holder is enough.  If it is itself a reference, its own copy
///   is compared the same way when it returns, and a mismatch there fails the
///   whole chain (errors are sticky and passed outwards).  Equality is
///   transitive, so a success means every copy equals the netlist's module.
/// * One comparison per module, so it costs no more than building the module
///   did, which the reuse meter has charged.
///
/// Modules that are compared name what they instantiate only by name.  In a
/// reuse that succeeds, that name has one body everywhere (by the above), so
/// the instance refers to exactly the module the netlist will emit under it.
/// A module a reference merely looks up is neither rebuilt nor compared,
/// because the build does not claim to define it.  For **instantiation** each
/// layer hides the name its reference is checking (a first build could not
/// have instantiated that module before defining it); for **comparison**
/// nothing is hidden.
///
/// `has_module` and `module` do **not** look here.  A build that defines a
/// dependency only when the name is free therefore still defines it in the
/// reference, and it is still compared.
struct Outer {
    modules: Arc<BTreeMap<String, Module>>,
    info: Arc<BTreeMap<String, Arc<ModInfo>>>,
    checking: String,
    next: Option<Arc<Outer>>,
}

/// A builder's two module tables while they are lent to its reference build.
/// Dropping this moves them back, on return and also while unwinding from a
/// panic in the build, so the builder never loses its modules.
///
/// Declare it **before** the reference builder: locals are dropped in reverse
/// order, so the reference has then let go of its `Arc`s and nothing is copied.
/// Only a build that moved the reference builder out of reach (which is
/// refused) still holds one, and then the table is cloned.
struct Lent<'a> {
    defs: &'a mut Defs,
    modules: Arc<BTreeMap<String, Module>>,
    info: Arc<BTreeMap<String, Arc<ModInfo>>>,
}

impl<'a> Lent<'a> {
    fn new(defs: &'a mut Defs) -> Self {
        let modules = Arc::new(std::mem::take(&mut defs.modules));
        let info = Arc::new(std::mem::take(&mut defs.info));
        Lent {
            defs,
            modules,
            info,
        }
    }

    /// The layer a reference checking `name` sees.
    fn outer(&self, name: &str) -> Arc<Outer> {
        Arc::new(Outer {
            modules: Arc::clone(&self.modules),
            info: Arc::clone(&self.info),
            checking: name.to_string(),
            next: self.defs.outer.clone(),
        })
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        fn back<T: Clone + Default>(lent: &mut Arc<T>) -> T {
            Arc::try_unwrap(std::mem::take(lent)).unwrap_or_else(|shared| (*shared).clone())
        }
        self.defs.modules = back(&mut self.modules);
        self.defs.info = back(&mut self.info);
    }
}

impl Defs {
    /// The body of `name` that a reference's module of that name must equal:
    /// this builder's own, or else the nearest one in the [`Outer`] layers.
    /// (A loop, not recursion, as in `lookup`.)
    fn visible_module(&self, name: &str) -> Option<&Module> {
        if let Some(m) = self.modules.get(name) {
            return Some(m);
        }
        let mut layer = self.outer.as_deref();
        while let Some(o) = layer {
            if let Some(m) = o.modules.get(name) {
                return Some(m);
            }
            layer = o.next.as_deref();
        }
        None
    }

    /// The module `name` as an instance sees it: one of this builder's own,
    /// or else one visible through the [`Outer`] layers.  (A loop, not
    /// recursion; there are at most `max_module_depth` layers.)
    fn lookup(&self, name: &str) -> Option<Arc<ModInfo>> {
        if let Some(info) = self.info.get(name) {
            return Some(Arc::clone(info));
        }
        let mut layer = self.outer.as_deref();
        while let Some(o) = layer {
            if o.checking != name {
                if let Some(info) = o.info.get(name) {
                    return Some(Arc::clone(info));
                }
            }
            layer = o.next.as_deref();
        }
        None
    }
}

/// What the current thread is in the middle of.  A closure can replace its
/// builder, which forgets everything the builder knew; this survives that.
#[derive(Default)]
struct Active {
    /// Names whose `define_once` is in progress, outermost first.
    once: Names,
    /// Names whose `define_module` closure is running, outermost first.
    module: Names,
    /// The meter of the outermost `define_once` in progress.
    meter: Option<Arc<Meter>>,
}

thread_local! {
    static ACTIVE: RefCell<Active> = RefCell::new(Active::default());
}

/// Read or change [`ACTIVE`].  `None` only while the thread is being torn
/// down (a builder used from another thread-local's destructor), where there
/// is no build in progress to remember; the builder still never panics.
fn with_active<T>(f: impl FnOnce(&mut Active) -> T) -> Option<T> {
    ACTIVE.try_with(|a| f(&mut a.borrow_mut())).ok()
}

/// One of the two name stacks of [`Active`].
#[derive(Clone, Copy)]
enum Stack {
    Once,
    Module,
}

/// A stack of names kept end to end in one buffer, so that entering a
/// definition allocates nothing once the buffer has grown.
///
/// ```text
///   text  "aluadderfa"      ends  [3, 8, 10]   = ["alu", "adder", "fa"]
/// ```
#[derive(Default)]
struct Names {
    text: String,
    ends: Vec<usize>,
}

impl Names {
    fn push(&mut self, name: &str) {
        self.text.push_str(name);
        self.ends.push(self.text.len());
    }

    fn pop(&mut self) {
        self.ends.pop();
        self.text.truncate(self.ends.last().copied().unwrap_or(0));
    }

    fn len(&self) -> usize {
        self.ends.len()
    }

    fn contains(&self, name: &str) -> bool {
        let mut start = 0;
        self.ends.iter().any(|&end| {
            let found = self.text.get(start..end) == Some(name);
            start = end;
            found
        })
    }
}

impl Active {
    fn stack(&mut self, which: Stack) -> &mut Names {
        match which {
            Stack::Once => &mut self.once,
            Stack::Module => &mut self.module,
        }
    }
}

/// A name on one of this thread's stacks, taken off again when dropped (on
/// return, or while unwinding from a panic the caller will catch).  The frame
/// that installed the thread's meter removes it too.
struct Frame {
    stack: Stack,
    owns_meter: bool,
}

impl Frame {
    fn enter(stack: Stack, name: &str, meter: Option<&Arc<Meter>>) -> Self {
        let owns_meter = with_active(|a| {
            a.stack(stack).push(name);
            match meter {
                Some(m) if a.meter.is_none() => {
                    a.meter = Some(Arc::clone(m));
                    true
                }
                _ => false,
            }
        })
        .unwrap_or(false);
        Frame { stack, owns_meter }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        with_active(|a| {
            a.stack(self.stack).pop();
            if self.owns_meter {
                a.meter = None;
            }
        });
    }
}

/// Holds the builder while a `define_once` build runs, with `name` on both
/// in-progress stacks (the builder's and the thread's).  Dropping it takes
/// the name off again.  If it is dropped while still `armed`, the build
/// panicked: the builder is poisoned, as after a panic in `define_module`.
struct OnceGuard<'a> {
    builder: &'a mut NetlistBuilder,
    armed: bool,
    _frame: Frame,
}

impl<'a> OnceGuard<'a> {
    fn enter(builder: &'a mut NetlistBuilder, name: &str) -> Self {
        builder.defs.defining.push(name.to_string());
        let limit = builder.limits.max_reuse_bytes();
        let meter = builder.defs.reused.get_or_insert_with(|| Meter::new(limit));
        let frame = Frame::enter(Stack::Once, name, Some(meter));
        OnceGuard {
            builder,
            armed: true,
            _frame: frame,
        }
    }
}

impl Drop for OnceGuard<'_> {
    fn drop(&mut self) {
        self.builder.defs.defining.pop();
        if self.armed {
            self.builder.fail(BuildError::Poisoned);
        }
    }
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
    /// Charged against [`Limits::max_stored_bytes`] (all modules): the
    /// netlist plus the larger of what the builder and what `validate()`
    /// hold on top of it.
    pub stored_bytes: u64,
    /// The part of `stored_bytes` that is the finished netlist itself.
    pub netlist_bytes: u64,
    /// Declared net bits over all modules.
    pub total_bits: usize,
    /// Charged against [`Limits::max_cells`].  An upper bound of what
    /// `flatten()` will count (an output driven by a named signal is
    /// charged a `BUF` even if a rename is emitted instead).
    pub flat_cells: usize,
    /// Charged against [`Limits::max_nets`]: flat net bits, the top
    /// module's own ports included.
    pub flat_bits: usize,
    /// Charged against the format's `MAX_FLAT_WORK` (an upper bound, like
    /// `flat_cells`).
    pub flat_work: u64,
    /// A lower bound of what will be charged against
    /// [`Limits::max_flat_bytes`]: cells and instances only, the larger of
    /// the two estimates.  The final figure needs the net names and the
    /// totals, and is computed by `finish()`.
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
    /// The same lower bound in real bytes (see [`FlatAcc`]).
    flat_real: u64,
    /// Deepest hierarchy below this module, counting this module.
    flat_depth: usize,
    /// Port net ids in declaration order.
    port_order: Vec<u32>,
    /// `(output port bit, source)` pairs recorded by `drive_output`.
    drives: Vec<(Pin, Pin)>,
    driven: HashSet<Pin>,
    /// Bits charged as gather buffers so far: an upper bound of the `BUF`
    /// cells `into_module` adds for them (so it can reserve exactly once).
    gather_bits: usize,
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
        let mut b = Self::with_counter(name, limits, &NEXT_ID);
        // Created while a `define_once` is running on this thread (by the
        // build itself): what it stores is reuse work of that netlist.
        if let Some(meter) = with_active(|a| a.meter.clone()).flatten() {
            b.defs.reused = Some(meter);
            b.defs.metered = true;
            b.charge_reuse(b.defs.stored.peak());
        }
        b
    }

    /// The builder itself, with no tie to the thread's meter.  `define_module`
    /// and `define_once` make their child and reference builders with this and
    /// hand them their own netlist's ledgers.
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
            flat_real: 0,
            flat_depth: 1,
            port_order: Vec::new(),
            drives: Vec::new(),
            driven: HashSet::new(),
            gather_bits: 0,
            consts: [None, None],
            defs: Defs::default(),
        };
        // The top module is a module too: it is charged like any other.
        if b.check_module_name(name) {
            b.charge_store(Cost::new(cost::MODULE + 4 * cost::chunk(name.len()), 0, 0));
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
            stored_bytes: self.defs.stored.peak(),
            netlist_bytes: self.defs.stored.netlist,
            total_bits: self.defs.total_bits,
            flat_cells: self.flat_cells,
            flat_bits: self.bits,
            flat_work: self.flat_work,
            flat_bytes: self.flat_bytes.max(self.flat_real),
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
    /// `work` more elementary steps and a lower bound of the flat bytes in
    /// both estimates (`bytes.0` as the format charges, `bytes.1` as really
    /// allocated).  All are checked before anything is recorded.
    fn charge_flat(&mut self, cells: Option<usize>, work: u64, bytes: (u64, u64)) -> bool {
        if !self.budget(cells) {
            return false;
        }
        let work = self.flat_work.saturating_add(work);
        let charged = self.flat_bytes.saturating_add(bytes.0);
        let real = self.flat_real.saturating_add(bytes.1);
        if work > HARD_MAX_FLAT_WORK {
            self.fail(BuildError::TooMuchFlatWork {
                limit: HARD_MAX_FLAT_WORK,
            });
        } else if charged.max(real) > self.limits.max_flat_bytes as u64 {
            self.fail(BuildError::TooManyFlatBytes {
                limit: self.limits.max_flat_bytes,
            });
        } else {
            self.flat_cells += cells.unwrap_or(0);
            self.flat_work = work;
            self.flat_bytes = charged;
            self.flat_real = real;
        }
        self.err.is_none()
    }

    /// Charge `bytes` to the netlist-wide storage ledger, **before** the
    /// thing they pay for is stored.
    fn charge_store(&mut self, cost: Cost) -> bool {
        if self.err.is_some() {
            return false;
        }
        let total = self.defs.stored.plus(cost);
        if total.peak() > self.limits.max_stored_bytes as u64 {
            self.fail(BuildError::TooMuchStorage {
                limit: self.limits.max_stored_bytes,
            });
            return false;
        }
        // In a reference build the same bytes are reuse work.  `peak()`
        // never falls, so the differences add up to exactly what the
        // reference's own ledger reads.
        if self.defs.metered {
            if self.defs.held.saturating_add(total.peak()) > self.limits.max_stored_bytes as u64 {
                self.fail(BuildError::TooMuchReuseWork {
                    limit: self.limits.max_stored_bytes,
                });
                return false;
            }
            if !self.charge_reuse(total.peak() - self.defs.stored.peak()) {
                return false;
            }
        }
        self.defs.stored = total;
        true
    }

    /// Add `bytes` to the reuse meter (see "The third ledger").  Called as
    /// the work is about to happen, so a reference build stops at the limit
    /// rather than being found too large afterwards.
    fn charge_reuse(&mut self, bytes: u64) -> bool {
        // `bytes` is at most one storage ledger, and a builder that fails
        // here charges nothing more, so the sum cannot realistically wrap;
        // it saturates anyway.
        let limit = self.limits.max_reuse_bytes();
        let meter = self.defs.reused.get_or_insert_with(|| Meter::new(limit));
        let limit = meter.limit;
        let spent = meter
            .spent
            .fetch_add(bytes, Ordering::Relaxed)
            .saturating_add(bytes);
        if spent > limit as u64 {
            self.fail(BuildError::TooMuchReuseWork { limit });
        }
        self.err.is_none()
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
        self.net_name(hint, false)
    }

    /// `prepaid`: the counter entry was charged by the call that made this
    /// name necessary (a gather net is named when the module is emitted).
    fn net_name(&mut self, hint: &str, prepaid: bool) -> String {
        // A hint seen for the first time adds an entry to the counter map:
        // it is charged first (a caller can use a new hint for every wire).
        if !self.counters.contains_key(hint) {
            if !prepaid && !self.charge_store(counter_cost(hint.len())) {
                return String::new();
            }
            self.counters.insert(hint.to_string(), 0);
        }
        loop {
            let Some(n) = self.counters.get_mut(hint) else {
                return String::new();
            };
            let name = joined(hint, *n);
            *n += 1;
            if !self.port_names.contains(&name) {
                return self.fit_name(name);
            }
        }
    }

    fn fresh_cell_name(&mut self, base: &str) -> String {
        self.cell_name(base, false)
    }

    /// `prepaid`: as for [`net_name`](Self::net_name) (buffers are named
    /// when the module is emitted, and were charged with a counter entry).
    fn cell_name(&mut self, base: &str, prepaid: bool) -> String {
        if self.cell_names.insert(base.to_string()) {
            return self.fit_name(base.to_string());
        }
        // A per-base counter makes N clashing names cost O(N) in total, not
        // O(N^2): the search resumes where the last one stopped.
        if !self.cell_counters.contains_key(base) {
            if !prepaid && !self.charge_store(counter_cost(base.len())) {
                return String::new();
            }
            self.cell_counters.insert(base.to_string(), 0);
        }
        loop {
            let Some(k) = self.cell_counters.get_mut(base) else {
                return String::new();
            };
            *k += 1;
            let name = joined(base, *k);
            if self.cell_names.insert(name.clone()) {
                return self.fit_name(name);
            }
        }
    }

    // ---------------------------------------------------------------
    // Ports and wires
    // ---------------------------------------------------------------

    /// Add a net of `width` bits; `None` when a limit is hit (error recorded).
    /// The storage charge is [`wire_cost`] or [`port_cost`].
    fn add_net(&mut self, name: String, width: usize, kind: Kind) -> Option<u32> {
        let cost = if kind == Kind::Wire {
            wire_cost(name.len(), width as u64)
        } else {
            port_cost(name.len(), width as u64)
        };
        if !self.charge_bits(width) || !self.charge_store(cost) {
            return None;
        }
        if kind != Kind::Wire {
            self.defs.total_ports += 1;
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
    /// generated name (`u_buf_out_{n}`, `u_gather_{n}`: at most 32 bytes).
    /// `net_names` is what the net names on their pins cost in total, which
    /// the caller knows; `extra` is charged once per buffer on top.
    fn charge_bufs(&mut self, n: usize, net_names: u64, extra: Cost) -> bool {
        let n64 = n as u64;
        let each = record_cost(32, 3, 2)
            .plus(conn_cost(1, 0, 1, true).times(2))
            // gathered buffers wait in a growing list before they are
            // appended to the module
            .plus(Cost::new(0, 2 * cost::INST_REC, 0))
            // its name may clash with a caller's and need a counter entry
            .plus(counter_cost(32))
            .plus(extra);
        // flat: one step for the cell, two connections, two bits
        self.charge_flat(Some(n), n64.saturating_mul(5), (0, 0))
            && self.charge_store(each.times(n64).plus(Cost::new(net_names, 0, 0)))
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
        if !self.valid_bus(bus) {
            return;
        }
        let dst_name = cost::chunk(self.nets[id].name.len());
        let net_names = bus.iter().fold(0u64, |sum, s| {
            sum.saturating_add(cost::chunk(self.net_name_len(s.net)))
                .saturating_add(dst_name)
        });
        if !self.charge_bufs(width, net_names, Cost::new(0, cost::DRIVE, 0)) {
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
        let mut store = record_cost(base.len(), kind.len(), ins.len() + 1);
        let pin_names = sig.inputs.iter().chain(sig.outputs.iter());
        for (pin, s) in pin_names.zip(ins.iter().chain(std::iter::once(&out))) {
            store = store.plus(conn_cost(pin.len(), self.net_name_len(s.net), 1, true));
        }
        // flat lower bound: the top-level formula with the shortest names
        let flat = cost::SET_SLOT + cost::INST + 32 + pins * (cost::CONN + 48);
        // ... and the same in real bytes: type, table, name twice, and
        // three blocks per pin
        let real = cost::chunk(kind.len())
            + cost::table(ins.len() + 1, cost::CONN_SLOT)
            + 2 * 32
            + pins * 3 * 32;
        if !self.charge_flat(Some(1), 1 + 2 * pins, (flat, real)) || !self.charge_store(store) {
            return;
        }
        let name = self.fresh_cell_name(&base);
        if self.err.is_some() {
            return;
        }
        let start = self.cell_pins.len() as u32;
        self.cell_pins.extend(ins.iter().map(|&s| Pin::from(s)));
        self.cell_pins.push(out.into());
        self.items.push(Item::Cell(PCell { name, sig, start }));
    }

    /// Instantiate built-in cell `kind` and return its (new) output wire,
    /// named `{kind lowercase}_{n}`.
    ///
    /// The kind is looked up before anything is derived from it: a failed
    /// builder, or an unknown (possibly enormous) `kind`, copies nothing.
    pub fn cell(&mut self, kind: &str, ins: &[Sig]) -> Sig {
        if self.err.is_some() {
            return DUMMY;
        }
        if !BUILTIN_CELL_TYPES.contains_key(kind) {
            self.fail(BuildError::UnknownCellKind(clip(kind)));
            return DUMMY;
        }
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
        // (a failed builder copies nothing, however long `xs` is)
        if self.err.is_some() {
            return DUMMY;
        }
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
        if self.err.is_some() {
            return DUMMY;
        }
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

    /// The body of the module called `name`, if one is defined (here or in an enclosing scope).
    ///
    /// [`has_module`](Self::has_module) says only that the name is taken.  A block that defines
    /// its module once and then reuses it needs this too: whoever got there first may have put a
    /// different circuit under that name.  Compare the body with the one you would have built.
    pub fn module(&self, name: &str) -> Option<&Module> {
        self.defs.modules.get(name)
    }

    /// Define the module `name` once: build it if the name is free, and otherwise reuse the
    /// module that holds the name **only if it is what `build` would have made**.
    ///
    /// A name is a claim anyone can make first.  "Define it unless the name is taken" would
    /// therefore instantiate whatever circuit got there first, with no error.
    ///
    /// `build` must define `name` on the builder it is given (with
    /// [`define_module`](Self::define_module)).  It may first define modules that `name`
    /// instantiates; each of those should go through `define_once` too.  It may check its
    /// parameters and record a failure instead.
    ///
    /// | `name` is  | what happens                                                       |
    /// |------------|--------------------------------------------------------------------|
    /// | free       | `build(self)`                                                      |
    /// | taken      | `build` runs in an empty **reference** builder standing where this |
    /// |            | one stands (limits, module name, ancestors, depth); every module  |
    /// |            | it makes is compared with the one of that name visible from here  |
    ///
    /// The comparison is over the whole [`Module`] body (ports, nets and cells).  A difference
    /// records [`BuildError::ModuleExists`] naming the module; a failure of the reference build
    /// records that failure.  Nothing is stored in `self` on the reuse path.
    ///
    /// **Only the modules `build` creates are compared.**  Other modules already in this
    /// builder are kept as they are and are not looked at, so this says nothing about them.
    ///
    /// "Visible from here" reaches all the way out.  Inside a reuse build, `self` is itself a
    /// reference, so a nested `define_once` compares with what that reference has made and,
    /// for any other name, with the modules of every builder around it, out to the netlist.
    /// So a reuse at any depth succeeds only if a first build at that point, in a netlist
    /// without the modules `build` creates, would succeed and make identical modules.
    /// (`has_module` inside `build` sees only the reference's own modules.)
    ///
    /// `build` may instantiate a module that was defined before, without defining it itself:
    /// the reference can look it up.  Such a module is not rebuilt and not compared.
    ///
    /// Reuse is not free.  What the reference build stores, and what builders that `build`
    /// creates for itself store, is added to a meter shared by the
    /// whole netlist and capped at [`Limits::max_reuse_bytes`]; past it the error is
    /// [`BuildError::TooMuchReuseWork`].  A helper that asks once per instance is fine at the
    /// sizes the netlist's own limits accept; a loop of hundreds of thousands of requests is
    /// not: ask once and instantiate many times.
    ///
    /// **A side netlist built inside `build` pays in full.**  A builder that `build` creates for
    /// itself (`NetlistBuilder::new` in the closure), even for an unrelated netlist, charges
    /// everything it stores to this netlist's reuse meter, on a first build too and even if
    /// nothing is ever reused.  A large one is therefore refused with
    /// [`BuildError::TooMuchReuseWork`].  Build large side netlists outside `define_once`.
    ///
    /// `build` must not ask, directly or through other modules, for `name` again
    /// ([`BuildError::RecursiveDefinition`]), and `define_once` calls may nest no deeper than
    /// [`Limits::max_module_depth`] ([`BuildError::ModuleDepth`]).  Both are tracked per thread
    /// as well, so replacing the builder does not escape them.
    ///
    /// `build` must keep using the builder it is given: replacing it is
    /// [`BuildError::BadParameter`].  If `build` panics and the panic is caught further up, this
    /// builder is **poisoned** ([`BuildError::Poisoned`]).
    ///
    /// Returns whether the builder is still free of errors, so `false` also covers an earlier
    /// failure (in which case `build` does not run at all).
    ///
    /// ```
    /// use hnl_builder::{BuildError, NetlistBuilder};
    ///
    /// fn inverter(b: &mut NetlistBuilder) -> bool {
    ///     b.define_once("inv", |b| {
    ///         b.define_module("inv", |m| {
    ///             let a = m.input_bit("a");
    ///             let y = m.not(a);
    ///             m.output_sig("y", y);
    ///         });
    ///     })
    /// }
    ///
    /// let mut b = NetlistBuilder::new("top");
    /// assert!(inverter(&mut b) && inverter(&mut b));
    ///
    /// // Another circuit under the same name is refused, not reused.
    /// let mut b = NetlistBuilder::new("top");
    /// b.define_module("inv", |m| {
    ///     let a = m.input_bit("a");
    ///     m.output_sig("y", a);
    /// });
    /// assert!(!inverter(&mut b));
    /// assert_eq!(b.error(), Some(&BuildError::ModuleExists("inv".to_string())));
    /// ```
    pub fn define_once<F: FnOnce(&mut NetlistBuilder)>(&mut self, name: &str, build: F) -> bool {
        if !self.check_module_name(name) {
            return false;
        }
        // The builder's stack follows it across threads; the thread's stack
        // survives the builder being replaced.  Ask both.
        let (in_thread, thread_depth) =
            with_active(|a| (a.once.contains(name), a.once.len())).unwrap_or_default();
        if in_thread || self.defs.defining.iter().any(|n| n == name) {
            self.fail(BuildError::RecursiveDefinition(clip(name)));
            return false;
        }
        if thread_depth.max(self.defs.defining.len()) >= self.limits.max_module_depth {
            self.fail(BuildError::ModuleDepth {
                limit: self.limits.max_module_depth,
            });
            return false;
        }
        let taken = self.has_module(name);
        let mut guard = OnceGuard::enter(self, name);
        if taken {
            guard.builder.check_reuse(name, build);
            guard.armed = false;
        } else {
            let id = guard.builder.id;
            build(&mut *guard.builder);
            guard.armed = false;
            if guard.builder.id != id {
                guard.builder.fail(replaced_in_once());
            } else if guard.builder.is_ok() && !guard.builder.has_module(name) {
                guard.builder.fail(BuildError::UnknownModule(clip(name)));
            }
        }
        drop(guard);
        self.is_ok()
    }

    /// The reuse path of [`define_once`](Self::define_once): build `name`
    /// again in a reference builder and compare.
    fn check_reuse<F: FnOnce(&mut NetlistBuilder)>(&mut self, name: &str, build: F) {
        let limit = self.limits.max_reuse_bytes();
        let meter = Arc::clone(self.defs.reused.get_or_insert_with(|| Meter::new(limit)));
        // What the references around the new one hold: none, unless `self` is one.
        let held = if self.defs.metered {
            self.defs.held.saturating_add(self.defs.stored.peak())
        } else {
            0
        };
        // Before `reference`, so that it is dropped after it (see [`Lent`]).
        let lent = Lent::new(&mut self.defs);
        // The reference is never finished, so it needs no netlist-level checks.  It stands
        // exactly where `self` stands, so that the name, nesting and re-entry checks of a
        // first build apply to it too.
        let mut reference = NetlistBuilder::with_counter("reference", self.limits, &NEXT_ID);
        reference.name = self.name.clone();
        reference.ancestors = self.ancestors.clone();
        reference.depth = self.depth;
        reference.defs.defining = lent.defs.defining.clone();
        reference.defs.reused = Some(meter);
        reference.defs.metered = true;
        reference.defs.outer = Some(lent.outer(name));
        reference.defs.held = held;
        // Its own module record was stored before the meter was attached.
        let id = reference.id;
        if reference.charge_reuse(reference.defs.stored.peak()) {
            build(&mut reference);
        }
        // Take the tables back.  (If `build` panicked, unwinding does the same.)
        reference.defs.outer = None;
        drop(lent);
        if reference.id != id {
            self.fail(replaced_in_once());
            return;
        }
        if let Some(e) = reference.err.take() {
            self.fail(e);
            return;
        }
        let foreign = reference
            .defs
            .modules
            .iter()
            .find(|(n, body)| self.defs.visible_module(n).is_some_and(|m| m != *body))
            .map(|(n, _)| n.clone());
        if let Some(n) = foreign {
            self.fail(BuildError::ModuleExists(clip(&n)));
        } else if !reference.defs.modules.contains_key(name) {
            // `build` did not make `name`, so there is nothing to vouch for the module there.
            self.fail(BuildError::ModuleExists(clip(name)));
        }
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
    /// A closure that asks, however indirectly, for a `define_module` of a name
    /// whose closure is still running on this thread is
    /// [`BuildError::RecursiveDefinition`], replaced builder or not.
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
        // The two checks above ask the builder, which a closure can replace;
        // these ask the thread.
        let (in_thread, thread_depth) =
            with_active(|a| (a.module.contains(name), a.module.len())).unwrap_or_default();
        if in_thread {
            self.fail(BuildError::RecursiveDefinition(clip(name)));
            return;
        }
        if self.depth.max(thread_depth) >= self.limits.max_module_depth {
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
        let mut child = NetlistBuilder::with_counter(name, self.limits, &NEXT_ID);
        // `with_limits` charged the child's module record to an empty
        // ledger; move that charge onto the shared one.
        let module_cost = child.defs.stored;
        child.defs = defs;
        child.depth = self.depth + 1;
        child.ancestors = self.ancestors.clone();
        child.ancestors.push(self.name.clone());
        child.charge_store(module_cost);
        let child_id = child.id;
        let mut guard = ChildGuard {
            parent: self,
            child: Some(child),
        };
        if let Some(c) = guard.child.as_mut() {
            let _frame = Frame::enter(Stack::Module, name, None);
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
        let Some(info) = self.defs.lookup(module) else {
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
        let mut store = record_cost(name_len, module.len(), info.ports.len());
        // what the net names on the pins of the gather buffers cost
        let mut gather_names = 0u64;
        for (p, slot) in info.ports.iter().zip(&slots) {
            let width = p.width as usize;
            pin_bits += u64::from(p.width);
            // The net this port will name: an existing net, or a net the
            // builder names `{inst}_{port}_{n}` (an output, or a gather net).
            let hint = name_len + NAME_SUFFIX + 1 + p.name.len();
            let generated = hint + cost::COUNTER_DIGITS;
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
                    // named `{inst}_{port}_{n}` (with its own name counter),
                    // and one BUF per bit (charged below).  If the bits turn
                    // out to be renamed onto one output port instead, the
                    // connection names that port: charge the longest name
                    // there is.
                    gather = gather.saturating_add(width);
                    net_name = self.limits.max_name_len;
                    store = store
                        .plus(wire_cost(generated, u64::from(p.width)))
                        .plus(counter_cost(hint));
                    for s in bus.iter() {
                        gather_names = gather_names
                            .saturating_add(cost::chunk(self.net_name_len(s.net)))
                            .saturating_add(cost::chunk(generated));
                    }
                } else {
                    net_name = bus.first().map_or(0, |s| self.net_name_len(s.net));
                }
            } else {
                // (the output net and its name counter are charged when the
                // net is made, below)
                out_bits = out_bits.saturating_add(width);
            }
            store = store.plus(conn_cost(p.name.len(), net_name, u64::from(p.width), false));
        }
        // the builder's pin list of this instance, allocated at its exact size
        let pin_bytes = usize::try_from(pin_bits)
            .unwrap_or(usize::MAX)
            .saturating_mul(size_of::<Pin>());
        store = store.plus(Cost::new(0, cost::chunk(pin_bytes), 0));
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
            (
                flat.persistent(name_len + 1),
                flat.real_persistent(name_len + 1),
            ),
        ) || !self.charge_bufs(gather, gather_names, Cost::default())
            || !self.charge_net_bits(inherited_bits.saturating_add(gather), gather)
            || !self.bits_fit(out_bits)
            || !self.charge_store(store)
        {
            return out;
        }
        self.flat_depth = self.flat_depth.max(flat.depth + 1);
        self.gather_bits = self.gather_bits.saturating_add(gather);
        // 4. Store: the bits of every port in port order, with fresh nets
        //    for the outputs (each net is charged as it is allocated).
        let cell_name = self.fresh_cell_name(inst);
        if self.err.is_some() {
            return out;
        }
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
    /// or here by the final byte check, before `flatten()` is even tried.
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
        // The final figure for this top module: the larger of the format's
        // charge (collisions assumed) and the real-allocation estimate.  The
        // running `flat_bytes` was a lower bound: it could not know the
        // final net names or the table sizes.
        let flat_bytes = acc.flat_bytes(defs.pin_table_bytes());
        if flat_bytes > limit as u64 {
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
        // Every vector of the finished module is allocated ONCE, at its
        // final size: a vector that grows by pushing ends up with up to
        // twice the capacity it needs, and the storage model charges the
        // records, not the slack.
        let mut module = Module::new(self.name.clone());
        module.ports.reserve_exact(self.port_order.len());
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
        module
            .instances
            .reserve_exact(items.len() + self.gather_bits + bufs.len());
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
                    acc.cell(name_len, c.sig.name.len(), refs.into_iter());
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
                                let g = self.net_name(&format!("{}_{}", pi.name, port.name), true);
                                acc.net(g.len(), port.width);
                                conns.push((at, port.width, NetRef::Internal(g.len())));
                                gather_nets.push(Net::new(g.clone(), res.len() as u32));
                                for (i, s) in res.iter().enumerate() {
                                    let bname =
                                        self.cell_name(&format!("u_gather_{buf_counter}"), true);
                                    buf_counter += 1;
                                    let src = self.nets[s.net as usize].name.clone();
                                    acc.cell(
                                        bname.len(),
                                        3,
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
            let cname = self.cell_name(&format!("u_buf_out_{n}"), true);
            acc.cell(
                cname.len(),
                3,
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
        let renamed = |id: usize| {
            alias.contains_key(&Pin {
                net: id as u32,
                bit: 0,
            })
        };
        let kept = self
            .nets
            .iter()
            .enumerate()
            .filter(|(id, n)| n.kind == Kind::Wire && !renamed(*id))
            .count();
        module.nets.reserve_exact(kept + gather_nets.len());
        for (id, n) in self.nets.iter_mut().enumerate() {
            if n.kind != Kind::Wire {
                continue;
            }
            if !renamed(id) {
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
            let extra = cost::chunk(self.net_name_len(now.net))
                .saturating_sub(cost::chunk(self.net_name_len(was.net)));
            self.charge_store(Cost::new(extra, 0, 0));
        }
    }
}

/// The error for a `define_once` build that swapped the builder it was given.
fn replaced_in_once() -> BuildError {
    BuildError::BadParameter("define_once build replaced its builder".to_string())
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

    /// A panic in a reuse build, at any depth, leaves the builder with both of
    /// its module tables (the public API shows only the bodies, and a poisoned
    /// builder no longer instantiates).
    #[test]
    fn a_panicking_reuse_build_returns_both_module_tables() {
        fn boom(b: &mut NetlistBuilder, names: &[&str]) {
            match names.split_first() {
                None => panic!("boom"),
                Some((name, rest)) => {
                    b.define_module(name, |m| {
                        let _ = m.input_bit("a");
                    });
                    b.define_once(name, |b| boom(b, rest));
                }
            }
        }
        for names in [&[][..], &["n1"][..], &["n1", "n2"][..]] {
            let mut b = NetlistBuilder::new("top");
            b.define_module("m", |m| {
                let _ = m.input_bit("a");
            });
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                b.define_once("m", |r| boom(r, names));
            }));
            assert!(caught.is_err());
            assert!(b.defs.modules.contains_key("m") && b.defs.modules.len() == 1);
            assert!(b.defs.info.contains_key("m") && b.defs.info.len() == 1);
            assert_eq!(b.error(), Some(&BuildError::Poisoned));
        }
    }
}
