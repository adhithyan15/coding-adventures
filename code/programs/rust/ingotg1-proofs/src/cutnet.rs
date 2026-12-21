//! # Cutting a flat netlist into the pieces a proof can afford
//!
//! The engine enumerates every input pattern of a block (`domain: full`, rung `exhaustive`) only
//! when the block's *cut* (inputs and flop outputs together) is at most `enum_bits` wide, and it
//! refuses a comb claim on a module that has a flop. `ig1_lead`, the glue between the generic
//! `vga-timing` brick and the shader array, is one module with 12 flops and 20 + 1 + 1 input
//! bits: 34 bits in all, far too many to enumerate, although each *function* inside it is small.
//! GPU00 section 7.2 therefore asks for "`ig1_lead` sub-modules" (P6b), and the module as built
//! in G1-06 has none. This file makes them **from the built netlist itself**, so what is checked
//! is the chip's own gates and not a second copy of them.
//!
//! ```text
//!   original flat netlist                            a cut
//!
//!        h v hold                                   +--- keep only the cone of the chosen sinks
//!         |                                         |
//!   [ decode logic ] --tick_raw--> [frm flop]       |    tick_raw  becomes a FREE INPUT port
//!         |                    \--> [ f counter ]   |    (the driver cell is dropped)
//!      x, y, nstart ...                             +--- flops that are not kept must be cut
//!                                                        too, or the cut is refused
//! ```
//!
//! ## Why a cut is sound for the claim made about it
//!
//! A net replaced by a free input is quantified over **every** value, including the one the
//! driver would have produced. So a fact checked of the cut for all values of the free input is
//! true for the original wherever the original's driver is connected to it: the composition
//! `driver -> consumer` is the substitution of one value for the variable. The three pieces of
//! `ig1_lead` are cut at the same nets (`tick_raw`, `dload`, `hold_s`), taken from the same
//! netlist, so the pieces fit together by construction. What the cut does **not** do is check
//! that the netlist has no other path between the pieces: the cone traversal below refuses a
//! cut whose cone reaches a flop that is neither kept nor cut, which is the check that nothing
//! was left out.
//!
//! ## What the procedure does, exactly
//!
//! 1. Collect the roots: every id an output port reads and every pin (`D`, `CLK`, `R`, `S`) of a
//!    kept flop.
//! 2. Walk the fan-in of each root. A constant stays a constant, a **free net** stops the walk
//!    and becomes a new input, a **tied** flop becomes a constant, an input bit marks its port as
//!    used, a kept flop adds its own pins, a cell adds its inputs, and any other flop is a
//!    refusal.
//! 3. Renumber in the format's order (inputs, flops, cells; a cell reads only smaller ids, which a
//!    monotone renumbering of the survivors keeps true) and rewrite ports, flops, cells and
//!    symbols.
//! 4. Validate the result with the format's own checker (`FlatNetlist::validate`).
//!
//! This code is part of the trusted base of the glue claims, like the netlist converter:
//! `tests/cuts.rs` simulates the original and every cut on random vectors and compares them where
//! they must agree, `tests/sabotage.rs` runs the proofs on sabotaged leads built from the same
//! recipe, and `tests/wiring.rs` runs the lane cuts of the chip on chips with a planted wiring
//! fault.

use hnl_flat::{Cell, FlatNetlist, Flop, InputPort, OutputPort, Symbol};
use std::collections::BTreeSet;

/// What to cut out of a netlist.
#[derive(Clone, Debug, Default)]
pub struct CutSpec {
    /// The name of the new top.
    pub top: String,
    /// Indices (into the original flop list) of the flops to keep, in any order.
    pub keep_flops: Vec<usize>,
    /// Nets to replace by a fresh one-bit input port: `(original id, port name)`. The id may be
    /// a cell output, a flop output or an input bit.
    pub free_nets: Vec<(u32, String)>,
    /// Flops whose output is replaced by a constant: `(flop index, value)`.
    pub tie: Vec<(usize, bool)>,
    /// The output ports of the cut: `(name, original ids)`, LSB first.
    pub outputs: Vec<(String, Vec<u32>)>,
    /// Keep every original input port, used or not (a claim that says "does not depend on the
    /// inputs" must quantify over them).
    pub keep_all_inputs: bool,
}

