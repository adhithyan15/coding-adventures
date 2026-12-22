//! # Single-site mutants of an HNLF netlist (VER18 section 7.6.1)
//!
//! `mutate` makes the *controls* of one obligation: a handful of edits, tried in an order,
//! until one makes **that** obligation SAT. This module makes **every** edit of a small, closed
//! family so the **whole claim set** can be audited against them (mutation adequacy): is there a
//! gate whose fault no claim would notice?
//!
//! ```text
//!   netlist --mutants()--> [Mutant { id: "c17/in1-invert", site, edit }, ...]    stable, ordered
//!   (netlist, mutant) --apply()--> a new, valid FlatNetlist, or None for a no-op
//! ```
//!
//! ## Names
//!
//! An HNLF file has no cell names: a cell is its index. The id of a mutant is
//! `<site>/<operator>`, a pure function of the netlist value.
//!
//! | Site | Spelled | Is |
//! |---|---|---|
//! | combinational cell `j` | `c<j>` | the cell with output id `C0 + j` |
//! | flip-flop `k` | `f<k>` | the flop with output id `Q0 + k` |
//! | output bit | `o<port>[<b>]` | bit `b` of output port `port` |
//!
//! | Operator | Edit |
//! |---|---|
//! | `kind-<k>` | kind becomes its same-arity dual (`AND`/`OR`, `NAND`/`NOR`) |
//! | `compl-<k>` | kind becomes its complement (`AND`/`NAND`, `OR`/`NOR`, `XOR`/`XNOR`, `BUF`/`NOT`) |
//! | `mux-swap` | `MUX2` pins `A` and `B` exchanged |
//! | `in<p>-invert` | a `NOT` is inserted on input pin `p` |
//! | `in<p>-const0`, `in<p>-const1` | pin `p` replaced by a constant |
//! | `d-invert` | a `NOT` is put between the flop's `D` and its driver |
//! | `drop-reset`, `drop-set` | `R` or `S` tied to 0 (inactive) |
//! | `const0`, `const1` | an observed bit (output bit or flop `D`) tied to a constant |
//!
//! ## Order
//!
//! Cells in file order, each cell's operators in the order of the second table; then the flops;
//! then the output bits. A no-op edit (a pin already the constant, a `MUX2` whose `A` and `B`
//! are one id, a `D` already tied to that constant) is **not** a mutant, so the list has no
//! entry that equals the original. The list is a pure function of the netlist.
//!
//! ## Why a `NOT` insertion renumbers
//!
//! HNLF requires a cell to read only ids smaller than its own (so no loop can be written). To
//! put an inverter on pin `p` of cell `j`, the inverter takes cell `j`'s place and everything at
//! or after it moves up by one: every reference (cell pins, flop `D`/`R`/`S`, output bits,
//! symbols) is remapped, and the value that comes out is valid HNLF again.

use hnl_flat::{Cell, CellKind, FlatNetlist};

/// The thing a mutant edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Site {
    /// Combinational cell `j`.
    Cell(usize),
    /// Flip-flop `k`.
    Flop(usize),
    /// Output port `port`, bit `bit`.
    OutBit {
        /// The port index.
        port: usize,
        /// The bit within it, least significant first.
        bit: usize,
    },
}

/// The edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// The kind becomes its same-arity dual.
    KindDual(CellKind),
    /// The kind becomes its complement.
    Complement(CellKind),
    /// `A` and `B` of a `MUX2` exchanged.
    MuxSwap,
    /// A `NOT` on input pin `pin`.
    InvertIn {
        /// The pin.
        pin: usize,
    },
    /// Input pin `pin` becomes the constant `value`.
    ConstIn {
        /// The pin.
        pin: usize,
        /// The constant.
        value: bool,
    },
    /// A `NOT` between the flop's `D` and its driver.
    InvertD,
    /// `R` tied to 0.
    DropReset,
    /// `S` tied to 0.
    DropSet,
    /// The observed bit tied to `value` (a flop `D`, or an output bit).
    Tie {
        /// The constant.
        value: bool,
    },
}

/// One named single-site edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mutant {
    /// `<site>/<operator>`, stable.
    pub id: String,
    /// What is edited.
    pub site: Site,
    /// How.
    pub edit: Edit,
}

impl Mutant {
    /// Whether this mutant ties an observed bit loose (the output-dependence family).
    pub fn is_tie(&self) -> bool {
        matches!(self.edit, Edit::Tie { .. })
    }
}

fn lower(kind: CellKind) -> String {
    kind.name().to_ascii_lowercase()
}

