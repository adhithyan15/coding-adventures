//! Hierarchy flattening: `Netlist::flatten()`.
//!
//! ## What is hierarchy, and why flatten it?
//!
//! HNL is *hierarchy-preserving*: a design is a set of modules, and a module
//! may contain **instances of other modules** exactly as it contains instances
//! of `AND2` or `DFF`. A 4-bit adder is written once as `full_adder` and
//! instantiated four times. That is how humans (and synthesis) like to think.
//!
//! Simulators, AIG importers and place-and-route do not. They want one big
//! pool of primitive cells and nets with no boundaries to cross. **Flattening**
//! rewrites the netlist into exactly that: only the top module remains, and
//! every instance of a user module has been replaced by a copy of the module's
//! body.
//!
//! ```text
//!   BEFORE (module top)                   AFTER (top, flat)
//!
//!   x ──►┌─────────────────┐              x ──► NOT "u1_a" ──► u1_t
//!        │ u1 : inv2       │                                    │
//!        │  i ─► NOT ─► t  │                    mid ◄── NOT "u1_b"
//!        │       t ─► NOT ─┼─► mid
//!        │            (o)  │              The ports of inv2 vanish: `i` IS x
//!        └─────────────────┘              and `o` IS mid. Only the internal
//!                                         net `t` survives, renamed `u1_t`.
//! ```
//!
//! ## The algorithm in one paragraph
//!
//! Every wire is tracked **bit by bit**. When inlining instance `u1` of module
//! `M`, each bit of each port of `M` is *bound* to one bit of a net in the
//! parent (that is what the instance's `NetSlice` says: `bits[i]` is pin bit
//! `i`, little-endian). Each *internal* net of `M` becomes a fresh net in the
//! flat module, named `u1_<net>`. Then every cell of `M` is copied with its
//! connections rewritten through that bit map. If `M` itself contains
//! instances of user modules, the same step repeats with the parent's
//! already-rewritten bit map; that is the recursion.
//!
//! ## Naming scheme
//!
//! Hierarchical names are joined with `_` (matching the worked example in
//! `code/specs/gate-netlist-format.md`): a cell `u_x1` inside instance `u_fa0`
//! becomes `u_fa0_u_x1`; a net `axb` inside `u_fa0` becomes `u_fa0_axb`; two
//! levels deep it is `u_h1_u_fa0_axb`. Child ports that the parent left
//! unconnected get a fresh net `<inst>_<port>`. The joined name is not
//! guaranteed unique (`a_b`+`c` vs `a`+`b_c`), so on a clash a numeric
//! suffix `_1`, `_2`, ... is appended; the result is deterministic because
//! instances are visited in declaration order.
//!
//! Top-level names are never changed, so flattening an already flat netlist is
//! the identity.
//!
//! ## Ordering
//!
//! Top ports and nets keep their order; fresh nets are appended in visit
//! order. Instances are emitted depth-first in declaration order, a hierarchical
//! instance being replaced *in place* by its (recursively flattened) body.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::analysis::CellTable;
use crate::cells::BUILTIN_CELL_TYPES;
use crate::json::JsonValue;
use crate::netlist::{
    Instance, Module, Net, NetSlice, Netlist, NetlistError, MAX_FLAT_BITS, MAX_FLAT_BYTES,
    MAX_FLAT_CELLS, MAX_FLAT_WORK, MAX_HIER_DEPTH,
};

// Realistic memory per item, charged to `MAX_FLAT_BYTES` (measured: 100 000
// width-1 nets in each of 80 instances took 1.37 GB, about 171 bytes per net,
// while only the name bytes were charged). These are deliberately a little
// pessimistic.
/// A flat net: the `Net` record, its entry in the used-names set, bookkeeping.
const NET_BYTES: u64 = 128;
/// One bound bit in a scope: an `Rc<str>` handle plus the bit index.
const BIT_BYTES: u64 = 24;
/// One scope entry: map slot, key `String` header, `Vec` header.
const ENTRY_BYTES: u64 = 64;

