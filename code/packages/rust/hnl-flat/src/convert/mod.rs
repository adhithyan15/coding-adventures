//! # Conversions between HNL and HNLF (spec section 5, feature `hnl`)
//!
//! ```text
//!   HNL (hierarchical, named, JSON)             HNLF (flat, numbered, text)
//!
//!   gate_netlist_format::Netlist  --from_netlist-->  FlatNetlist --write--> bytes
//!                                 <--to_netlist----                         |
//!                                                                  identity (sha256)
//! ```
//!
//! * [`from_netlist`] is **normative**: the same HNL netlist always gives the
//!   same `FlatNetlist`, hence the same bytes and the same identity. Read its
//!   module for the algorithm.
//! * [`to_netlist`] makes a one-module HNL netlist for tools that speak HNL
//!   JSON. It preserves behaviour, not structure (spec 5.3).
//!
//! Both are total: they return a [`ConvertError`] for anything outside the
//! format and never panic on a hostile or hand-built value.
//!
//! ## The pin tables shared by both directions
//!
//! HNL names pins; HNLF numbers them by position. [`cell_pins`] and
//! [`flop_pins`] are the one table that maps between the two, written next to
//! the spec's pin lists (1.1, 1.2):
//!
//! ```text
//!   BUF NOT                     A
//!   AND2 OR2 NAND2 NOR2 XOR2 XNOR2        A B
//!   AND3 OR3 NAND3 NOR3 XOR3 XNOR3        A B C
//!   AND4 OR4 NAND4 NOR4                   A B C D
//!   MUX2                        A B S     (Y = S ? B : A)
//!   DFF D CLK    DFF_R D CLK R    DFF_S D CLK S    DFF_RS D CLK R S
//! ```

mod error;
mod from_netlist;
mod to_netlist;

pub use error::{ConvertError, NameKind, NameProblem};
pub use from_netlist::{from_netlist, from_netlist_with};
pub use to_netlist::to_netlist;

use crate::{CellKind, FlopKind};

/// The input pin names of a combinational cell, in file order.
pub(crate) fn cell_pins(kind: CellKind) -> &'static [&'static str] {
    match kind {
        CellKind::Mux2 => &["A", "B", "S"],
        _ => &["A", "B", "C", "D"][..kind.arity()],
    }
}

/// The input pin names of a flop, in file order (`D CLK [R] [S]`).
pub(crate) fn flop_pins(kind: FlopKind) -> &'static [&'static str] {
    match kind {
        FlopKind::Dff => &["D", "CLK"],
        FlopKind::DffR => &["D", "CLK", "R"],
        FlopKind::DffS => &["D", "CLK", "S"],
        FlopKind::DffRs => &["D", "CLK", "R", "S"],
    }
}
