//! # The mutation hook: one wrong cell at a time, and does the lock-step notice?
//!
//! A harness that cannot see a broken gate is not evidence of anything. This module edits
//! **exactly one cell** of the flattened chip, runs every [`Reference`] of a sweep against the
//! edited netlist, and records whether (and where) the lock-step caught it. The plan is the
//! shape Ingot-4 used (`ingot4-oracles`'s `mutants`), restated here because that crate belongs to
//! another chip; it is a list built once from the healthy netlist, in instance order, so
//! index `i` always means the same fault.
//!
//! ```text
//!   fault kind     applies to                       the edit
//!   ----------     ----------                       --------
//!   Dual           AND<->OR NAND<->NOR XOR<->XNOR   change the cell type, same pins
//!                  NOT<->BUF CONST_0<->CONST_1
//!   Invert         AND->NAND OR->NOR and back       change the cell type, same pins
//!   Stuck(v)       every combinational cell         the cell becomes CONST_v (only pin Y kept)
//!   SwapInputs     MUX2                             data inputs A and B exchanged
//!   DropReset      DFF_R                            becomes a plain DFF (no R pin)
//! ```
//!
//! A flop's *output* is never forced: the harness reads flops by name, and a stuck flop is
//! covered through the cell that drives its D pin (and through `DropReset` for its reset).
//!
//! ## Survivors are questions, not verdicts
//!
//! A mutant can survive for three reasons, and the report tells them apart as far as a program
//! can:
//!
//! 1. **dead logic**: the cell's output reaches no flop and no output port, so nothing could
//!    ever see it ([`Survivor::dead`], found structurally by [`live_cells`]);
//! 2. **equivalent on reachable states**: the edit changes the function but the changed rows are
//!    never reached (a cell that only ever sees one value on an input, or a redundant gate);
//! 3. **not covered**: a real gap in the stimulus. This is the one that is a bug of the harness.
//!
//! Reasons 2 and 3 cannot be told apart by a program. The sweep lists every survivor by cell
//! name and fault; the tests that run the sweep hold an explanation for each one (see
//! `tests/sweep.rs`) and fail on any survivor without one.

use std::collections::{HashMap, HashSet};

use gate_netlist_format::{Direction, Instance, Netlist, BUILTIN_CELL_TYPES};
use ingotg1_netlist::TopGpu;

use crate::error::LockstepError;
use crate::reference::Reference;
use crate::report::{Divergence, Kind, Phase};
use crate::scenario::MAX_SCENARIOS;

/// What is done to the cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Change the cell function to its dual on the same pins (`AND`->`OR`, ...).
    Dual(&'static str),
    /// Invert the cell (`AND`->`NAND`, ...).
    Invert(&'static str),
    /// Tie the output to a constant.
    Stuck(bool),
    /// Exchange a `MUX2`'s data inputs.
    SwapInputs,
    /// Drop a `DFF_R`'s reset pin.
    DropReset,
}

/// One entry of the mutation plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mutation {
    /// Index of the instance in the flattened top module.
    pub cell: usize,
    /// The instance name (hierarchical, joined by `_`).
    pub name: String,
    /// The healthy cell type.
    pub kind: String,
    /// The edit.
    pub fault: Fault,
}

impl Mutation {
    /// A one-line label for reports.
    ///
    /// ```
    /// use ingotg1_lockstep::mutation::{Fault, Mutation};
    /// let m = Mutation { cell: 3, name: "u_lead_g1".into(), kind: "AND2".into(), fault: Fault::Dual("OR2") };
    /// assert_eq!(m.label(), "u_lead_g1: AND2 -> OR2");
    /// ```
    pub fn label(&self) -> String {
        match self.fault {
            Fault::Dual(to) | Fault::Invert(to) => {
                format!("{}: {} -> {}", self.name, self.kind, to)
            }
            Fault::Stuck(v) => format!(
                "{}: {} output stuck-at-{}",
                self.name,
                self.kind,
                u8::from(v)
            ),
            Fault::SwapInputs => format!("{}: {} data inputs swapped", self.name, self.kind),
            Fault::DropReset => format!("{}: {} reset dropped", self.name, self.kind),
        }
    }
}

fn dual(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "AND2" => "OR2",
        "AND3" => "OR3",
        "AND4" => "OR4",
        "OR2" => "AND2",
        "OR3" => "AND3",
        "OR4" => "AND4",
        "NAND2" => "NOR2",
        "NAND3" => "NOR3",
        "NAND4" => "NOR4",
        "NOR2" => "NAND2",
        "NOR3" => "NAND3",
        "NOR4" => "NAND4",
        "XOR2" => "XNOR2",
        "XNOR2" => "XOR2",
        "NOT" => "BUF",
        "BUF" => "NOT",
        "CONST_0" => "CONST_1",
        "CONST_1" => "CONST_0",
        _ => return None,
    })
}