/// One flat bit: `(flat net name, bit index)`.
type FlatBit = (Rc<str>, u32);

/// Maps a *local* net/port name of the module being expanded to the flat bit
/// that each of its bits denotes.
type Scope = HashMap<String, Vec<FlatBit>>;

/// A namespace of used names. `unique` hands out `name`, then `name_1`,
/// `name_2`, ...; the per-base counter keeps repeated clashes O(1) each
/// instead of re-probing from `_1` every time.
struct Names {
    used: HashSet<String>,
    next: HashMap<String, u32>,
}

impl Names {
    fn new(initial: impl Iterator<Item = String>) -> Self {
        Self {
            used: initial.collect(),
            next: HashMap::new(),
        }
    }

    /// Returns the unique name and the bytes of EXTRA copies this call left
    /// behind besides the returned name and its entry in `used`: on a clash
    /// the `next` map keeps a copy of `wanted` as its key (charged by the
    /// caller, which already charges the returned name and its `used` entry).
    fn unique(&mut self, wanted: String) -> (String, u64) {
        if self.used.insert(wanted.clone()) {
            return (wanted, 0);
        }
        let mut extra = 0;
        if !self.next.contains_key(&wanted) {
            extra = SET_SLOT_BYTES + r16(wanted.len());
        }
        let counter = self.next.entry(wanted.clone()).or_insert(1);
        loop {
            // exact capacity: `format!` may over-allocate up to 2x, and this
            // string is stored for good
            let mut cand = String::with_capacity(wanted.len() + 11);
            cand.push_str(&wanted);
            cand.push('_');
            cand.push_str(&counter.to_string());
            *counter += 1;
            if self.used.insert(cand.clone()) {
                return (cand, extra);
            }
        }
    }
}

struct Flattener<'a> {
    nl: &'a Netlist,
    /// Pin tables of every cell type, built once (see `analysis::CellTable`).
    table: &'a CellTable<'a>,
    nets: Vec<Net>,
    instances: Vec<Instance>,
    net_names: Names,
    inst_names: Names,
    /// Modules currently being expanded: the recursion guard, O(1) per check
    /// (a linear scan of the path made each instance cost O(depth)).
    on_stack: HashSet<&'a str>,
    /// Current module nesting depth, against `MAX_HIER_DEPTH`.
    depth: usize,
    /// Instances expanded so far (user-module and built-in), against `MAX_FLAT_CELLS`.
    cells: u64,
    /// Net bits created so far, against `MAX_FLAT_BITS`.
    bits: u64,
    /// Elementary steps (connection bits resolved, port/net bits bound),
    /// against `MAX_FLAT_WORK`. Instances alone are not enough of a cost
    /// measure: one instance can bind thousands of bits.
    work: u64,
    /// Bytes of emitted names and cloned parameters, against `MAX_FLAT_BYTES`.
    bytes: u64,
}

// Cloned-record costs. Measured (poc6: 15 one-byte parameters on 6 600 cells x
// 30 copies peaked at 278 MB RSS against about 100 MB charged), so these are
// derived from what the allocator and `HashMap` really use, not from the
// payload bytes:
//   * a hashbrown bucket holds the `String` key (24) + `Value` (32) + a control
//     byte, and the table sits between 7/16 and 7/8 full, so a clone costs
//     about 56-120 B of buckets per entry once the next power of two is
//     counted;
//   * the key and a string value are separate heap allocations, rounded up by
//     malloc to 16-byte granules plus an 8-byte header (about 32 B for 1 byte);
//   * 192 B per parameter and 176 B per connection cover the bucket, the
//     allocator header and the slack; the payload is rounded up to 16.
/// Fixed cost of one cloned parameter.
const PARAM_BYTES: u64 = 192;
/// Fixed cost of one cloned connection (key, `NetSlice`, bits `Vec` header).
const CONN_BYTES: u64 = 176;
/// A `HashSet<String>` / `HashMap<String, _>` slot: key header plus control
/// byte and load-factor slack.
const SET_SLOT_BYTES: u64 = 48;
/// Fixed cost of one cloned instance record (struct, two map headers, names).
const INST_BYTES: u64 = 192;

