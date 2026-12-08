//! # The mutation catalogue (VER18 section 7.1), applied to the HNLF value
//!
//! A result that cannot be wrong is not evidence. Every obligation gets a **control**: a
//! deliberately broken copy of the same netlist that the same pipeline must find SAT. This
//! module makes the broken copies. They are edits of the [`FlatNetlist`] *value* (the artefact
//! the claim is bound to), so a mutant is imported by `hnl-aig` like any other design.
//!
//! | Id | Edit here | Targets |
//! |---|---|---|
//! | `M-sibling` | a cell's kind becomes its logical sibling (`AND`/`OR`, `NAND`/`NOR`, `XOR`/`XNOR`, `AND`/`NAND`, `OR`/`NOR`); `MUX2` swaps its `A` and `B` pins; a `DFF_R` becomes a `DFF_S` and back | a flipped gate |
//! | `M-invert` | a cell's output is complemented (the complement kind: `BUF`/`NOT`, `AND`/`NAND`, `OR`/`NOR`, `XOR`/`XNOR`) | an inverted net |
//! | `M-stuck` | a cell becomes a `BUF` of constant 0 or constant 1 | a stuck net |
//! | `M-spec` | not here: a spec-side control, `Mutation::SpecFlip` negates the spec bits of one group (`eval`) | a wrong spec |
//!
//! `M-relax` (drop a constraint) is a later slice.
//!
//! ## Divergence from VER18 7.2, recorded
//!
//! * **"Cells by hierarchical name in UTF-8 order."** An HNLF file has no cell names (cells are
//!   ids), so the canonical order here is the cell index, which is the HNLF id order. It is
//!   fixed by the file, so the candidate list and the recorded `control-index` are
//!   deterministic.
//! * **`M-invert`** inserts no new cell (that would renumber every id after it): a cell whose
//!   kind has a complement kind is replaced by it, which computes the same function as
//!   "insert a NOT on its output". `MUX2` has no complement kind and gets no `M-invert`.
//! * A candidate that would not change the netlist (a `MUX2` whose `A` and `B` are the same
//!   id, or a cell that is already stuck at that constant) is not a candidate at all.
//!
//! ## Cone of influence
//!
//! Candidates are restricted to cells with a path to a compared bit: backward from every
//! output bit and every flop `D`, `R` and `S` pin, through cells (a flop's `Q` is a cut input
//! and stops the walk). A cell outside the cone cannot change the verdict.
//!
//! ## Order
//!
//! Cells in index order; for each cell the `M-sibling` options in the order of the table above,
//! then `M-invert`, then `M-stuck` at 0, then at 1; then the flops. At most `max_candidates`.

use hnl_flat::{CellKind, FlatNetlist, FlopKind};

/// One named, deterministic edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mutation {
    /// No edit at all. **A test hook**: it can only come back UNSAT, which is a failed control
    /// (`HW06`), and proves the engine refuses a control that is not SAT.
    Identity,
    /// `M-sibling`: replace the kind of cell `cell`.
    Sibling {
        /// The cell index.
        cell: usize,
        /// The sibling kind.
        to: CellKind,
    },
    /// `M-sibling`: swap pins `A` and `B` of the `MUX2` cell `cell`.
    MuxSwap {
        /// The cell index.
        cell: usize,
    },
    /// `M-sibling`: turn flop `flop` from `DFF_R` into `DFF_S` or back.
    FlopSibling {
        /// The flop index.
        flop: usize,
    },
    /// `M-invert`: complement the output of cell `cell`.
    Invert {
        /// The cell index.
        cell: usize,
    },
    /// `M-stuck`: make cell `cell` the constant `value`.
    Stuck {
        /// The cell index.
        cell: usize,
        /// The constant.
        value: bool,
    },
    /// `M-spec`: negate the specification's bits of compared group `group` (not a netlist edit).
    SpecFlip {
        /// The group index (output ports in order, then `next-state`).
        group: usize,
    },
}