fn invert(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "AND2" => "NAND2",
        "AND3" => "NAND3",
        "AND4" => "NAND4",
        "OR2" => "NOR2",
        "OR3" => "NOR3",
        "OR4" => "NOR4",
        "NAND2" => "AND2",
        "NAND3" => "AND3",
        "NAND4" => "AND4",
        "NOR2" => "OR2",
        "NOR3" => "OR3",
        "NOR4" => "OR4",
        _ => return None,
    })
}

fn is_combinational(kind: &str) -> bool {
    matches!(
        kind,
        "BUF"
            | "NOT"
            | "AND2"
            | "AND3"
            | "AND4"
            | "OR2"
            | "OR3"
            | "OR4"
            | "NAND2"
            | "NAND3"
            | "NAND4"
            | "NOR2"
            | "NOR3"
            | "NOR4"
            | "XOR2"
            | "XOR3"
            | "XNOR2"
            | "XNOR3"
            | "MUX2"
    )
}

/// The mutation plan of a flattened netlist: every fault, in instance order. A netlist with no
/// top module has an empty plan.
pub fn plan(flat: &Netlist) -> Vec<Mutation> {
    let Some(top) = flat.modules.get(&flat.top) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (cell, inst) in top.instances.iter().enumerate() {
        let kind = inst.cell_type.as_str();
        let mut push = |fault| {
            out.push(Mutation {
                cell,
                name: inst.name.clone(),
                kind: kind.to_string(),
                fault,
            });
        };
        if let Some(to) = dual(kind) {
            push(Fault::Dual(to));
        }
        if let Some(to) = invert(kind) {
            push(Fault::Invert(to));
        }
        if is_combinational(kind) {
            push(Fault::Stuck(false));
            push(Fault::Stuck(true));
        }
        if kind == "MUX2" {
            push(Fault::SwapInputs);
        }
        if kind == "DFF_R" {
            push(Fault::DropReset);
        }
    }
    out
}

/// Edit one instance in place. `false` if the edit does not apply to this cell, in which case
/// the instance is left exactly as it was.
pub fn apply(inst: &mut Instance, fault: Fault) -> bool {
    match fault {
        Fault::Dual(to) | Fault::Invert(to) => {
            inst.cell_type = to.to_string();
            true
        }
        Fault::Stuck(v) => {
            inst.cell_type = if v { "CONST_1" } else { "CONST_0" }.to_string();
            inst.connections.retain(|pin, _| pin == "Y");
            true
        }
        Fault::SwapInputs => {
            if !(inst.connections.contains_key("A") && inst.connections.contains_key("B")) {
                return false;
            }
            let a = inst.connections.remove("A");
            let b = inst.connections.remove("B");
            inst.connections.extend(a.map(|a| ("B".to_string(), a)));
            inst.connections.extend(b.map(|b| ("A".to_string(), b)));
            true
        }
        Fault::DropReset => {
            if inst.connections.remove("R").is_none() {
                return false;
            }
            inst.cell_type = "DFF".to_string();
            true
        }
    }
}

/// Run `body` on `flat` with mutation `m` applied, and put the instance back afterwards (also
/// when `body` fails), so the healthy netlist is never left damaged.
pub fn with_mutation<T>(
    flat: &mut Netlist,
    m: &Mutation,
    body: impl FnOnce(&Netlist) -> Result<T, LockstepError>,
) -> Result<T, LockstepError> {
    let top = flat.top.clone();
    // The instance is cloned out and put back by value: no aliasing, no unsafe.
    let original = {
        let inst = flat
            .modules
            .get_mut(&top)
            .and_then(|t| t.instances.get_mut(m.cell))
            .ok_or_else(|| LockstepError::Mutation(format!("no instance {}", m.cell)))?;
        if inst.name != m.name || inst.cell_type != m.kind {
            return Err(LockstepError::Mutation(format!(
                "plan entry {:?} does not match instance {} ({}, {})",
                m.label(),
                m.cell,
                inst.name,
                inst.cell_type
            )));
        }
        let original = inst.clone();
        if !apply(inst, m.fault) {
            *inst = original;
            return Err(LockstepError::Mutation(format!(
                "{} does not fit its cell",
                m.label()
            )));
        }
        original
    };
    let result = body(flat);
    if let Some(inst) = flat
        .modules
        .get_mut(&top)
        .and_then(|t| t.instances.get_mut(m.cell))
    {
        *inst = original;
    }
    result
}

