//! # Small edits of a flat netlist (the planted faults of slice G1-10)
//!
//! The faults the non-interference and budget claims must reject are not faults of a module the
//! chip generator can build with a hook: "lane 1's `d` feeds the `grp` strobe" is a wire that
//! should not exist. `ingotg1-netlist` is not edited by this program, so such a fault is planted
//! in the **flat** netlist of the real chip, by the three operations below. They are as small as
//! they sound, and each keeps the format's one rule (a cell reads only ids smaller than its own):
//!
//! ```text
//!   add_cell(net, kind, ins)            a new cell at the END, so every input it reads is older
//!   feed_flop_d(net, flop, extra)       D := OR2(D, extra)   a new wire INTO a flop's D pin
//!   retarget_cell_input(net, cell, pin, new)    one read of a cell now reads `new` (< the cell)
//! ```
//!
//! `feed_flop_d` is how "the lane's `moff` is fed into `done`" is written: after the edit the
//! next value of `done` is `D OR moff`, a function of the lane's flop.

use hnl_flat::{Cell, CellKind, FlatNetlist};

/// Append a cell reading `ins` and return the id of its output. The id is the new last id, so
/// every id in `ins` (already in the netlist) is smaller than it.
pub fn add_cell(net: &mut FlatNetlist, kind: CellKind, ins: &[u32]) -> u32 {
    let id = net.id_count() as u32;
    net.cells.push(Cell {
        kind,
        ins: ins.to_vec(),
    });
    id
}

/// The netlist must still be valid HNLF after an edit.
pub fn validated(net: FlatNetlist, what: &str) -> Result<FlatNetlist, String> {
    net.validate()
        .map_err(|e| format!("{what}: the edited netlist is not valid HNLF: {e:?}"))?;
    Ok(net)
}

/// The id of the output of flop `k`.
pub fn flop_q(net: &FlatNetlist, k: usize) -> u32 {
    (net.first_flop_id() as usize + k) as u32
}

/// Make the `D` pin of flop `k` read `D OR extra`.
pub fn feed_flop_d(net: &mut FlatNetlist, k: usize, extra: u32) -> Result<(), String> {
    let d = net
        .flops
        .get(k)
        .ok_or_else(|| format!("flop {k} does not exist"))?
        .d;
    let or = add_cell(net, CellKind::Or2, &[d, extra]);
    net.flops[k].d = or;
    Ok(())
}

/// Make input `pin` of cell number `cell` (an index into `net.cells`) read `new`.
pub fn retarget_cell_input(
    net: &mut FlatNetlist,
    cell: usize,
    pin: usize,
    new: u32,
) -> Result<(), String> {
    let c0 = net.first_cell_id();
    let own = c0 + cell as u64;
    let c = net
        .cells
        .get_mut(cell)
        .ok_or_else(|| format!("cell {cell} does not exist"))?;
    if u64::from(new) >= own {
        return Err(format!(
            "cell {cell} would read id {new}, which is not older than its own output {own}"
        ));
    }
    let slot = c
        .ins
        .get_mut(pin)
        .ok_or_else(|| format!("cell {cell} has no input {pin}"))?;
    *slot = new;
    Ok(())
}
