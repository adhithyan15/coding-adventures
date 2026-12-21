//! # The comparison, and the reasons for refusing
//!
//! [`check`] elaborates the hierarchical source ([`crate::elab`]), numbers it
//! ([`crate::expected`]), and then holds the flat netlist against the result, in this order:
//!
//! ```text
//!   1  top name                      the flat design is called what the source's top is called
//!   2  top-level ports               inputs and outputs: names, widths, order
//!   3  cell-for-cell, by kind        no cell missing, none extra (a count per kind)
//!   4  flip-flops, one by one        kind, then D / CLK / R / S through the port bindings
//!   5  cells, one by one             kind, then every input pin through the port bindings
//!   6  output bits                   each reads the id of the wire the source drives it from
//!   7  symbols                       one per flip-flop: the flat net name carries the path
//! ```
//!
//! The order matters for the quality of the reason, not for the verdict: a dropped cell shifts
//! every later id, so the count (step 3) must be reported before the pins (step 5) that the shift
//! would otherwise make look wrong everywhere.
//!
//! ## What "through the port bindings" means
//!
//! Every pin of every primitive in the source reads a *wire*.  A wire is one net bit of the flat
//! design, shared by everything the hierarchy connects to it.  The numbering says which id that
//! wire has.  So a pin of the flat file is right exactly when it holds the id of the wire the
//! source binds that pin to, however many module ports the binding passes through.  Two wrong
//! shapes are told apart for the reader:
//!
//! * **swapped**: two pins of one cell hold each other's ids (an `A`/`B` exchange);
//! * **crossed**: a pin holds the id of some other wire altogether.

use gate_netlist_format::{Direction, Netlist};
use hnl_flat::{CellKind, FlatNetlist, FlopKind, HnlfError, Limits};

use crate::elab::{elaborate, input_pins, Class, Elab, SourceDefect};
use crate::expected::{number, Numbering};