/// A cut netlist and how it relates to the original.
#[derive(Clone, Debug)]
pub struct Cut {
    /// The cut netlist.
    pub net: FlatNetlist,
    /// `kept[k]` is the original index of flop `k` of the cut (ascending).
    pub kept: Vec<usize>,
}

impl Cut {
    /// The index in the cut of the original flop `orig`, if it was kept.
    pub fn flop_of(&self, orig: usize) -> Option<usize> {
        self.kept.iter().position(|&k| k == orig)
    }
}

/// Where each id of the original goes in the cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// Not reached.
    Dead,
    /// Replaced by constant 0 or 1.
    Const(u32),
    /// An original input bit (kept as part of its port).
    Input,
    /// A new free input.
    Free(usize),
    /// A kept flop.
    Flop,
    /// A kept cell.
    Cell,
}

/// The original flop index of the flop whose output is id `q`, or `None`.
pub fn flop_index_of(net: &FlatNetlist, q: u32) -> Option<usize> {
    let q0 = net.first_flop_id();
    let c0 = net.first_cell_id();
    let q = u64::from(q);
    (q >= q0 && q < c0).then(|| (q - q0) as usize)
}

/// Cut `net` as `spec` says. Total: a bad index, an unreachable flop or an invalid result is an
/// `Err`, never a panic.
pub fn cut(net: &FlatNetlist, spec: &CutSpec) -> Result<Cut, String> {
    let q0 = net.first_flop_id();
    let c0 = net.first_cell_id();
    let total = net.id_count();
    let in_range = |id: u32| u64::from(id) < total;
    let n_flops = net.flops.len();

    // ---- the plan: what happens to which id
    let mut fate = vec![Fate::Dead; total as usize];
    fate[0] = Fate::Const(0);
    fate[1] = Fate::Const(1);
    for (k, (id, _)) in spec.free_nets.iter().enumerate() {
        if !in_range(*id) || *id < 2 {
            return Err(format!("free net {id} is not a net of the netlist"));
        }
        fate[*id as usize] = Fate::Free(k);
    }
    let mut tied = vec![None; n_flops];
    for &(k, v) in &spec.tie {
        if k >= n_flops {
            return Err(format!("tied flop {k} does not exist"));
        }
        tied[k] = Some(v);
    }
    let mut keep = vec![false; n_flops];
    for &k in &spec.keep_flops {
        if k >= n_flops {
            return Err(format!("kept flop {k} does not exist"));
        }
        if tied[k].is_some() {
            return Err(format!("flop {k} is both kept and tied"));
        }
        keep[k] = true;
    }

    for (id, name) in &spec.free_nets {
        let idl = u64::from(*id);
        if idl >= q0
            && idl < c0
            && (keep[(idl - q0) as usize] || tied[(idl - q0) as usize].is_some())
        {
            return Err(format!(
                "free net {name} (id {id}) is the output of a flop that is also kept or tied"
            ));
        }
    }

    // ---- the walk (an explicit stack: no recursion)
    let mut stack: Vec<u32> = Vec::new();
    for (_, ids) in &spec.outputs {
        stack.extend(ids.iter().copied());
    }
    for k in 0..n_flops {
        if keep[k] {
            let f = &net.flops[k];
            stack.push(f.d);
            stack.push(f.clk);
            stack.extend(f.r);
            stack.extend(f.s);
        }
    }
    let mut used_input = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if !in_range(id) {
            return Err(format!("id {id} is outside the netlist"));
        }
        let u = id as usize;
        if fate[u] != Fate::Dead {
            continue;
        }
        let idl = u64::from(id);
        if idl < q0 {
            fate[u] = Fate::Input;
            used_input.insert(id);
        } else if idl < c0 {
            let k = (idl - q0) as usize;
            if let Some(v) = tied[k] {
                fate[u] = Fate::Const(u32::from(v));
            } else if keep[k] {
                fate[u] = Fate::Flop;
            } else {
                return Err(format!(
                    "the cone reaches flop {k} (id {id}), which is neither kept, cut nor tied"
                ));
            }
        } else {
            fate[u] = Fate::Cell;
            stack.extend(net.cells[(idl - c0) as usize].ins.iter().copied());
        }
    }

    // ---- inputs: a port is kept whole if any of its bits is used
    let mut new_inputs: Vec<InputPort> = Vec::new();
    let mut old_to_new = vec![0u32; total as usize];
    let mut next_id: u32 = 2;
    let mut first = 2u32;
    for p in &net.inputs {
        let range = first..first + p.width;
        first += p.width;
        let used = spec.keep_all_inputs || range.clone().any(|b| used_input.contains(&b));
        if !used {
            continue;
        }
        new_inputs.push(p.clone());
        for b in range {
            old_to_new[b as usize] = next_id;
            next_id += 1;
        }
    }
    // The free inputs follow, one port each.
    for (id, name) in &spec.free_nets {
        new_inputs.push(InputPort {
            name: name.clone(),
            width: 1,
        });
        // Remember the id of free input k through `fate`'s index.
        old_to_new[*id as usize] = next_id;
        next_id += 1;
    }
    // ---- flops and cells keep their order
    let kept: Vec<usize> = (0..n_flops).filter(|&k| keep[k]).collect();
    for &k in &kept {
        old_to_new[(q0 as usize) + k] = next_id;
        next_id += 1;
    }
    let kept_cells: Vec<usize> = (0..net.cells.len())
        .filter(|&j| fate[(c0 as usize) + j] == Fate::Cell)
        .collect();
    for &j in &kept_cells {
        old_to_new[(c0 as usize) + j] = next_id;
        next_id += 1;
    }
    let map = |id: u32| -> Result<u32, String> {
        match fate.get(id as usize) {
            Some(Fate::Const(v)) => Ok(*v),
            Some(Fate::Dead) | None => Err(format!("id {id} was not reached")),
            Some(_) => Ok(old_to_new[id as usize]),
        }
    };

    let mut flops: Vec<Flop> = Vec::with_capacity(kept.len());
    for &k in &kept {
        let f = &net.flops[k];
        flops.push(Flop {
            kind: f.kind,
            d: map(f.d)?,
            clk: map(f.clk)?,
            r: f.r.map(&map).transpose()?,
            s: f.s.map(&map).transpose()?,
        });
    }
    let mut cells: Vec<Cell> = Vec::with_capacity(kept_cells.len());
    for &j in &kept_cells {
        let c = &net.cells[j];
        cells.push(Cell {
            kind: c.kind,
            ins: c.ins.iter().map(|&i| map(i)).collect::<Result<_, _>>()?,
        });
    }
    let mut outputs: Vec<OutputPort> = Vec::with_capacity(spec.outputs.len());
    for (name, ids) in &spec.outputs {
        outputs.push(OutputPort {
            name: name.clone(),
            bits: ids.iter().map(|&i| map(i)).collect::<Result<_, _>>()?,
        });
    }
    // Symbols of surviving flops and cells keep their names (a monotone map keeps the order).
    let mut symbols: Vec<Symbol> = Vec::new();
    for s in &net.symbols {
        let idl = u64::from(s.id);
        let alive =
            idl >= q0 && matches!(fate.get(s.id as usize), Some(Fate::Flop) | Some(Fate::Cell));
        if alive {
            symbols.push(Symbol {
                id: old_to_new[s.id as usize],
                name: s.name.clone(),
                bit: s.bit,
            });
        }
    }
    let out = FlatNetlist {
        top: spec.top.clone(),
        inputs: new_inputs,
        outputs,
        flops,
        cells,
        symbols,
    };
    out.validate()
        .map_err(|e| format!("the cut netlist is not valid HNLF: {e:?}"))?;
    Ok(Cut { net: out, kept })
}

/// The index of the input port called `name`.
pub fn port_index(net: &FlatNetlist, name: &str) -> Result<usize, String> {
    net.inputs
        .iter()
        .position(|p| p.name == name)
        .ok_or_else(|| format!("no input port {name} in {}", net.top))
}

/// The ids of the output port called `name`.
pub fn output_bits(net: &FlatNetlist, name: &str) -> Result<Vec<u32>, String> {
    net.outputs
        .iter()
        .find(|p| p.name == name)
        .map(|p| p.bits.clone())
        .ok_or_else(|| format!("no output port {name} in {}", net.top))
}

/// The flop indices an output port reads, bit by bit (each bit must be a flop output).
pub fn output_flops(net: &FlatNetlist, name: &str) -> Result<Vec<usize>, String> {
    output_bits(net, name)?
        .into_iter()
        .map(|id| {
            flop_index_of(net, id)
                .ok_or_else(|| format!("output {name} bit (id {id}) is not a flop output"))
        })
        .collect()
}