impl Mutation {
    /// The catalogue id of VER18 7.1 (`identity` for the test hook).
    pub fn id(&self) -> &'static str {
        match self {
            Mutation::Identity => "identity",
            Mutation::Sibling { .. } | Mutation::MuxSwap { .. } | Mutation::FlopSibling { .. } => {
                "M-sibling"
            }
            Mutation::Invert { .. } => "M-invert",
            Mutation::Stuck { .. } => "M-stuck",
            Mutation::SpecFlip { .. } => "M-spec",
        }
    }
}

/// The logical siblings of `kind`, in the order of the table of VER18 7.1.
fn siblings(kind: CellKind) -> Vec<CellKind> {
    use CellKind::*;
    match kind {
        And2 => vec![Or2, Nand2],
        And3 => vec![Or3, Nand3],
        And4 => vec![Or4, Nand4],
        Or2 => vec![And2, Nor2],
        Or3 => vec![And3, Nor3],
        Or4 => vec![And4, Nor4],
        Nand2 => vec![Nor2, And2],
        Nand3 => vec![Nor3, And3],
        Nand4 => vec![Nor4, And4],
        Nor2 => vec![Nand2, Or2],
        Nor3 => vec![Nand3, Or3],
        Nor4 => vec![Nand4, Or4],
        Xor2 => vec![Xnor2],
        Xor3 => vec![Xnor3],
        Xnor2 => vec![Xor2],
        Xnor3 => vec![Xor3],
        Buf | Not | Mux2 => Vec::new(),
    }
}

/// The complement kind: the same function with the output inverted.
fn complement(kind: CellKind) -> Option<CellKind> {
    use CellKind::*;
    Some(match kind {
        Buf => Not,
        Not => Buf,
        And2 => Nand2,
        And3 => Nand3,
        And4 => Nand4,
        Nand2 => And2,
        Nand3 => And3,
        Nand4 => And4,
        Or2 => Nor2,
        Or3 => Nor3,
        Or4 => Nor4,
        Nor2 => Or2,
        Nor3 => Or3,
        Nor4 => Or4,
        Xor2 => Xnor2,
        Xor3 => Xnor3,
        Xnor2 => Xor2,
        Xnor3 => Xor3,
        Mux2 => return None,
    })
}

/// Which cells are in the cone of influence of the compared bits (see the module docs).
/// Iterative; at most one visit per cell. Reads that point outside the id space are ignored,
/// so a hostile value cannot index out of range.
pub fn cone_cells(net: &FlatNetlist) -> Vec<bool> {
    let c0 = net.first_cell_id();
    let mut in_cone = vec![false; net.cells.len()];
    let mut stack: Vec<u32> = Vec::new();
    stack.extend(net.outputs.iter().flat_map(|p| p.bits.iter().copied()));
    for f in &net.flops {
        stack.push(f.d);
        stack.extend(f.r);
        stack.extend(f.s);
    }
    while let Some(id) = stack.pop() {
        let id = u64::from(id);
        if id < c0 {
            continue;
        }
        let Some(j) = usize::try_from(id - c0)
            .ok()
            .filter(|&j| j < net.cells.len())
        else {
            continue;
        };
        if in_cone[j] {
            continue;
        }
        in_cone[j] = true;
        stack.extend(net.cells[j].ins.iter().copied());
    }
    in_cone
}

/// The candidate list for `net`: at most `max` mutations, in the order of the module docs.
pub fn catalogue(net: &FlatNetlist, max: usize) -> Vec<Mutation> {
    let cone = cone_cells(net);
    let mut out: Vec<Mutation> = Vec::new();
    for (j, cell) in net.cells.iter().enumerate() {
        if out.len() >= max {
            break;
        }
        if !cone[j] {
            continue;
        }
        for to in siblings(cell.kind) {
            out.push(Mutation::Sibling { cell: j, to });
        }
        if cell.kind == CellKind::Mux2 && cell.ins.len() == 3 && cell.ins[0] != cell.ins[1] {
            out.push(Mutation::MuxSwap { cell: j });
        }
        if complement(cell.kind).is_some() {
            out.push(Mutation::Invert { cell: j });
        }
        for value in [false, true] {
            // Already a BUF of that constant: the edit changes nothing.
            let already = cell.kind == CellKind::Buf && cell.ins == [u32::from(value)];
            if !already {
                out.push(Mutation::Stuck { cell: j, value });
            }
        }
    }
    for (k, f) in net.flops.iter().enumerate() {
        if matches!(f.kind, FlopKind::DffR | FlopKind::DffS) {
            out.push(Mutation::FlopSibling { flop: k });
        }
    }
    out.truncate(max);
    out
}