/// Round a payload length up to the allocator's 16-byte granule.
fn r16(n: usize) -> u64 {
    (n as u64).div_ceil(16) * 16
}

/// Bytes charged for cloning one parameter. Parameters are integers or short
/// strings (enforced by `check_limits`, which `flatten` runs first).
fn param_size(k: &str, v: &JsonValue) -> u64 {
    PARAM_BYTES
        + r16(k.len())
        + match v {
            JsonValue::String(s) => r16(s.len()),
            _ => 0,
        }
}

impl<'a> Flattener<'a> {
    fn charge_work(&mut self, n: u64) -> Result<(), NetlistError> {
        self.work += n;
        if self.work > MAX_FLAT_WORK {
            return Err(NetlistError::LimitExceeded(format!(
                "flattening needs more than {MAX_FLAT_WORK} elementary steps"
            )));
        }
        Ok(())
    }

    fn charge_bytes(&mut self, n: u64) -> Result<(), NetlistError> {
        self.bytes += n;
        if self.bytes > MAX_FLAT_BYTES {
            return Err(NetlistError::LimitExceeded(format!(
                "flattened names and parameters exceed {MAX_FLAT_BYTES} bytes"
            )));
        }
        Ok(())
    }

    /// Create a flat net and return the handle plus the bytes to charge to the
    /// frame's scope (credited back when the frame is left). Everything is
    /// charged BEFORE it is allocated.
    fn fresh_net(
        &mut self,
        name: String,
        width: u32,
        frame_bytes: &mut u64,
    ) -> Result<Rc<str>, NetlistError> {
        self.bits += u64::from(width);
        if self.bits > MAX_FLAT_BITS {
            return Err(NetlistError::LimitExceeded(format!(
                "flattened netlist exceeds {MAX_FLAT_BITS} net bits"
            )));
        }
        self.charge_work(u64::from(width))?;
        // persistent: the net record, the used-names entry (slot + copy) and
        // the name in `Net`
        self.charge_bytes(NET_BYTES + SET_SLOT_BYTES + 2 * r16(name.len()))?;
        // scope-lived: the `Rc<str>` copy of the name and the bound bits (the
        // `Vec` is built by the caller next)
        let scope = ENTRY_BYTES + r16(name.len()) + BIT_BYTES * u64::from(width);
        self.charge_bytes(scope)?;
        *frame_bytes += scope;
        let (name, extra) = self.net_names.unique(name);
        // a clash leaves one more copy (the base name) in the counter map
        self.charge_bytes(extra)?;
        // Built directly: `Net::new` asserts, and widths were checked upstream.
        self.nets.push(Net {
            name: name.clone(),
            width,
        });
        Ok(Rc::from(name))
    }

    fn bits_of(net: &Rc<str>, width: u32) -> Vec<FlatBit> {
        (0..width).map(|i| (Rc::clone(net), i)).collect()
    }

    /// Resolve a local slice to flat bits through `scope`.
    fn resolve(
        scope: &Scope,
        ctx: impl Fn() -> String,
        slice: &NetSlice,
    ) -> Result<Vec<FlatBit>, NetlistError> {
        let bits = scope.get(&slice.net).ok_or_else(|| {
            NetlistError::Malformed(format!("{}: net {:?} not declared", ctx(), slice.net))
        })?;
        slice
            .bits
            .iter()
            .map(|&b| {
                bits.get(b as usize).cloned().ok_or_else(|| {
                    NetlistError::Malformed(format!(
                        "{}: bit {b} out of range for {:?} (width {})",
                        ctx(),
                        slice.net,
                        bits.len()
                    ))
                })
            })
            .collect()
    }

