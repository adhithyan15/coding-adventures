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

use crate::analysis::cell_pins;
use crate::netlist::{Instance, Module, Net, NetSlice, Netlist, NetlistError};

/// One flat bit: `(flat net name, bit index)`.
type FlatBit = (String, u32);

/// Maps a *local* net/port name of the module being expanded to the flat bit
/// that each of its bits denotes.
type Scope = HashMap<String, Vec<FlatBit>>;

struct Flattener<'a> {
    nl: &'a Netlist,
    nets: Vec<Net>,
    instances: Vec<Instance>,
    used_nets: HashSet<String>,
    used_insts: HashSet<String>,
    stack: Vec<String>,
}

impl Flattener<'_> {
    /// Claim `wanted` in `used`, appending `_1`, `_2`, ... on a clash.
    fn unique(used: &mut HashSet<String>, wanted: String) -> String {
        if used.insert(wanted.clone()) {
            return wanted;
        }
        let mut n = 1u32;
        loop {
            let cand = format!("{wanted}_{n}");
            if used.insert(cand.clone()) {
                return cand;
            }
            n += 1;
        }
    }

    fn fresh_net(&mut self, name: String, width: u32) -> String {
        let name = Self::unique(&mut self.used_nets, name);
        self.nets.push(Net::new(name.clone(), width));
        name
    }

    /// Resolve a local slice to flat bits through `scope`.
    fn resolve(scope: &Scope, ctx: &str, slice: &NetSlice) -> Result<Vec<FlatBit>, NetlistError> {
        let bits = scope.get(&slice.net).ok_or_else(|| {
            NetlistError::Malformed(format!("{ctx}: net {:?} not declared", slice.net))
        })?;
        slice
            .bits
            .iter()
            .map(|&b| {
                bits.get(b as usize).cloned().ok_or_else(|| {
                    NetlistError::Malformed(format!(
                        "{ctx}: bit {b} out of range for {:?} (width {})",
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
            let ctx = format!("instance {mod_name}.{}", inst.name);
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
                        "{ctx}: pin {pin:?} not declared on {:?}",
                        inst.cell_type
                    ))
                })?;
                if slice.width() != info.width {
                    return Err(NetlistError::WidthMismatch(format!(
                        "{ctx}.{pin}: width {} != expected {}",
                        slice.width(),
                        info.width
                    )));
                }
                let bits = Self::resolve(scope, &format!("{ctx}.{pin}"), slice)?;
                resolved.insert(pin.as_str(), bits);
            }

            if let Some(child) = self.nl.modules.get(&inst.cell_type) {
                // ---- user module: inline it ----
                if self.stack.iter().any(|m| m == &inst.cell_type) {
                    return Err(NetlistError::Recursive(inst.cell_type.clone()));
                }
                let child_prefix = format!("{prefix}{}_", inst.name);
                let mut child_scope: Scope = HashMap::new();
                // Ports: bind to the parent's bits; unconnected ports get a fresh net.
                for port in &child.ports {
                    let bits = match resolved.remove(port.name.as_str()) {
                        Some(b) => b,
                        None => {
                            let n =
                                self.fresh_net(format!("{child_prefix}{}", port.name), port.width);
                            (0..port.width).map(|i| (n.clone(), i)).collect()
                        }
                    };
                    child_scope.entry(port.name.clone()).or_insert(bits);
                }
                // Internal nets: fresh flat nets.
                for net in &child.nets {
                    if child_scope.contains_key(&net.name) {
                        continue;
                    }
                    let n = self.fresh_net(format!("{child_prefix}{}", net.name), net.width);
                    let bits = (0..net.width).map(|i| (n.clone(), i)).collect();
                    child_scope.insert(net.name.clone(), bits);
                }
                self.stack.push(inst.cell_type.clone());
                let r = self.expand(&inst.cell_type, child, &child_prefix, &child_scope);
                self.stack.pop();
                r?;
            } else {
                // ---- builtin cell: copy through the bit map ----
                let mut copy = inst.clone();
                if !prefix.is_empty() {
                    copy.name =
                        Self::unique(&mut self.used_insts, format!("{prefix}{}", inst.name));
                }
                let mut pins_sorted: Vec<_> = resolved.into_iter().collect();
                pins_sorted.sort_by(|a, b| a.0.cmp(b.0));
                for (pin, bits) in pins_sorted {
                    let net = &bits[0].0;
                    if bits.iter().any(|(n, _)| n != net) {
                        return Err(NetlistError::Malformed(format!(
                            "{ctx}.{pin}: pin spans several flat nets, \
                             which one NetSlice cannot express"
                        )));
                    }
                    copy.connections.insert(
                        pin.to_string(),
                        NetSlice {
                            net: net.clone(),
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
        used_nets: top
            .ports
            .iter()
            .map(|p| p.name.clone())
            .chain(top.nets.iter().map(|n| n.name.clone()))
            .collect(),
        used_insts: top.instances.iter().map(|i| i.name.clone()).collect(),
        stack: vec![top_name.to_string()],
    };

    // The top scope is the identity map.
    let mut scope: Scope = HashMap::new();
    for p in &top.ports {
        let bits = (0..p.width).map(|i| (p.name.clone(), i)).collect();
        scope.entry(p.name.clone()).or_insert(bits);
    }
    for n in &top.nets {
        let bits = (0..n.width).map(|i| (n.name.clone(), i)).collect();
        scope.entry(n.name.clone()).or_insert(bits);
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