/// The cells whose output can reach a flop, an output port or another live cell: everything not
/// in this set is dead logic. Returned as a vector of flags per instance of the top module.
pub fn live_cells(flat: &Netlist) -> Vec<bool> {
    let Some(top) = flat.modules.get(&flat.top) else {
        return Vec::new();
    };
    let outputs = |kind: &str| -> &'static [&'static str] {
        BUILTIN_CELL_TYPES.get(kind).map_or(&[][..], |s| s.outputs)
    };
    // net -> bits some pin reads, and which instances drive each (net, bit)
    let mut driver: HashMap<(&str, u32), usize> = HashMap::new();
    for (i, inst) in top.instances.iter().enumerate() {
        for pin in outputs(&inst.cell_type) {
            if let Some(slice) = inst.connections.get(*pin) {
                for &b in &slice.bits {
                    driver.insert((slice.net.as_str(), b), i);
                }
            }
        }
    }
    let mut live = vec![false; top.instances.len()];
    let mut stack: Vec<usize> = Vec::new();
    // Sinks: output ports, and every pin of a flop (flops are all compared).
    let mark = |net: &str, bit: u32, live: &mut Vec<bool>, stack: &mut Vec<usize>| {
        if let Some(&d) = driver.get(&(net, bit)) {
            if !live[d] {
                live[d] = true;
                stack.push(d);
            }
        }
    };
    for p in &top.ports {
        if p.direction == Direction::Output {
            for b in 0..p.width {
                mark(&p.name, b, &mut live, &mut stack);
            }
        }
    }
    for inst in &top.instances {
        if inst.cell_type.starts_with("DFF") {
            for (pin, slice) in &inst.connections {
                if !outputs(&inst.cell_type).contains(&pin.as_str()) {
                    for &b in &slice.bits {
                        mark(&slice.net, b, &mut live, &mut stack);
                    }
                }
            }
        }
    }
    while let Some(i) = stack.pop() {
        let inst = &top.instances[i];
        if inst.cell_type.starts_with("DFF") {
            continue; // its inputs were marked as sinks above
        }
        for (pin, slice) in &inst.connections {
            if !outputs(&inst.cell_type).contains(&pin.as_str()) {
                for &b in &slice.bits {
                    mark(&slice.net, b, &mut live, &mut stack);
                }
            }
        }
    }
    // A flop is live (its Q is compared) even when nothing reads it.
    for (i, inst) in top.instances.iter().enumerate() {
        if inst.cell_type.starts_with("DFF") {
            live[i] = true;
        }
    }
    live
}

/// A mutant the sweep did not kill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Survivor {
    /// Index into the plan.
    pub index: usize,
    /// The fault.
    pub mutation: Mutation,
    /// True if the cell's output reaches nothing (dead logic): no stimulus could kill it.
    pub dead: bool,
}

/// How a killed mutant was caught.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KillCounts {
    /// Caught by the scramble-then-reset check.
    pub reset: usize,
    /// Caught by a flip-flop differing.
    pub state: usize,
    /// Caught by a pin word differing with every flop still right.
    pub pin: usize,
}

/// The result of a sweep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepReport {
    /// Mutants run.
    pub total: usize,
    /// Mutants the lock-step caught.
    pub killed: usize,
    /// How they were caught.
    pub by: KillCounts,
    /// The survivors, in plan order.
    pub survivors: Vec<Survivor>,
}

impl SweepReport {
    /// Percent killed, `0.0..=100.0` (an empty sweep is 100%: nothing survived).
    pub fn percent_killed(&self) -> f64 {
        if self.total == 0 {
            100.0
        } else {
            100.0 * self.killed as f64 / self.total as f64
        }
    }

    /// The survivors that are not dead logic.
    pub fn live_survivors(&self) -> Vec<&Survivor> {
        self.survivors.iter().filter(|s| !s.dead).collect()
    }
}

impl std::fmt::Display for SweepReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "mutants {}  killed {} ({:.2}%)  survived {}",
            self.total,
            self.killed,
            self.percent_killed(),
            self.survivors.len()
        )?;
        writeln!(
            f,
            "killed by: reset check {}, flip-flop {}, pin only {}",
            self.by.reset, self.by.state, self.by.pin
        )?;
        for s in &self.survivors {
            writeln!(
                f,
                "  survivor #{}: {}{}",
                s.index,
                s.mutation.label(),
                if s.dead { "  [dead logic]" } else { "" }
            )?;
        }
        Ok(())
    }
}