    /// Process ONE instance of the module being expanded. A built-in cell is
    /// copied into the flat netlist (`Ok(None)`). A user module is not entered
    /// here: its frame (child scope, prefix) is built and returned so the
    /// caller's explicit work stack can descend into it (`Ok(Some(frame))`).
    fn step(
        &mut self,
        mod_name: &str,
        inst: &'a Instance,
        prefix: &str,
        scope: &Scope,
    ) -> Result<Option<Frame<'a>>, NetlistError> {
        self.cells += 1;
        if self.cells > MAX_FLAT_CELLS {
            return Err(NetlistError::LimitExceeded(format!(
                "flattening expands more than {MAX_FLAT_CELLS} instances"
            )));
        }
        self.charge_work(1 + inst.connections.len() as u64)?;
        let ctx = || format!("instance {mod_name}.{}", inst.name);
        let table = self.table;
        let pins = table
            .get(&inst.cell_type)
            .ok_or_else(|| NetlistError::UnknownModule {
                instance: format!("{mod_name}.{}", inst.name),
                module: inst.cell_type.clone(),
            })?;

        // Resolve + width-check every connection up front (sorted for
        // deterministic error reporting; HashMap order is arbitrary).
        let mut pin_names: Vec<&String> = inst.connections.keys().collect();
        pin_names.sort();
        let mut resolved: HashMap<&str, Vec<FlatBit>> = HashMap::new();
        // bytes held by `resolved` (moved into the child's scope, or freed)
        let mut resolved_bytes = 0u64;
        for pin in pin_names {
            let slice = &inst.connections[pin];
            let (_, info) = pins.get(pin).ok_or_else(|| {
                NetlistError::Malformed(format!(
                    "{}: pin {pin:?} not declared on {:?}",
                    ctx(),
                    inst.cell_type
                ))
            })?;
            if slice.width() != info.width {
                return Err(NetlistError::WidthMismatch(format!(
                    "{}.{pin}: width {} != expected {}",
                    ctx(),
                    slice.width(),
                    info.width
                )));
            }
            self.charge_work(slice.bits.len() as u64)?;
            let held = BIT_BYTES * slice.bits.len() as u64;
            self.charge_bytes(held)?;
            resolved_bytes += held;
            let bits = Self::resolve(scope, || format!("{}.{pin}", ctx()), slice)?;
            resolved.insert(pin.as_str(), bits);
        }