/// Why a flat netlist is **not** the flattening of the source.  Every variant names the thing
/// that differs and both sides of the difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The source has no well-defined flattening, so nothing can be said about the flat file.
    Source(SourceDefect),
    /// The flat file is not a valid HNLF file (only [`check_bytes`]).
    Unreadable(String),
    /// The design names differ.
    TopName {
        /// The source's top module.
        expected: String,
        /// The flat file's design name.
        found: String,
    },
    /// An input or output port list differs.
    Ports {
        /// `input` or `output`.
        direction: &'static str,
        /// What the source says (one `name[width]` list).
        expected: String,
        /// What the flat file says.
        found: String,
    },
    /// The flat file has fewer cells of a kind than the source has primitives of that kind.
    CellMissing {
        /// The cell kind.
        kind: &'static str,
        /// How many the source has.
        expected: usize,
        /// How many the flat file has.
        found: usize,
    },
    /// The flat file has more cells of a kind than the source has.
    CellExtra {
        /// The cell kind.
        kind: &'static str,
        /// How many the source has.
        expected: usize,
        /// How many the flat file has.
        found: usize,
    },
    /// Fewer flip-flops of a kind than the source.
    FlopMissing {
        /// The flip-flop kind.
        kind: &'static str,
        /// How many the source has.
        expected: usize,
        /// How many the flat file has.
        found: usize,
    },
    /// More flip-flops of a kind than the source.
    FlopExtra {
        /// The flip-flop kind.
        kind: &'static str,
        /// How many the source has.
        expected: usize,
        /// How many the flat file has.
        found: usize,
    },
    /// The primitive at this place of the flat file has another kind than the source's.
    KindAt {
        /// `cell` or `flop`.
        what: &'static str,
        /// The id in the flat file.
        id: u32,
        /// The source instance that must sit there.
        instance: String,
        /// Its kind in the source.
        expected: &'static str,
        /// The kind in the flat file.
        found: &'static str,
    },
    /// One input pin reads a wire other than the one the source binds it to ("a crossed net").
    CrossedNet {
        /// The source instance (its flat path).
        instance: String,
        /// Its kind.
        kind: &'static str,
        /// The pin.
        pin: &'static str,
        /// What the source binds the pin to.
        expected: String,
        /// What the flat file reads.
        found: String,
    },
    /// Two pins of one primitive hold each other's ids ("a swapped port binding").
    SwappedPins {
        /// The source instance (its flat path).
        instance: String,
        /// Its kind.
        kind: &'static str,
        /// One pin.
        pin_a: &'static str,
        /// The other pin.
        pin_b: &'static str,
    },
    /// An output bit reads another id than the source drives it from.
    OutputBit {
        /// The port.
        port: String,
        /// The bit.
        bit: u32,
        /// What the source drives it from.
        expected: String,
        /// What the flat file reads.
        found: String,
    },
    /// The number of symbols is not the number of flip-flops.
    SymbolCount {
        /// One per flip-flop.
        expected: usize,
        /// What the flat file lists.
        found: usize,
    },
    /// A symbol (a flip-flop's net name and bit, which carries the instance path) differs.
    Symbol {
        /// The flip-flop's id.
        id: u32,
        /// The flip-flop's source instance.
        instance: String,
        /// `id`, `name` or `bit`.
        field: &'static str,
        /// What the source gives.
        expected: String,
        /// What the flat file says.
        found: String,
    },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Source(d) => write!(f, "the source has no flattening: {d}"),
            Refusal::Unreadable(e) => write!(f, "the flat file does not read: {e}"),
            Refusal::TopName { expected, found } => {
                write!(f, "design name: the source's top is `{expected}`, the flat file says `{found}`")
            }
            Refusal::Ports {
                direction,
                expected,
                found,
            } => write!(
                f,
                "{direction} ports differ: the source has [{expected}], the flat file [{found}]"
            ),
            Refusal::CellMissing {
                kind,
                expected,
                found,
            } => write!(
                f,
                "cell missing: the source has {expected} {kind} cell(s), the flat file {found}"
            ),
            Refusal::CellExtra {
                kind,
                expected,
                found,
            } => write!(
                f,
                "extra cell: the source has {expected} {kind} cell(s), the flat file {found}"
            ),
            Refusal::FlopMissing {
                kind,
                expected,
                found,
            } => write!(
                f,
                "flip-flop missing: the source has {expected} {kind}, the flat file {found}"
            ),
            Refusal::FlopExtra {
                kind,
                expected,
                found,
            } => write!(
                f,
                "extra flip-flop: the source has {expected} {kind}, the flat file {found}"
            ),
            Refusal::KindAt {
                what,
                id,
                instance,
                expected,
                found,
            } => write!(
                f,
                "{what} id {id} must be `{instance}` ({expected}), the flat file has a {found}"
            ),
            Refusal::CrossedNet {
                instance,
                kind,
                pin,
                expected,
                found,
            } => write!(
                f,
                "crossed net: pin {pin} of `{instance}` ({kind}) must read {expected}, the flat file reads {found}"
            ),
            Refusal::SwappedPins {
                instance,
                kind,
                pin_a,
                pin_b,
            } => write!(
                f,
                "swapped port binding: pins {pin_a} and {pin_b} of `{instance}` ({kind}) hold each other's ids"
            ),
            Refusal::OutputBit {
                port,
                bit,
                expected,
                found,
            } => write!(
                f,
                "output {port}[{bit}] must read {expected}, the flat file reads {found}"
            ),
            Refusal::SymbolCount { expected, found } => write!(
                f,
                "symbols: one per flip-flop is {expected}, the flat file lists {found}"
            ),
            Refusal::Symbol {
                id,
                instance,
                field,
                expected,
                found,
            } => write!(
                f,
                "symbol of flop id {id} (`{instance}`): {field} must be {expected}, the flat file says {found}"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// What a successful check covered, for the line the BUILD prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verified {
    /// Primitive instances found by walking the hierarchy (flops, cells and constants).
    pub leaves: usize,
    /// Combinational cells matched one for one.
    pub cells: usize,
    /// Flip-flops matched one for one.
    pub flops: usize,
    /// Constants (they are not cells: their readers read id 0 or 1).
    pub constants: usize,
    /// Input bits.
    pub input_bits: u64,
    /// Output bits.
    pub output_bits: usize,
    /// Individual pin bindings compared.
    pub pins: usize,
}

