//! Single-cell faults on the flattened Ingot-4 netlist.
//!
//! A *mutation* edits exactly **one cell instance** of the flattened netlist and
//! nothing else.  The plan is a deterministic list, built once from the healthy
//! netlist, in instance order; index `i` always means the same fault.
//!
//! ```text
//!   fault kind        applies to                    edit
//!   ----------        ----------                    ----
//!   Dual              AND<->OR NAND<->NOR           change cell_type, same pins
//!                     XOR<->XNOR NOT<->BUF
//!                     CONST_0<->CONST_1
//!   Invert            AND->NAND OR->NOR             change cell_type, same pins
//!                     NAND->AND NOR->OR
//!   Stuck(v)          every combinational cell      cell becomes CONST_v, keeps only pin Y
//!                     except constants
//!   SwapInputs        MUX2                          data inputs A and B exchanged
//!   DropReset         DFF_R                         becomes a plain DFF (no R pin)
//! ```
//!
//! Only combinational cells and flop resets are touched.  A flop's *output* is not
//! forced to a constant: replacing a flip-flop would delete a named state bit and
//! `TopCpu` reads the state by flop name.  A stuck flop is still covered, through
//! the cell that drives its D pin.
//!
//! The mutations are applied to a *copy* of one instance, never to the shared
//! netlist (see `NetlistOracle`), so a sweep cannot leave the design damaged.

use gate_netlist_format::{Instance, Netlist};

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
    /// use ingot4_oracles::mutants::{Fault, Mutation};
    /// let m = Mutation { cell: 3, name: "u_alu_g1".into(), kind: "AND2".into(), fault: Fault::Dual("OR2") };
    /// assert_eq!(m.label(), "u_alu_g1: AND2 -> OR2");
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

/// The cell with the dual function, if there is one.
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

/// The cell computing the complement of `kind`, where that is not already
/// `dual` (an `AND` and a `NAND` differ by an inversion, not by De Morgan).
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

/// True for cells that compute a value from inputs (so `Stuck` is meaningful).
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

/// The mutation plan of a flattened netlist: every fault, in instance order.
///
/// Returns an empty plan if `flat` has no top module (a malformed netlist is not
/// an error here; it simply has nothing to mutate).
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

/// Edit one instance in place.  `false` if the edit does not apply to this cell
/// (the plan never asks for such an edit, but a caller-built `Mutation` might).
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
            let a = inst.connections.remove("A");
            let b = inst.connections.remove("B");
            match (a, b) {
                (Some(a), Some(b)) => {
                    inst.connections.insert("A".to_string(), b);
                    inst.connections.insert("B".to_string(), a);
                    true
                }
                _ => false,
            }
        }
        Fault::DropReset => {
            inst.cell_type = "DFF".to_string();
            inst.connections.remove("R").is_some()
        }
    }
}