        // A built-in name always means the built-in cell, even if the document
        // also defines a module of that name (the pin table above says so too).
        let child = if BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) {
            None
        } else {
            self.nl.modules.get(&inst.cell_type)
        };
        if let Some(child) = child {
            // ---- user module: inline it ----
            if self.on_stack.contains(inst.cell_type.as_str()) {
                return Err(NetlistError::Recursive(inst.cell_type.clone()));
            }
            if self.depth >= MAX_HIER_DEPTH {
                return Err(NetlistError::LimitExceeded(format!(
                    "hierarchy deeper than {MAX_HIER_DEPTH} levels at {}",
                    ctx()
                )));
            }
            let child_prefix = format!("{prefix}{}_", inst.name);
            // Building the prefix copies up to MAX_HIER_DEPTH names, for
            // every user instance whether or not it has any nets.
            self.charge_bytes(child_prefix.len() as u64)?;
            let mut child_scope: Scope = HashMap::new();
            let mut frame_bytes = resolved_bytes; // the connected ports' bits
                                                  // Ports: bind to the parent's bits; unconnected ports get a fresh net.
            for port in &child.ports {
                self.charge_work(u64::from(port.width))?;
                let bits = match resolved.remove(port.name.as_str()) {
                    Some(b) => b,
                    None => {
                        let n = self.fresh_net(
                            format!("{child_prefix}{}", port.name),
                            port.width,
                            &mut frame_bytes,
                        )?;
                        Self::bits_of(&n, port.width)
                    }
                };
                let entry = ENTRY_BYTES + r16(port.name.len());
                self.charge_bytes(entry)?;
                frame_bytes += entry;
                child_scope.entry(port.name.clone()).or_insert(bits);
            }
            // Internal nets: fresh flat nets.
            for net in &child.nets {
                // Charged even when the net is skipped below: a module
                // may list a million nets that all shadow one port, and
                // this loop runs once per instance of the module.
                self.charge_work(1)?;
                if child_scope.contains_key(&net.name) {
                    continue;
                }
                let n = self.fresh_net(
                    format!("{child_prefix}{}", net.name),
                    net.width,
                    &mut frame_bytes,
                )?;
                child_scope.insert(net.name.clone(), Self::bits_of(&n, net.width));
            }
            self.on_stack.insert(inst.cell_type.as_str());
            self.depth += 1;
            return Ok(Some(Frame {
                mod_name: inst.cell_type.as_str(),
                module: child,
                prefix: child_prefix,
                scope: child_scope,
                scope_bytes: frame_bytes,
                next: 0,
                entered: Some(inst.cell_type.as_str()),
            }));
        } else {
            // ---- builtin cell: copy through the bit map ----
            // The flat name is stored in the copy AND in the used-names set.
            let flat_name = if prefix.is_empty() {
                0
            } else {
                SET_SLOT_BYTES + r16(prefix.len() + inst.name.len())
            };
            let mut copy_bytes = INST_BYTES + r16(prefix.len() + inst.name.len()) + flat_name;
            for (k, c) in &inst.connections {
                // Each connection is re-emitted with the RESOLVED flat net
                // name, which may be an ancestor's long net, not this
                // instance's own net name plus prefix.
                let flat_net = match resolved.get(k.as_str()).and_then(|b| b.first()) {
                    Some(bit) => bit.0.len(),
                    None => c.net.len() + prefix.len(),
                };
                copy_bytes += CONN_BYTES + r16(k.len()) + r16(flat_net) + r16(4 * c.bits.len());
            }
            copy_bytes += inst
                .parameters
                .iter()
                .map(|(k, v)| param_size(k, v))
                .sum::<u64>();
            self.charge_bytes(copy_bytes)?;
            let mut copy = inst.clone();
            if !prefix.is_empty() {
                // exact capacity: `format!` may over-allocate up to 2x
                let mut wanted = String::with_capacity(prefix.len() + inst.name.len());
                wanted.push_str(prefix);
                wanted.push_str(&inst.name);
                let (name, extra) = self.inst_names.unique(wanted);
                self.charge_bytes(extra)?;
                copy.name = name;
            }
            let mut pins_sorted: Vec<_> = resolved.into_iter().collect();
            pins_sorted.sort_by(|a, b| a.0.cmp(b.0));
            for (pin, bits) in pins_sorted {
                let net = &bits[0].0;
                if bits.iter().any(|(n, _)| n != net) {
                    return Err(NetlistError::Malformed(format!(
                        "{}.{pin}: pin spans several flat nets, \
                         which one NetSlice cannot express",
                        ctx()
                    )));
                }
                copy.connections.insert(
                    pin.to_string(),
                    NetSlice {
                        net: net.to_string(),
                        bits: bits.iter().map(|b| b.1).collect(),
                    },
                );
            }
            self.instances.push(copy);
            // `resolved` was consumed above: give its bytes back
            self.bytes = self.bytes.saturating_sub(resolved_bytes);
        }
        Ok(None)
    }

    /// Expand the whole hierarchy below the top module.
    ///
    /// The descent is **iterative**: a `Vec` of frames is the call stack. A
    /// recursive expansion would use one native stack frame per hierarchy
    /// level, and a depth cap alone is not a stack bound - the caller picks
    /// the thread's stack size, and a debug build of the recursive version
    /// overflowed a 256 KiB stack at `MAX_HIER_DEPTH`. Here native stack use
    /// is constant; the frames live on the heap and are bounded by
    /// `MAX_HIER_DEPTH` and the budgets.
    fn expand_all(
        &mut self,
        top_name: &'a str,
        top: &'a Module,
        scope: Scope,
        top_bytes: u64,
    ) -> Result<(), NetlistError> {
        let mut frames = vec![Frame {
            mod_name: top_name,
            module: top,
            prefix: String::new(),
            scope,
            next: 0,
            entered: None,
            scope_bytes: top_bytes,
        }];
        while let Some(frame) = frames.last_mut() {
            let Some(inst) = frame.module.instances.get(frame.next) else {
                // module finished: leave it
                if let Some(name) = frame.entered {
                    self.on_stack.remove(name);
                }
                self.depth -= 1;
                // the frame's scope is freed: give its bytes back
                self.bytes = self.bytes.saturating_sub(frame.scope_bytes);
                frames.pop();
                continue;
            };
            frame.next += 1;
            let (mod_name, module_prefix) = (frame.mod_name, &frame.prefix);
            if let Some(child) = self.step(mod_name, inst, module_prefix, &frame.scope)? {
                frames.push(child);
            }
        }
        Ok(())
    }
}

