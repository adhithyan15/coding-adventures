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
//!   8  validity                      the flat value passes `FlatNetlist::validate` (HNLF rules)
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
    /// The flat value is not a valid HNLF value.  Either a primitive has the wrong shape (a cell
    /// with the wrong number of inputs, a flip-flop with a pin its kind does not have), found
    /// before any comparison, or the file matches the source but breaks an HNLF rule (a clock
    /// read as data, a reset that is not state independent), found by `FlatNetlist::validate`
    /// after every comparison passed.
    Invalid(String),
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
            Refusal::Invalid(e) => write!(f, "the flat value is malformed: {e}"),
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
pub struct Checked {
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
    /// Primitives that sit below at least one module instance.  A flattener that only ever sees
    /// a flat input has nothing to rename or bind; this says how much hierarchy was exercised.
    pub nested: usize,
    /// The deepest instance path of any primitive (0: every primitive is in the top module).
    pub depth: usize,
}

/// A port list for a message.  Names are quoted, so a name with a space or a bracket in it cannot
/// read as two ports; the comparison itself is on the `(name, width)` pairs, never on this text.
fn port_list(ports: &[(String, u32)]) -> String {
    ports
        .iter()
        .map(|(n, w)| format!("{n:?}[{w}]"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Hold a flat netlist against the hierarchical source it claims to flatten.
///
/// `Ok` means: the flat file is exactly what the source's flattening must be, by an elaboration
/// that shares no code with the flattener or the converter (it shares their specification, see the
/// module documentation of `elab`).  `Err` says which part differs, and how.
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
pub fn check(source: &Netlist, flat: &FlatNetlist) -> Result<Checked, Refusal> {
    let elab = elaborate(source).map_err(Refusal::Source)?;
    let num = number(&elab).map_err(Refusal::Source)?;
    // A flat value whose primitives have the wrong *shape* (an extra trailing id on a cell, a
    // reset pin on a plain flip-flop, ...) is refused before anything is compared with it, so that
    // the comparison below can index pins without guessing.  A source with no flattening is
    // reported first: that is the more useful answer.  Ids out of range and the like are not
    // refused here: they are wrong pins, and the comparison says which.
    check_shape(flat)?;
    let mut pins = 0usize;

    // ---- 1: the design name ------------------------------------------------
    if flat.top != elab.top {
        return Err(Refusal::TopName {
            expected: elab.top.clone(),
            found: flat.top.clone(),
        });
    }

    // ---- 2: the top-level ports --------------------------------------------
    let want_in: Vec<(String, u32)> = num.inputs.clone();
    let have_in: Vec<(String, u32)> = flat
        .inputs
        .iter()
        .map(|p| (p.name.clone(), p.width))
        .collect();
    if want_in != have_in {
        return Err(Refusal::Ports {
            direction: "input",
            expected: port_list(&want_in),
            found: port_list(&have_in),
        });
    }
    let outs: Vec<_> = elab
        .ports
        .iter()
        .filter(|p| p.dir == Direction::Output)
        .collect();
    let want_out: Vec<(String, u32)> = outs
        .iter()
        .map(|p| (p.name.clone(), p.wires.len() as u32))
        .collect();
    let have_out: Vec<(String, u32)> = flat
        .outputs
        .iter()
        .map(|p| (p.name.clone(), p.bits.len() as u32))
        .collect();
    if want_out != have_out {
        return Err(Refusal::Ports {
            direction: "output",
            expected: port_list(&want_out),
            found: port_list(&have_out),
        });
    }
    // The two lists are equal, so `outs` and `flat.outputs` pair up one for one, bit for bit.
    debug_assert_eq!(outs.len(), flat.outputs.len());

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
        // `check_shape` has run and the kind is the source's, so exactly the pins of the kind are set;
        // a missing one would read as an id that exists nowhere.
        let found: Vec<u32> = input_pins(leaf.class)
            .iter()
            .map(|&pin| match pin {
                "D" => f.d,
                "CLK" => f.clk,
                "R" => f.r.unwrap_or(u32::MAX),
                _ => f.s.unwrap_or(u32::MAX),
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
        let found: Vec<u32> = (0..leaf.pins.len())
            .map(|i| c.ins.get(i).copied().unwrap_or(u32::MAX))
            .collect();
        pins += compare_pins(&elab, &num, leaf_ix, kind.name(), &found)?;
    }

    // ---- 6: output bits ----------------------------------------------------
    let mut output_bits = 0usize;
    for (port, flat_port) in outs.iter().zip(&flat.outputs) {
        for (bit, &w) in port.wires.iter().enumerate() {
            output_bits += 1;
            let want = num.wire_id(w).unwrap_or(u32::MAX);
            let Some(&have) = flat_port.bits.get(bit) else {
                return Err(Refusal::Ports {
                    direction: "output",
                    expected: format!("{:?} with bit {bit}", port.name),
                    found: format!("{:?} with {} bits", flat_port.name, flat_port.bits.len()),
                });
            };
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

    // ---- 8: the flat value is a valid HNLF value ---------------------------------------
    // Everything above says the flat file is what the source flattens to.  This says it is also a
    // legal HNLF file (widths, the clock rules of section 5.1 step 8, reset independence), so
    // that an `Ok` is a valid flattening and not merely a faithful copy of an invalid design.
    flat.validate()
        .map_err(|e| Refusal::Invalid(e.to_string()))?;

    Ok(Checked {
        leaves: elab.leaves.len(),
        cells: num.cells.len(),
        flops: num.flops.len(),
        constants: elab.leaves.len() - num.cells.len() - num.flops.len(),
        input_bits: num.input_bits,
        output_bits,
        pins,
        nested: elab.leaves.iter().filter(|l| !l.path.is_empty()).count(),
        depth: elab.leaves.iter().map(|l| l.path.len()).max().unwrap_or(0),
    })
}

/// Every cell has the arity of its kind, and every flip-flop exactly the pins of its kind.
fn check_shape(flat: &FlatNetlist) -> Result<(), Refusal> {
    for (j, c) in flat.cells.iter().enumerate() {
        if c.ins.len() != c.kind.arity() {
            return Err(Refusal::Invalid(format!(
                "cell {j} ({}) has {} inputs, its kind has {}",
                c.kind.name(),
                c.ins.len(),
                c.kind.arity()
            )));
        }
    }
    for (k, f) in flat.flops.iter().enumerate() {
        if f.r.is_some() != f.kind.has_r() || f.s.is_some() != f.kind.has_s() {
            return Err(Refusal::Invalid(format!(
                "flip-flop {k} ({}) has the wrong set of R and S pins for its kind",
                f.kind.name()
            )));
        }
    }
    Ok(())
}

/// [`check`] on the bytes of an HNLF file: the file is read first (with the format's ceilings),
/// and an unreadable file is a refusal.
pub fn check_bytes(source: &Netlist, bytes: &[u8]) -> Result<Checked, Refusal> {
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
    found: &[u32],
) -> Result<usize, Refusal> {
    let leaf = &elab.leaves[leaf_ix];
    let want: Vec<u32> = leaf
        .pins
        .iter()
        .map(|&(_, w)| num.wire_id(w).unwrap_or(u32::MAX))
        .collect();
    let bad: Vec<usize> = (0..want.len()).filter(|&i| found[i] != want[i]).collect();
    // Two pins that hold each other's ids: swapped.
    if let [a, b] = bad[..] {
        if found[a] == want[b] && found[b] == want[a] {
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
            found: num.describe(elab, found[i]),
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