/// Run the mutants of `plan` selected by `indices` against every reference.
///
/// The healthy netlist is run first: if it does not agree with every reference, "killed" would
/// mean nothing and the sweep refuses ([`LockstepError::Diverged`] is not used for that: the
/// healthy divergence is returned in `Err(Mutation)` text and the caller should call
/// [`Reference::check`] to see it). One simulator is built per mutant and reused for all batches.
pub fn sweep(
    healthy: &Netlist,
    refs: &[Reference],
    indices: impl IntoIterator<Item = usize>,
) -> Result<SweepReport, LockstepError> {
    let mut flat = healthy
        .flatten()
        .map_err(|e| LockstepError::Mutation(format!("flatten: {e:?}")))?;
    let plan = plan(&flat);
    let live = live_cells(&flat);
    for r in refs {
        if let Some(d) = r.check(&flat)? {
            return Err(LockstepError::Mutation(format!(
                "the healthy netlist already diverges, so no mutant could be judged:\n{d}"
            )));
        }
    }
    let roms = vec![[0u8; 16]; MAX_SCENARIOS];
    let mut report = SweepReport {
        total: 0,
        killed: 0,
        by: KillCounts::default(),
        survivors: Vec::new(),
    };
    for index in indices {
        let m = plan
            .get(index)
            .ok_or_else(|| LockstepError::Mutation(format!("mutation {index} out of range")))?
            .clone();
        let caught = with_mutation(&mut flat, &m, |net| {
            let mut gpu = TopGpu::new(net, &roms)?;
            for r in refs {
                if let Some(d) = r.check_on(&mut gpu)? {
                    return Ok(Some(d));
                }
            }
            Ok(None)
        })?;
        report.total += 1;
        match caught {
            Some(d) => {
                report.killed += 1;
                match (d.phase, d.kind) {
                    (Phase::Reset, _) => report.by.reset += 1,
                    (_, Kind::State) => report.by.state += 1,
                    _ => report.by.pin += 1,
                }
            }
            None => report.survivors.push(Survivor {
                index,
                dead: !live[m.cell],
                mutation: m,
            }),
        }
    }
    Ok(report)
}

/// The first divergence mutant `index` causes, if any (for reports and for tests of the hook).
pub fn first_divergence(
    healthy: &Netlist,
    refs: &[Reference],
    index: usize,
) -> Result<Option<Divergence>, LockstepError> {
    let mut flat = healthy
        .flatten()
        .map_err(|e| LockstepError::Mutation(format!("flatten: {e:?}")))?;
    let plan = plan(&flat);
    let m = plan
        .get(index)
        .ok_or_else(|| LockstepError::Mutation(format!("mutation {index} out of range")))?
        .clone();
    with_mutation(&mut flat, &m, |net| {
        for r in refs {
            if let Some(d) = r.check(net)? {
                return Ok(Some(d));
            }
        }
        Ok(None)
    })
}

/// Every mutation index of the plan (a convenience for a full sweep).
pub fn all_indices(flat: &Netlist) -> std::ops::Range<usize> {
    0..plan(flat).len()
}

/// The set of instance names of dead cells (for listing in a report).
pub fn dead_names(flat: &Netlist) -> HashSet<String> {
    let live = live_cells(flat);
    flat.modules
        .get(&flat.top)
        .map(|t| {
            t.instances
                .iter()
                .zip(&live)
                .filter(|(_, &l)| !l)
                .map(|(i, _)| i.name.clone())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dual_and_invert_tables_are_involutions_where_defined() {
        let kinds = [
            "AND2", "AND3", "AND4", "OR2", "OR3", "OR4", "NAND2", "NAND3", "NAND4", "NOR2", "NOR3",
            "NOR4", "XOR2", "XNOR2", "NOT", "BUF", "CONST_0", "CONST_1",
        ];
        for k in kinds {
            let d = dual(k).unwrap_or_else(|| panic!("{k} has a dual"));
            assert_eq!(dual(d), Some(k), "dual of dual of {k}");
        }
        for k in [
            "AND2", "AND3", "AND4", "OR2", "OR3", "OR4", "NAND2", "NAND3", "NAND4", "NOR2", "NOR3",
            "NOR4",
        ] {
            let i = invert(k).unwrap_or_else(|| panic!("{k} inverts"));
            assert_eq!(invert(i), Some(k), "invert of invert of {k}");
        }
        assert!(dual("DFF_R").is_none());
        assert!(invert("XOR2").is_none());
    }
}