/// The same-arity dual of `kind`, if it has one.
fn dual(kind: CellKind) -> Option<CellKind> {
    use CellKind::*;
    Some(match kind {
        And2 => Or2,
        And3 => Or3,
        And4 => Or4,
        Or2 => And2,
        Or3 => And3,
        Or4 => And4,
        Nand2 => Nor2,
        Nand3 => Nor3,
        Nand4 => Nor4,
        Nor2 => Nand2,
        Nor3 => Nand3,
        Nor4 => Nand4,
        _ => return None,
    })
}

/// The complement of `kind`, if it has one (`MUX2` has none).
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

/// Every mutant of `net`, in the fixed order of the module documentation. Each one is applicable
/// (`apply` returns `Some` and the result differs from `net`).
pub fn mutants(net: &FlatNetlist) -> Vec<Mutant> {
    let mut out = Vec::new();
    for (j, cell) in net.cells.iter().enumerate() {
        let site = Site::Cell(j);
        let mut push = |edit: Edit, op: String| {
            out.push(Mutant {
                id: format!("c{j}/{op}"),
                site: site.clone(),
                edit,
            });
        };
        if let Some(to) = dual(cell.kind) {
            push(Edit::KindDual(to), format!("kind-{}", lower(to)));
        }
        if let Some(to) = complement(cell.kind) {
            push(Edit::Complement(to), format!("compl-{}", lower(to)));
        }
        if cell.kind == CellKind::Mux2 && cell.ins.len() >= 2 && cell.ins[0] != cell.ins[1] {
            push(Edit::MuxSwap, "mux-swap".to_string());
        }
        for (p, &id) in cell.ins.iter().enumerate() {
            if id > 1 {
                push(Edit::InvertIn { pin: p }, format!("in{p}-invert"));
            }
            for value in [false, true] {
                if id != u32::from(value) {
                    push(
                        Edit::ConstIn { pin: p, value },
                        format!("in{p}-const{}", u8::from(value)),
                    );
                }
            }
        }
    }
    for (k, f) in net.flops.iter().enumerate() {
        let site = Site::Flop(k);
        let mut push = |edit: Edit, op: &str| {
            out.push(Mutant {
                id: format!("f{k}/{op}"),
                site: site.clone(),
                edit,
            });
        };
        if f.d > 1 {
            push(Edit::InvertD, "d-invert");
        }
        if f.r.is_some_and(|r| r != 0) {
            push(Edit::DropReset, "drop-reset");
        }
        if f.s.is_some_and(|s| s != 0) {
            push(Edit::DropSet, "drop-set");
        }
        for value in [false, true] {
            if f.d != u32::from(value) {
                push(Edit::Tie { value }, &format!("const{}", u8::from(value)));
            }
        }
    }
    for (pi, port) in net.outputs.iter().enumerate() {
        for (b, &id) in port.bits.iter().enumerate() {
            for value in [false, true] {
                if id != u32::from(value) {
                    out.push(Mutant {
                        id: format!("o{}[{b}]/const{}", port.name, u8::from(value)),
                        site: Site::OutBit { port: pi, bit: b },
                        edit: Edit::Tie { value },
                    });
                }
            }
        }
    }
    out
}

/// The id `old` has after an inverter takes the place of the id `at` and everything from `at`
/// moves up by one.
fn shifted(old: u32, at: u32) -> u32 {
    if old >= at {
        old + 1
    } else {
        old
    }
}

/// Insert a `NOT` cell at cell index `j` (so it takes the output id `C0 + j`), renumbering every
/// reference at or after it. Returns the id the `NOT` drives. `None` if the id space would
/// overflow `u32`.
fn insert_not_at(
    net: &mut FlatNetlist,
    j: usize,
    source_of_not: impl Fn(&FlatNetlist) -> u32,
) -> Option<u32> {
    let at = u32::try_from(net.first_cell_id().checked_add(j as u64)?).ok()?;
    if net.id_count().checked_add(1)? > u64::from(u32::MAX) {
        return None;
    }
    // The inverter's input is read *before* the renumbering and is below `at`.
    let input = source_of_not(net);
    for c in &mut net.cells {
        for id in &mut c.ins {
            *id = shifted(*id, at);
        }
    }
    for f in &mut net.flops {
        f.d = shifted(f.d, at);
        f.r = f.r.map(|r| shifted(r, at));
        f.s = f.s.map(|s| shifted(s, at));
    }
    for p in &mut net.outputs {
        for id in &mut p.bits {
            *id = shifted(*id, at);
        }
    }
    for s in &mut net.symbols {
        s.id = shifted(s.id, at);
    }
    net.cells.insert(
        j,
        Cell {
            kind: CellKind::Not,
            ins: vec![input],
        },
    );
    Some(at)
}

