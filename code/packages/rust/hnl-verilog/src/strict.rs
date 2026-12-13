//! # The strict asynchronous-pin check (spec section 2.2)
//!
//! An asynchronous reset or set is a *level* that wakes the flop. If the
//! level is the output of a reconvergent cone, a real gate network (and an
//! IEEE 1364 event simulator) can show a brief pulse while the inputs settle,
//! even though the zero-delay value never leaves 0:
//!
//! ```text
//!   r = x & ~x         zero-delay value: always 0
//!                      event simulation: x rises, the AND sees the new x
//!                      before the NOT has updated -> a zero-width 1, and
//!                      the flop's `always` block runs with no clock
//! ```
//!
//! HNLF cannot see this (it has no time), so the writer offers an opt-in
//! rule that is easy to check and sufficient: a pin is **hazard-free** when
//! it is
//!
//! * a constant tie (id 0 or 1), possibly through `BUF`/`NOT`; or
//! * a primary-input bit, possibly through a chain of `BUF`/`NOT` cells.
//!
//! A chain from one input has exactly one transition per input change, so no
//! pulse can be made from it. A `DFF_RS` has one more rule: if `R` and `S`
//! trace to the **same** input bit, one input change releases or raises both
//! together, which is a race in Verilog and in silicon alike.
//!
//! The walk is a loop bounded by the cell count, so it cannot spin on any
//! input, and each pin costs at most `C` steps.

use hnl_flat::{CellKind, FlatNetlist, FlopKind};

use crate::error::{Hazard, VerilogError};

/// Where a hazard-free pin comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A constant (`0` or `1`, perhaps inverted).
    Tie,
    /// The primary-input bit with this id.
    Input(u32),
}

/// Follow `BUF`/`NOT` cells down from `id`; `None` if anything else is on
/// the way. A flop output cannot be on an `R`/`S` path in a valid netlist
/// (hnl-flat 1.4); it is refused here anyway, as the independent check.
fn trace(net: &FlatNetlist, mut id: u32) -> Option<Source> {
    let q0 = net.first_flop_id() as u32;
    let c0 = net.first_cell_id() as u32;
    // One step per cell at most: a validated netlist is acyclic, and the
    // bound makes that a fact of the loop rather than an assumption.
    for _ in 0..=net.cells.len() {
        if id < 2 {
            return Some(Source::Tie);
        }
        if id < q0 {
            return Some(Source::Input(id));
        }
        if id < c0 {
            return None; // a flop output
        }
        let cell = net.cells.get((id - c0) as usize)?;
        match cell.kind {
            CellKind::Buf | CellKind::Not => id = cell.ins[0],
            _ => return None,
        }
    }
    None
}

/// Check every flop of a validated netlist.
pub(crate) fn check(net: &FlatNetlist) -> Result<(), VerilogError> {
    let q0 = net.first_flop_id() as u32;
    for (k, f) in net.flops.iter().enumerate() {
        let q = q0 + k as u32;
        let mut sources = [None, None];
        for (slot, (pin, id)) in [("R", f.r), ("S", f.s)].into_iter().enumerate() {
            let Some(id) = id else { continue };
            match trace(net, id) {
                Some(s) => sources[slot] = Some(s),
                None => {
                    return Err(VerilogError::AsyncNotHazardFree {
                        flop: q,
                        pin,
                        why: Hazard::Cone,
                    })
                }
            }
        }
        if f.kind == FlopKind::DffRs {
            if let [Some(Source::Input(a)), Some(Source::Input(b))] = sources {
                if a == b {
                    return Err(VerilogError::AsyncNotHazardFree {
                        flop: q,
                        pin: "S",
                        why: Hazard::SharedSource,
                    });
                }
            }
        }
    }
    Ok(())
}
