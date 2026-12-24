//! # Numbering: which id each wire must have in the flat file
//!
//! [`crate::elab`] says *what* is in the flattening.  This module says *where* it sits, by the
//! rules of HNLF section 5.1 steps 2 to 5, restated from the specification:
//!
//! ```text
//!   id 0, id 1       the constants
//!   ids 2 ..         input bits, port by port in declaration order, least significant first
//!   Q0 ..            flip-flops, sorted by flat instance name (bytewise)
//!   C0 ..            combinational cells: repeatedly take, among the cells whose inputs are all
//!                    numbered, the one with the bytewise-smallest flat instance name
//! ```
//!
//! The cell order is a Kahn walk.  Where the converter keeps the "ready" cells in a binary heap of
//! ranks, this module keeps them in an **ordered set** of names: the smallest name is the first
//! element.  Same specification, different structure, so a slip in one is not copied into the
//! other.
//!
//! The result is a [`Numbering`]: for every wire the id the flat file must read, and for every id
//! a sentence saying what drives it (used in the refusal messages).

use std::collections::BTreeSet;

use gate_netlist_format::Direction;

use crate::elab::{Class, Elab, SourceDefect, Wire};

/// What drives a wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    /// A constant leaf.
    Const(bool),
    /// Bit `bit` of input port number `port` (counting inputs only).
    Input {
        /// Index among the input ports.
        port: usize,
        /// The bit.
        bit: u32,
    },
    /// The flip-flop leaf with this index.
    Flop(usize),
    /// The combinational cell leaf with this index.
    Cell(usize),
}

/// The ids the flat file must use, derived from the hierarchical source alone.
#[derive(Clone, Debug)]
pub struct Numbering {
    /// `IB`: the number of input bits.
    pub input_bits: u64,
    /// Leaf indices of the flip-flops, in id order (`Q0 + k`).
    pub flops: Vec<usize>,
    /// Leaf indices of the combinational cells, in id order (`C0 + j`).
    pub cells: Vec<usize>,
    /// Names of the input ports, in order, with their widths.
    pub inputs: Vec<(String, u32)>,
    /// The driver of each wire, if any.
    pub drivers: Vec<Option<Driver>>,
    /// First flip-flop id.
    pub q0: u64,
    /// First cell id.
    pub c0: u64,
    /// The id of each flop or cell leaf's output (`u32::MAX` for a constant).
    leaf_id: Vec<u32>,
}

impl Numbering {
    /// The id a driver has in the flat file.
    pub fn id_of(&self, d: Driver) -> u32 {
        let id = match d {
            Driver::Const(v) => u64::from(v),
            Driver::Input { port, bit } => {
                2 + self.inputs[..port]
                    .iter()
                    .map(|&(_, w)| u64::from(w))
                    .sum::<u64>()
                    + u64::from(bit)
            }
            Driver::Flop(leaf) | Driver::Cell(leaf) => u64::from(self.leaf_id[leaf]),
        };
        u32::try_from(id).unwrap_or(u32::MAX)
    }

    /// The id the wire must read, or `None` for a wire nothing drives.
    pub fn wire_id(&self, w: Wire) -> Option<u32> {
        self.drivers[w].map(|d| self.id_of(d))
    }

    /// One sentence on what an id of the flat file stands for in this numbering.
    pub fn describe(&self, elab: &Elab, id: u32) -> String {
        let id64 = u64::from(id);
        if id64 < 2 {
            return format!("id {id} (constant {id})");
        }
        if id64 < 2 + self.input_bits {
            let mut at = id64 - 2;
            for (name, width) in &self.inputs {
                if at < u64::from(*width) {
                    return format!("id {id} (input {name}[{at}])");
                }
                at -= u64::from(*width);
            }
        }
        if id64 >= self.q0 && id64 < self.c0 {
            let leaf = self.flops[(id64 - self.q0) as usize];
            return format!("id {id} (flop `{}`)", elab.leaves[leaf].name);
        }
        if id64 >= self.c0 && id64 < self.c0 + self.cells.len() as u64 {
            let leaf = self.cells[(id64 - self.c0) as usize];
            return format!("id {id} (output of cell `{}`)", elab.leaves[leaf].name);
        }
        format!("id {id} (no such id in the source)")
    }
}