/// Apply `m` to a copy of `net`. `None` for a spec-side mutation (no netlist edit) or an edit
/// whose target does not exist.
pub fn apply(net: &FlatNetlist, m: &Mutation) -> Option<FlatNetlist> {
    let mut out = net.clone();
    match *m {
        Mutation::Identity => {}
        Mutation::Sibling { cell, to } => out.cells.get_mut(cell)?.kind = to,
        Mutation::MuxSwap { cell } => {
            let c = out.cells.get_mut(cell)?;
            if c.ins.len() < 2 {
                return None;
            }
            c.ins.swap(0, 1);
        }
        Mutation::FlopSibling { flop } => {
            let f = out.flops.get_mut(flop)?;
            match f.kind {
                FlopKind::DffR => {
                    f.kind = FlopKind::DffS;
                    f.s = f.r.take();
                }
                FlopKind::DffS => {
                    f.kind = FlopKind::DffR;
                    f.r = f.s.take();
                }
                FlopKind::Dff | FlopKind::DffRs => return None,
            }
        }
        Mutation::Invert { cell } => {
            let c = out.cells.get_mut(cell)?;
            c.kind = complement(c.kind)?;
        }
        Mutation::Stuck { cell, value } => {
            let c = out.cells.get_mut(cell)?;
            c.kind = CellKind::Buf;
            c.ins = vec![u32::from(value)];
        }
        Mutation::SpecFlip { .. } => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{Cell, Flop, InputPort, OutputPort};

    const ALL: [CellKind; 21] = {
        use CellKind::*;
        [
            Buf, Not, And2, And3, And4, Or2, Or3, Or4, Nand2, Nand3, Nand4, Nor2, Nor3, Nor4, Xor2,
            Xor3, Xnor2, Xnor3, Mux2, Buf, Not,
        ]
    };

    /// One cell of every kind, every output observed, plus one flop of each kind.
    fn zoo(flops: &[FlopKind]) -> FlatNetlist {
        let fl: Vec<Flop> = flops
            .iter()
            .map(|&kind| Flop {
                kind,
                d: 2,
                clk: 1,
                r: matches!(kind, FlopKind::DffR | FlopKind::DffRs).then_some(2),
                s: matches!(kind, FlopKind::DffS | FlopKind::DffRs).then_some(2),
            })
            .collect();
        let c0 = 2 + 4 + fl.len() as u32;
        let cells: Vec<Cell> = ALL
            .iter()
            .map(|&kind| Cell {
                kind,
                ins: vec![2; kind.arity()],
            })
            .collect();
        let n = cells.len() as u32;
        FlatNetlist {
            top: "zoo".into(),
            inputs: vec![InputPort {
                name: "a".into(),
                width: 4,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: (c0..c0 + n).collect(),
            }],
            flops: fl,
            cells,
            symbols: Vec::new(),
        }
    }

    #[test]
    fn every_kind_has_the_documented_candidates() {
        let net = zoo(&[]);
        let cat = catalogue(&net, 10_000);
        let sib = cat
            .iter()
            .filter(|m| matches!(m, Mutation::Sibling { .. }))
            .count();
        // 6 AND/OR/NAND/NOR groups x 2 siblings x 3 arities = 24, plus the 4 xor/xnor.
        assert_eq!(sib, 28);
        // Mux2 on three equal inputs is not swapped; every other kind has a complement.
        assert!(!cat.iter().any(|m| matches!(m, Mutation::MuxSwap { .. })));
        for (j, cell) in net.cells.iter().enumerate() {
            let inv = apply(&net, &Mutation::Invert { cell: j });
            assert_eq!(
                inv.is_some(),
                cell.kind != CellKind::Mux2,
                "{:?}",
                cell.kind
            );
        }
        assert_eq!(
            cat.iter()
                .map(Mutation::id)
                .filter(|i| *i == "M-stuck")
                .count(),
            2 * ALL.len()
        );
    }

    #[test]
    fn a_buf_of_a_constant_is_not_stuck_again() {
        let mut net = zoo(&[]);
        net.cells[0] = Cell {
            kind: CellKind::Buf,
            ins: vec![1],
        };
        let cat = catalogue(&net, 10_000);
        let stuck0: Vec<_> = cat
            .iter()
            .filter(|m| matches!(m, Mutation::Stuck { cell: 0, .. }))
            .collect();
        assert_eq!(stuck0.len(), 1);
        assert!(matches!(stuck0[0], Mutation::Stuck { value: false, .. }));
    }

    #[test]
    fn flop_siblings_swap_reset_and_set() {
        let net = zoo(&[
            FlopKind::DffR,
            FlopKind::DffS,
            FlopKind::Dff,
            FlopKind::DffRs,
        ]);
        let cat = catalogue(&net, 10_000);
        let flops: Vec<_> = cat
            .iter()
            .filter(|m| matches!(m, Mutation::FlopSibling { .. }))
            .collect();
        assert_eq!(flops.len(), 2);
        let a = apply(&net, &Mutation::FlopSibling { flop: 0 }).unwrap();
        assert_eq!(
            (a.flops[0].kind, a.flops[0].r, a.flops[0].s),
            (FlopKind::DffS, None, Some(2))
        );
        let b = apply(&net, &Mutation::FlopSibling { flop: 1 }).unwrap();
        assert_eq!(
            (b.flops[1].kind, b.flops[1].r, b.flops[1].s),
            (FlopKind::DffR, Some(2), None)
        );
        assert!(apply(&net, &Mutation::FlopSibling { flop: 2 }).is_none());
        assert!(apply(&net, &Mutation::FlopSibling { flop: 3 }).is_none());
        assert!(apply(&net, &Mutation::FlopSibling { flop: 9 }).is_none());
    }

    #[test]
    fn apply_refuses_what_does_not_exist() {
        let mut net = zoo(&[]);
        let n = net.cells.len();
        assert!(apply(
            &net,
            &Mutation::Sibling {
                cell: n,
                to: CellKind::Or2
            }
        )
        .is_none());
        assert!(apply(&net, &Mutation::Invert { cell: n }).is_none());
        assert!(apply(
            &net,
            &Mutation::Stuck {
                cell: n,
                value: true
            }
        )
        .is_none());
        assert!(apply(&net, &Mutation::MuxSwap { cell: n }).is_none());
        assert!(apply(&net, &Mutation::SpecFlip { group: 0 }).is_none());
        assert!(apply(&net, &Mutation::Identity).is_some());
        net.cells[2].ins.truncate(2);
        assert!(apply(&net, &Mutation::MuxSwap { cell: 2 }).is_some());
        net.cells[2].ins.truncate(1);
        assert!(apply(&net, &Mutation::MuxSwap { cell: 2 }).is_none());
    }

    #[test]
    fn a_distinct_mux_is_swappable_and_reads_outside_the_id_space_are_ignored() {
        let mut net = zoo(&[]);
        let mux = net
            .cells
            .iter()
            .position(|c| c.kind == CellKind::Mux2)
            .unwrap();
        net.cells[mux].ins = vec![2, 3, 4];
        assert!(catalogue(&net, 10_000).contains(&Mutation::MuxSwap { cell: mux }));
        let m = apply(&net, &Mutation::MuxSwap { cell: mux }).unwrap();
        assert_eq!(m.cells[mux].ins, vec![3, 2, 4]);
        net.outputs[0].bits.push(u32::MAX);
        net.flops.clear();
        assert!(cone_cells(&net).iter().all(|&b| b));
        assert_eq!(catalogue(&net, 3).len(), 3);
    }
}