fn port_list(ports: impl Iterator<Item = (String, usize)>) -> String {
    ports
        .map(|(n, w)| format!("{n}[{w}]"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Hold a flat netlist against the hierarchical source it claims to flatten.
///
/// `Ok` means: the flat file is exactly what the source's flattening must be, by an elaboration
/// that shares no code with the converter.  `Err` says which part differs, and how.
///
/// ```
/// use gate_netlist_format::{Direction, Instance, Module, NetSlice, Netlist, Port};
/// use hnl_flat::{Cell, CellKind, FlatNetlist, InputPort, OutputPort};
/// use hnl_flat_check::{check, Refusal};
///
/// // y = NOT a
/// let mut m = Module::new("inv");
/// m.ports.push(Port::new("a", Direction::Input, 1));
/// m.ports.push(Port::new("y", Direction::Output, 1));
/// m.instances.push(
///     Instance::new("u0", "NOT")
///         .connect("A", NetSlice::single("a", 0))
///         .connect("Y", NetSlice::single("y", 0)),
/// );
/// let mut nl = Netlist::new("inv");
/// nl.modules.insert("inv".to_string(), m);
///
/// let mut flat = FlatNetlist {
///     top: "inv".to_string(),
///     inputs: vec![InputPort { name: "a".to_string(), width: 1 }],
///     outputs: vec![OutputPort { name: "y".to_string(), bits: vec![3] }],
///     cells: vec![Cell { kind: CellKind::Not, ins: vec![2] }],
///     ..FlatNetlist::default()
/// };
/// assert!(check(&nl, &flat).is_ok());
///
/// // The same file with its only cell dropped is refused, and the reason says which.
/// flat.cells.clear();
/// assert!(matches!(check(&nl, &flat), Err(Refusal::CellMissing { .. })));
/// ```
pub fn check(source: &Netlist, flat: &FlatNetlist) -> Result<Verified, Refusal> {
    let elab = elaborate(source).map_err(Refusal::Source)?;
    let num = number(&elab).map_err(Refusal::Source)?;
    let mut pins = 0usize;

    // ---- 1: the design name ------------------------------------------------
    if flat.top != elab.top {
        return Err(Refusal::TopName {
            expected: elab.top.clone(),
            found: flat.top.clone(),
        });
    }

    // ---- 2: the top-level ports --------------------------------------------
    let want_in = port_list(num.inputs.iter().map(|(n, w)| (n.clone(), *w as usize)));
    let have_in = port_list(
        flat.inputs
            .iter()
            .map(|p| (p.name.clone(), p.width as usize)),
    );
    if want_in != have_in {
        return Err(Refusal::Ports {
            direction: "input",
            expected: want_in,
            found: have_in,
        });
    }
    let outs: Vec<_> = elab
        .ports
        .iter()
        .filter(|p| p.dir == Direction::Output)
        .collect();
    let want_out = port_list(outs.iter().map(|p| (p.name.clone(), p.wires.len())));
    let have_out = port_list(flat.outputs.iter().map(|p| (p.name.clone(), p.bits.len())));
    if want_out != have_out {
        return Err(Refusal::Ports {
            direction: "output",
            expected: want_out,
            found: have_out,
        });
    }

    // ---- 3: cell for cell, by kind -----------------------------------------
    count_kinds(&elab, &num, flat)?;

    // ---- 4: flip-flops -----------------------------------------------------
    for (k, &leaf_ix) in num.flops.iter().enumerate() {
        let leaf = &elab.leaves[leaf_ix];
        let Class::Flop(kind) = leaf.class else {
            continue;
        };
        let id = (num.q0 + k as u64) as u32;
        let f = &flat.flops[k];
        if f.kind != kind {
            return Err(Refusal::KindAt {
                what: "flop",
                id,
                instance: leaf.name.clone(),
                expected: kind.name(),
                found: f.kind.name(),
            });
        }
        let found: Vec<Option<u32>> = input_pins(leaf.class)
            .iter()
            .map(|&pin| match pin {
                "D" => Some(f.d),
                "CLK" => Some(f.clk),
                "R" => f.r,
                _ => f.s,
            })
            .collect();
        pins += compare_pins(&elab, &num, leaf_ix, kind.name(), &found)?;
    }

    // ---- 5: combinational cells --------------------------------------------
    for (j, &leaf_ix) in num.cells.iter().enumerate() {
        let leaf = &elab.leaves[leaf_ix];
        let Class::Cell(kind) = leaf.class else {
            continue;
        };
        let id = (num.c0 + j as u64) as u32;
        let c = &flat.cells[j];
        if c.kind != kind {
            return Err(Refusal::KindAt {
                what: "cell",
                id,
                instance: leaf.name.clone(),
                expected: kind.name(),
                found: c.kind.name(),
            });
        }
        let found: Vec<Option<u32>> = (0..leaf.pins.len())
            .map(|i| c.ins.get(i).copied())
            .collect();
        pins += compare_pins(&elab, &num, leaf_ix, kind.name(), &found)?;
    }

    // ---- 6: output bits ----------------------------------------------------
    let mut output_bits = 0usize;
    for (port, flat_port) in outs.iter().zip(&flat.outputs) {
        for (bit, &w) in port.wires.iter().enumerate() {
            output_bits += 1;
            let want = num.wire_id(w).unwrap_or(u32::MAX);
            let have = flat_port.bits[bit];
            if want != have {
                return Err(Refusal::OutputBit {
                    port: port.name.clone(),
                    bit: bit as u32,
                    expected: num.describe(&elab, want),
                    found: num.describe(&elab, have),
                });
            }
        }
    }

    // ---- 7: symbols --------------------------------------------------------
    check_symbols(&elab, &num, flat)?;

    Ok(Verified {
        leaves: elab.leaves.len(),
        cells: num.cells.len(),
        flops: num.flops.len(),
        constants: elab.leaves.len() - num.cells.len() - num.flops.len(),
        input_bits: num.input_bits,
        output_bits,
        pins,
    })
}

/// [`check`] on the bytes of an HNLF file: the file is read first (with the format's ceilings),
/// and an unreadable file is a refusal.
pub fn check_bytes(source: &Netlist, bytes: &[u8]) -> Result<Verified, Refusal> {
    let flat = hnl_flat::read(bytes, &Limits::CEILING)
        .map_err(|e: HnlfError| Refusal::Unreadable(e.to_string()))?;
    check(source, &flat)
}

/// Step 3: for each kind, the source's count against the flat file's.
fn count_kinds(elab: &Elab, num: &Numbering, flat: &FlatNetlist) -> Result<(), Refusal> {
    for kind in CellKind::ALL {
        let expected = num
            .cells
            .iter()
            .filter(|&&l| elab.leaves[l].class == Class::Cell(kind))
            .count();
        let found = flat.cells.iter().filter(|c| c.kind == kind).count();
        if found < expected {
            return Err(Refusal::CellMissing {
                kind: kind.name(),
                expected,
                found,
            });
        }
        if found > expected {
            return Err(Refusal::CellExtra {
                kind: kind.name(),
                expected,
                found,
            });
        }
    }
    for kind in FlopKind::ALL {
        let expected = num
            .flops
            .iter()
            .filter(|&&l| elab.leaves[l].class == Class::Flop(kind))
            .count();
        let found = flat.flops.iter().filter(|c| c.kind == kind).count();
        if found < expected {
            return Err(Refusal::FlopMissing {
                kind: kind.name(),
                expected,
                found,
            });
        }
        if found > expected {
            return Err(Refusal::FlopExtra {
                kind: kind.name(),
                expected,
                found,
            });
        }
    }
    Ok(())
}

/// The pins of one primitive: each must hold the id of the wire the source binds it to.
/// Returns how many pins were compared.
fn compare_pins(
    elab: &Elab,
    num: &Numbering,
    leaf_ix: usize,
    kind: &'static str,
    found: &[Option<u32>],
) -> Result<usize, Refusal> {
    let leaf = &elab.leaves[leaf_ix];
    let want: Vec<u32> = leaf
        .pins
        .iter()
        .map(|&(_, w)| num.wire_id(w).unwrap_or(u32::MAX))
        .collect();
    let bad: Vec<usize> = (0..want.len())
        .filter(|&i| found[i] != Some(want[i]))
        .collect();
    // Two pins that hold each other's ids: swapped.
    if let [a, b] = bad[..] {
        if found[a] == Some(want[b]) && found[b] == Some(want[a]) {
            return Err(Refusal::SwappedPins {
                instance: leaf.name.clone(),
                kind,
                pin_a: leaf.pins[a].0,
                pin_b: leaf.pins[b].0,
            });
        }
    }
    if let Some(&i) = bad.first() {
        return Err(Refusal::CrossedNet {
            instance: leaf.name.clone(),
            kind,
            pin: leaf.pins[i].0,
            expected: num.describe(elab, want[i]),
            found: found[i].map_or("no id".to_string(), |id| num.describe(elab, id)),
        });
    }
    Ok(want.len())
}

/// Step 7: one symbol per flip-flop, in id order, carrying the flat name of its Q net.
fn check_symbols(elab: &Elab, num: &Numbering, flat: &FlatNetlist) -> Result<(), Refusal> {
    if flat.symbols.len() != num.flops.len() {
        return Err(Refusal::SymbolCount {
            expected: num.flops.len(),
            found: flat.symbols.len(),
        });
    }
    for (k, &leaf_ix) in num.flops.iter().enumerate() {
        let leaf = &elab.leaves[leaf_ix];
        let Some(q) = leaf.out else {
            return Err(Refusal::Source(SourceDefect::Unconnected {
                instance: leaf.name.clone(),
                pin: "Q".to_string(),
            }));
        };
        let (name, bit) = &elab.wires[q];
        let id = (num.q0 + k as u64) as u32;
        let s = &flat.symbols[k];
        let differ = |field: &'static str, expected: String, found: String| Refusal::Symbol {
            id,
            instance: leaf.name.clone(),
            field,
            expected,
            found,
        };
        if s.id != id {
            return Err(differ("id", id.to_string(), s.id.to_string()));
        }
        if &s.name != name {
            return Err(differ("name", format!("`{name}`"), format!("`{}`", s.name)));
        }
        if s.bit != *bit {
            return Err(differ("bit", bit.to_string(), s.bit.to_string()));
        }
    }
    Ok(())
}