/// Number the elaborated design.
pub fn number(elab: &Elab) -> Result<Numbering, SourceDefect> {
    // ---- the drivers ------------------------------------------------------
    let mut drivers: Vec<Option<Driver>> = vec![None; elab.wires.len()];
    let mut put = |w: Wire, d: Driver| -> Result<(), SourceDefect> {
        if drivers[w].is_some() {
            let (net, bit) = elab.wires[w].clone();
            return Err(SourceDefect::MultipleDrivers { net, bit });
        }
        drivers[w] = Some(d);
        Ok(())
    };
    let mut inputs: Vec<(String, u32)> = Vec::new();
    let mut input_bits = 0u64;
    for p in elab.ports.iter().filter(|p| p.dir == Direction::Input) {
        let port = inputs.len();
        for (bit, &w) in p.wires.iter().enumerate() {
            put(
                w,
                Driver::Input {
                    port,
                    bit: bit as u32,
                },
            )?;
        }
        inputs.push((p.name.clone(), p.wires.len() as u32));
        input_bits += p.wires.len() as u64;
    }
    let (mut flops, mut cells) = (Vec::new(), Vec::new());
    for (i, leaf) in elab.leaves.iter().enumerate() {
        let d = match leaf.class {
            Class::Const(v) => Driver::Const(v),
            Class::Flop(_) => {
                flops.push(i);
                Driver::Flop(i)
            }
            Class::Cell(_) => {
                cells.push(i);
                Driver::Cell(i)
            }
        };
        if let Some(w) = leaf.out {
            put(w, d)?;
        }
    }

    // ---- flip-flops: by flat name ------------------------------------------
    flops.sort_by(|&a, &b| {
        elab.leaves[a]
            .name
            .as_bytes()
            .cmp(elab.leaves[b].name.as_bytes())
    });
    // ---- cells: Kahn, smallest name first ----------------------------------
    let mut by_name = cells.clone();
    by_name.sort_by(|&a, &b| {
        elab.leaves[a]
            .name
            .as_bytes()
            .cmp(elab.leaves[b].name.as_bytes())
    });
    for pair in flops.windows(2).chain(by_name.windows(2)) {
        if elab.leaves[pair[0]].name == elab.leaves[pair[1]].name {
            return Err(SourceDefect::DuplicateName(
                elab.leaves[pair[0]].name.clone(),
            ));
        }
    }
    // A read of a wire nothing drives is refused wherever it is (flops included).
    for leaf in &elab.leaves {
        for &(pin, w) in &leaf.pins {
            if drivers[w].is_none() {
                return Err(SourceDefect::Undriven {
                    instance: leaf.name.clone(),
                    pin: pin.to_string(),
                });
            }
        }
    }
    for p in elab.ports.iter().filter(|p| p.dir == Direction::Output) {
        for (bit, &w) in p.wires.iter().enumerate() {
            if drivers[w].is_none() {
                return Err(SourceDefect::UndrivenOutput {
                    port: p.name.clone(),
                    bit: bit as u32,
                });
            }
        }
    }
    // For each cell, the cells it reads (one entry per pin) and the cells that read it.
    let mut waiting: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut readers: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    for &c in &cells {
        let mut n = 0;
        for &(_, w) in &elab.leaves[c].pins {
            if let Some(Driver::Cell(p)) = drivers[w] {
                n += 1;
                readers.entry(p).or_default().push(c);
            }
        }
        waiting.insert(c, n);
    }
    let name_rank: std::collections::HashMap<usize, usize> =
        by_name.iter().enumerate().map(|(r, &c)| (c, r)).collect();
    let mut ready: BTreeSet<usize> = cells
        .iter()
        .filter(|c| waiting[c] == 0)
        .map(|c| name_rank[c])
        .collect();
    let mut order = Vec::with_capacity(cells.len());
    while let Some(r) = ready.pop_first() {
        let c = by_name[r];
        order.push(c);
        for &reader in readers.get(&c).map(Vec::as_slice).unwrap_or_default() {
            let n = waiting.entry(reader).or_insert(0);
            *n -= 1;
            if *n == 0 {
                ready.insert(name_rank[&reader]);
            }
        }
    }
    if order.len() < cells.len() {
        let stuck = by_name
            .iter()
            .find(|c| !order.contains(c))
            .map_or("?".to_string(), |&c| elab.leaves[c].name.clone());
        return Err(SourceDefect::Loop(stuck));
    }
    let q0 = 2 + input_bits;
    let c0 = q0 + flops.len() as u64;
    let mut leaf_id = vec![u32::MAX; elab.leaves.len()];
    for (k, &l) in flops.iter().enumerate() {
        leaf_id[l] = u32::try_from(q0 + k as u64).unwrap_or(u32::MAX);
    }
    for (j, &l) in order.iter().enumerate() {
        leaf_id[l] = u32::try_from(c0 + j as u64).unwrap_or(u32::MAX);
    }
    Ok(Numbering {
        input_bits,
        flops,
        cells: order,
        inputs,
        drivers,
        q0,
        c0,
        leaf_id,
    })
}