/// One level of the explicit expansion stack (see `Flattener::expand_all`).
struct Frame<'a> {
    mod_name: &'a str,
    module: &'a Module,
    /// Hierarchical name prefix of this module's contents (`u_fa0_`).
    prefix: String,
    /// Local net/port name -> flat bits.
    scope: Scope,
    /// Index of the next instance to process.
    next: usize,
    /// The module name registered in `on_stack` for this frame (None: top).
    entered: Option<&'a str>,
    /// Bytes charged for `scope` (credited back when the frame is popped).
    scope_bytes: u64,
}

/// Flatten the hierarchy below `top_name` (which need not be `nl.top`).
/// Called by `Netlist::flatten` after the resource limits were checked.
pub(crate) fn flatten_module(nl: &Netlist, top_name: &str) -> Result<Netlist, NetlistError> {
    let (top_key, top) = nl
        .modules
        .get_key_value(top_name)
        .ok_or_else(|| NetlistError::UnknownTop(crate::diag::clip(top_name)))?;

    let table = CellTable::new(nl);
    let mut f = Flattener {
        nl,
        table: &table,
        nets: top.nets.clone(),
        instances: Vec::new(),
        net_names: Names::new(
            top.ports
                .iter()
                .map(|p| p.name.clone())
                .chain(top.nets.iter().map(|n| n.name.clone())),
        ),
        inst_names: Names::new(top.instances.iter().map(|i| i.name.clone())),
        on_stack: HashSet::from([top_key.as_str()]),
        depth: 1,
        cells: 0,
        bits: top.nets.iter().map(|n| u64::from(n.width)).sum(),
        work: 0,
        bytes: 0,
    };

    // The top scope is the identity map. What it will hold is charged first.
    let mut top_bytes = 0u64;
    for (name, width) in top
        .ports
        .iter()
        .map(|p| (&p.name, p.width))
        .chain(top.nets.iter().map(|n| (&n.name, n.width)))
    {
        top_bytes += ENTRY_BYTES + r16(name.len()) + BIT_BYTES * u64::from(width);
    }
    f.charge_bytes(top_bytes)?;
    // the top module's names also sit in the used-names sets; its nets are
    // persistent records (net record, the name in `Net` and in the set)
    for p in &top.ports {
        f.charge_bytes(SET_SLOT_BYTES + r16(p.name.len()))?;
    }
    for n in &top.nets {
        f.charge_bytes(NET_BYTES + SET_SLOT_BYTES + 2 * r16(n.name.len()))?;
    }
    for i in &top.instances {
        f.charge_bytes(SET_SLOT_BYTES + r16(i.name.len()))?;
    }
    let mut scope: Scope = HashMap::new();
    for (name, width) in top
        .ports
        .iter()
        .map(|p| (&p.name, p.width))
        .chain(top.nets.iter().map(|n| (&n.name, n.width)))
    {
        scope
            .entry(name.clone())
            .or_insert_with(|| Flattener::bits_of(&Rc::from(name.as_str()), width));
    }
    f.expand_all(top_key.as_str(), top, scope, top_bytes)?;

    let mut flat = Module::new(top_name);
    flat.ports = top.ports.clone();
    flat.nets = f.nets;
    flat.instances = f.instances;

    let mut out = Netlist::new(top_name);
    out.format = nl.format.clone();
    out.version = nl.version.clone();
    out.level = nl.level.clone();
    out.modules.insert(top_name.to_string(), flat);
    Ok(out)
}
