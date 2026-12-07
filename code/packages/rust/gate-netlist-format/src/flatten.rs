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

use crate::analysis::cell_pins;
use crate::netlist::{
    Instance, Module, Net, NetSlice, Netlist, NetlistError, MAX_FLAT_BITS, MAX_FLAT_BYTES,
    MAX_FLAT_CELLS, MAX_FLAT_WORK, MAX_HIER_DEPTH,
};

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

    fn unique(&mut self, wanted: String) -> String {
        if self.used.insert(wanted.clone()) {
            return wanted;
        }
        let counter = self.next.entry(wanted.clone()).or_insert(1);
        loop {
            let cand = format!("{wanted}_{counter}");
            *counter += 1;
            if self.used.insert(cand.clone()) {
                return cand;
            }
        }
    }
}

struct Flattener<'a> {
    nl: &'a Netlist,
    nets: Vec<Net>,
    instances: Vec<Instance>,
    net_names: Names,
    inst_names: Names,
    stack: Vec<String>,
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

/// Approximate heap size of a JSON value (iterative: no recursion depth risk).
fn json_size(v: &serde_json::Value) -> u64 {
    use serde_json::Value;
    let mut total = 0u64;
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        total += 16;
        match v {
            Value::String(s) => total += s.len() as u64,
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(o) => {
                for (k, x) in o {
                    total += k.len() as u64;
                    stack.push(x);
                }
            }
            _ => {}
        }
    }
    total
}

impl Flattener<'_> {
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

    fn fresh_net(&mut self, name: String, width: u32) -> Result<Rc<str>, NetlistError> {
        self.bits += u64::from(width);
        if self.bits > MAX_FLAT_BITS {
            return Err(NetlistError::LimitExceeded(format!(
                "flattened netlist exceeds {MAX_FLAT_BITS} net bits"
            )));
        }
        self.charge_work(u64::from(width))?;
        self.charge_bytes(name.len() as u64)?;
        let name = self.net_names.unique(name);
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

    fn expand(
        &mut self,
        mod_name: &str,
        module: &Module,
        prefix: &str,
        scope: &Scope,
    ) -> Result<(), NetlistError> {
        for inst in &module.instances {
            self.cells += 1;
            if self.cells > MAX_FLAT_CELLS {
                return Err(NetlistError::LimitExceeded(format!(
                    "flattening expands more than {MAX_FLAT_CELLS} instances"
                )));
            }
            self.charge_work(1 + inst.connections.len() as u64)?;
            let ctx = || format!("instance {mod_name}.{}", inst.name);
            let pins =
                cell_pins(self.nl, &inst.cell_type).ok_or_else(|| NetlistError::UnknownModule {
                    instance: format!("{mod_name}.{}", inst.name),
                    module: inst.cell_type.clone(),
                })?;

            // Resolve + width-check every connection up front (sorted for
            // deterministic error reporting; HashMap order is arbitrary).
            let mut pin_names: Vec<&String> = inst.connections.keys().collect();
            pin_names.sort();
            let mut resolved: HashMap<&str, Vec<FlatBit>> = HashMap::new();
            for pin in pin_names {
                let slice = &inst.connections[pin];
                let info = pins.iter().find(|p| &p.name == pin).ok_or_else(|| {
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
                let bits = Self::resolve(scope, || format!("{}.{pin}", ctx()), slice)?;
                resolved.insert(pin.as_str(), bits);
            }

            if let Some(child) = self.nl.modules.get(&inst.cell_type) {
                // ---- user module: inline it ----
                if self.stack.iter().any(|m| m == &inst.cell_type) {
                    return Err(NetlistError::Recursive(inst.cell_type.clone()));
                }
                if self.stack.len() >= MAX_HIER_DEPTH {
                    return Err(NetlistError::LimitExceeded(format!(
                        "hierarchy deeper than {MAX_HIER_DEPTH} levels at {}",
                        ctx()
                    )));
                }
                let child_prefix = format!("{prefix}{}_", inst.name);
                let mut child_scope: Scope = HashMap::new();
                // Ports: bind to the parent's bits; unconnected ports get a fresh net.
                for port in &child.ports {
                    self.charge_work(u64::from(port.width))?;
                    let bits = match resolved.remove(port.name.as_str()) {
                        Some(b) => b,
                        None => {
                            let n =
                                self.fresh_net(format!("{child_prefix}{}", port.name), port.width)?;
                            Self::bits_of(&n, port.width)
                        }
                    };
                    child_scope.entry(port.name.clone()).or_insert(bits);
                }
                // Internal nets: fresh flat nets.
                for net in &child.nets {
                    if child_scope.contains_key(&net.name) {
                        continue;
                    }
                    let n = self.fresh_net(format!("{child_prefix}{}", net.name), net.width)?;
                    child_scope.insert(net.name.clone(), Self::bits_of(&n, net.width));
                }
                self.stack.push(inst.cell_type.clone());
                let r = self.expand(&inst.cell_type, child, &child_prefix, &child_scope);
                self.stack.pop();
                r?;
            } else {
                // ---- builtin cell: copy through the bit map ----
                let mut copy_bytes = (prefix.len() + inst.name.len()) as u64;
                for (k, c) in &inst.connections {
                    // each connection is re-emitted with a (possibly long)
                    // hierarchical net name
                    copy_bytes += (k.len() + c.net.len() + prefix.len() + 8) as u64;
                    copy_bytes += 4 * c.bits.len() as u64;
                }
                copy_bytes += inst
                    .parameters
                    .iter()
                    .map(|(k, v)| k.len() as u64 + json_size(v))
                    .sum::<u64>();
                self.charge_bytes(copy_bytes)?;
                let mut copy = inst.clone();
                if !prefix.is_empty() {
                    copy.name = self.inst_names.unique(format!("{prefix}{}", inst.name));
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
            }
        }
        Ok(())
    }
}

/// Flatten the hierarchy below `top_name` (which need not be `nl.top`).
/// Used by `Netlist::flatten` itself and by the R10 cycle check to summarise
/// the combinational behaviour of a module.
pub(crate) fn flatten_module(nl: &Netlist, top_name: &str) -> Result<Netlist, NetlistError> {
    let top = nl
        .modules
        .get(top_name)
        .ok_or_else(|| NetlistError::UnknownTop(top_name.to_string()))?;

    let mut f = Flattener {
        nl,
        nets: top.nets.clone(),
        instances: Vec::new(),
        net_names: Names::new(
            top.ports
                .iter()
                .map(|p| p.name.clone())
                .chain(top.nets.iter().map(|n| n.name.clone())),
        ),
        inst_names: Names::new(top.instances.iter().map(|i| i.name.clone())),
        stack: vec![top_name.to_string()],
        cells: 0,
        bits: top.nets.iter().map(|n| u64::from(n.width)).sum(),
        work: 0,
        bytes: 0,
    };

    // The top scope is the identity map.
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
    f.expand(top_name, top, "", &scope)?;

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