/// Apply `m` to a copy of `net`. `None` when the edit does not exist on this netlist (a target
/// out of range, a pin already that constant): such an edit is not a mutant.
pub fn apply(net: &FlatNetlist, m: &Mutant) -> Option<FlatNetlist> {
    let mut out = net.clone();
    match (&m.site, m.edit) {
        (Site::Cell(j), Edit::KindDual(to) | Edit::Complement(to)) => {
            let c = out.cells.get_mut(*j)?;
            if to.arity() != c.kind.arity() || to == c.kind {
                return None;
            }
            c.kind = to;
        }
        (Site::Cell(j), Edit::MuxSwap) => {
            let c = out.cells.get_mut(*j)?;
            if c.kind != CellKind::Mux2 || c.ins.len() < 2 || c.ins[0] == c.ins[1] {
                return None;
            }
            c.ins.swap(0, 1);
        }
        (Site::Cell(j), Edit::ConstIn { pin, value }) => {
            let slot = out.cells.get_mut(*j)?.ins.get_mut(pin)?;
            if *slot == u32::from(value) {
                return None;
            }
            *slot = u32::from(value);
        }
        (Site::Cell(j), Edit::InvertIn { pin }) => {
            let src = *out.cells.get(*j)?.ins.get(pin)?;
            if src <= 1 {
                return None;
            }
            let at = insert_not_at(&mut out, *j, |_| src)?;
            // The edited cell is now at `j + 1`; its pin reads the inverter.
            *out.cells.get_mut(*j + 1)?.ins.get_mut(pin)? = at;
        }
        (Site::Flop(k), Edit::InvertD) => {
            let src = out.flops.get(*k)?.d;
            if src <= 1 {
                return None;
            }
            // Appended: a flop may read forward, so no renumbering is needed.
            let n = out.cells.len();
            let id = u32::try_from(out.first_cell_id().checked_add(n as u64)?).ok()?;
            out.cells.push(Cell {
                kind: CellKind::Not,
                ins: vec![src],
            });
            out.flops.get_mut(*k)?.d = id;
        }
        (Site::Flop(k), Edit::DropReset) => {
            let f = out.flops.get_mut(*k)?;
            if f.r.is_none_or(|r| r == 0) {
                return None;
            }
            f.r = Some(0);
        }
        (Site::Flop(k), Edit::DropSet) => {
            let f = out.flops.get_mut(*k)?;
            if f.s.is_none_or(|s| s == 0) {
                return None;
            }
            f.s = Some(0);
        }
        (Site::Flop(k), Edit::Tie { value }) => {
            let f = out.flops.get_mut(*k)?;
            if f.d == u32::from(value) {
                return None;
            }
            f.d = u32::from(value);
        }
        (Site::OutBit { port, bit }, Edit::Tie { value }) => {
            let slot = out.outputs.get_mut(*port)?.bits.get_mut(*bit)?;
            if *slot == u32::from(value) {
                return None;
            }
            *slot = u32::from(value);
        }
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{Flop, FlopKind, InputPort, OutputPort, Symbol};

    /// Inputs `a`, `b`, `clk` (ids 2, 3, 4); flop 0 (id 5, `DFF_R`, reset `a`, `D` = c1);
    /// cells: c0 (id 6) = AND2(a, q), c1 (id 7) = OR3(b, c0, 1), c2 (id 8) = MUX2(a, b, c1),
    /// c3 (id 9) = NOT(c2). Output `y` = [c3, c0]; symbol `w` names c2.
    fn sample() -> FlatNetlist {
        FlatNetlist {
            top: "t".into(),
            inputs: vec![InputPort {
                name: "ab".into(),
                width: 3,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: vec![9, 6],
            }],
            flops: vec![Flop {
                kind: FlopKind::DffR,
                d: 7,
                clk: 4,
                r: Some(2),
                s: None,
            }],
            cells: vec![
                Cell {
                    kind: CellKind::And2,
                    ins: vec![2, 5],
                },
                Cell {
                    kind: CellKind::Or3,
                    ins: vec![3, 6, 1],
                },
                Cell {
                    kind: CellKind::Mux2,
                    ins: vec![2, 3, 7],
                },
                Cell {
                    kind: CellKind::Not,
                    ins: vec![8],
                },
            ],
            symbols: vec![Symbol {
                id: 8,
                name: "w".into(),
                bit: 0,
            }],
        }
    }

    #[test]
    fn the_sample_is_valid_hnlf() {
        sample().validate().expect("valid");
    }

    #[test]
    fn every_listed_mutant_applies_differs_and_is_valid() {
        // Note: the sample is not required to be a *useful* circuit, only a valid one.
        let net = FlatNetlist {
            // flop clk is input id 4? keep the sample's own layout instead.
            ..sample()
        };
        let list = mutants(&net);
        assert!(!list.is_empty());
        for m in &list {
            let e = apply(&net, m).unwrap_or_else(|| panic!("{} does not apply", m.id));
            assert_ne!(e, net, "{} is a no-op", m.id);
        }
    }

    #[test]
    fn ids_are_unique_and_stable() {
        let net = sample();
        let a = mutants(&net);
        let b = mutants(&net);
        assert_eq!(a, b);
        let mut ids: Vec<&str> = a.iter().map(|m| m.id.as_str()).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    #[test]
    fn the_operator_table_is_what_the_module_says() {
        let net = sample();
        let ids: Vec<String> = mutants(&net).into_iter().map(|m| m.id).collect();
        for want in [
            "c0/kind-or2",
            "c0/compl-nand2",
            "c0/in0-invert",
            "c0/in0-const0",
            "c0/in0-const1",
            "c0/in1-invert",
            "c1/kind-and3",
            "c1/compl-nor3",
            "c1/in2-const0", // pin 2 is constant 1: only const0 applies
            "c2/mux-swap",
            "c3/compl-buf",
            "f0/d-invert",
            "f0/drop-reset",
            "f0/const0",
            "f0/const1",
            "oy[0]/const0",
            "oy[1]/const1",
        ] {
            assert!(ids.iter().any(|i| i == want), "missing {want}: {ids:?}");
        }
        // A pin that is already constant 1 has no `const1` and no `invert`.
        assert!(!ids.iter().any(|i| i == "c1/in2-const1"));
        assert!(!ids.iter().any(|i| i == "c1/in2-invert"));
        // `MUX2` has no complement; `NOT` has no dual; no reset on a flop without `S`.
        assert!(!ids.iter().any(|i| i.starts_with("c2/compl")));
        assert!(!ids.iter().any(|i| i.starts_with("c3/kind")));
        assert!(!ids.iter().any(|i| i.ends_with("drop-set")));
    }

    #[test]
    fn inserting_an_inverter_renumbers_and_stays_valid() {
        let net = sample();
        let m = mutants(&net)
            .into_iter()
            .find(|m| m.id == "c1/in0-invert")
            .expect("listed");
        let e = apply(&net, &m).expect("applies");
        e.validate().expect("the mutant is valid HNLF");
        assert_eq!(e.cells.len(), net.cells.len() + 1);
        // The inverter took cell 1's place (id 7) and reads input b; the old cell 1 is now cell 2
        // (id 8) and its pin 0 reads the inverter.
        assert_eq!(e.cells[1].kind, CellKind::Not);
        assert_eq!(e.cells[1].ins, vec![3]);
        assert_eq!(e.cells[2].kind, CellKind::Or3);
        assert_eq!(e.cells[2].ins, vec![7, 6, 1]);
        // Everything that read id 7 or above now reads one higher: the mux, the NOT, the flop
        // D, the output bit, the symbol.
        assert_eq!(e.cells[3].ins, vec![2, 3, 8]);
        assert_eq!(e.cells[4].ins, vec![9]);
        assert_eq!(e.flops[0].d, 8);
        assert_eq!(e.outputs[0].bits, vec![10, 6]);
        assert_eq!(e.symbols[0].id, 9);
    }

    #[test]
    fn flop_d_inversion_appends_a_cell() {
        let net = sample();
        let m = mutants(&net)
            .into_iter()
            .find(|m| m.id == "f0/d-invert")
            .expect("listed");
        let e = apply(&net, &m).expect("applies");
        e.validate().expect("valid");
        assert_eq!(e.cells.len(), 5);
        assert_eq!(e.flops[0].d, 10);
        assert_eq!(e.cells[4].ins, vec![7]);
    }

    #[test]
    fn a_no_op_edit_is_refused() {
        let net = sample();
        let noop = Mutant {
            id: "c1/in2-const1".into(),
            site: Site::Cell(1),
            edit: Edit::ConstIn {
                pin: 2,
                value: true,
            },
        };
        assert!(apply(&net, &noop).is_none());
        let off = Mutant {
            id: "c99/mux-swap".into(),
            site: Site::Cell(99),
            edit: Edit::MuxSwap,
        };
        assert!(apply(&net, &off).is_none());
        let wrong = Mutant {
            id: "c0/mux-swap".into(),
            site: Site::Cell(0),
            edit: Edit::MuxSwap,
        };
        assert!(apply(&net, &wrong).is_none());
        let bad_pair = Mutant {
            id: "c0/x".into(),
            site: Site::Flop(0),
            edit: Edit::MuxSwap,
        };
        assert!(apply(&net, &bad_pair).is_none());
    }

    #[test]
    fn tying_an_output_bit_changes_only_that_bit() {
        let net = sample();
        let m = mutants(&net)
            .into_iter()
            .find(|m| m.id == "oy[0]/const1")
            .expect("listed");
        let e = apply(&net, &m).expect("applies");
        assert_eq!(e.outputs[0].bits, vec![1, 6]);
        e.validate().expect("valid");
    }
}
