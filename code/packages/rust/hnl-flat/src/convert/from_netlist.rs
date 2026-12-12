//! # `from_netlist`: HNL (hierarchical, named) to HNLF (flat, numbered)
//!
//! This is spec 5.1, step for step. The same HNL netlist must always give
//! the same [`FlatNetlist`], on every machine, whatever order the JSON listed
//! its modules, instances and nets in, because **the identity of a design is
//! the hash of the HNLF file this function produces**. So every choice below
//! is made by *name* or by *position in a list that the algorithm itself
//! defines*, never by `HashMap` order, address, or input order.
//!
//! ```text
//!   Netlist --flatten--> one module of built-in cells --validate-->
//!       |
//!       |  2 ports      inputs / outputs in `ports` order, inout refused
//!       |  3 constants  CONST_0 / CONST_1 become ids 0 and 1
//!       |  4 flops      sorted by flattened instance name -> Q ids Q0..
//!       |  5 cells      Kahn order, smallest name first    -> Y ids C0..
//!       |  6 symbols    one per flop: its Q net name and bit
//!       v  7 8 9        names verbatim, v1 refusals, no optimisation
//!   FlatNetlist --validate_with(limits)--> returned
//! ```
//!
//! ## Why a rank, then a heap of ranks
//!
//! Step 5 says: among the cells whose inputs are all numbered, the one with
//! the bytewise-smallest name goes next. A min-heap keyed by the *name* would
//! compare long strings `O(C log C)` times. Instead the cells are sorted by
//! name once (the crate's own non-recursive merge sort), each cell gets its
//! **rank** (its position in that sorted list), and the heap holds ranks: an
//! integer compare per step. The order is identical, and the heap is
//! `O(C log C)` integer work.
//!
//! ```text
//!   names   : u2   u0   u1          sorted: u0 u1 u2     rank: u2=2 u0=0 u1=1
//!   u2 reads u1; u0 and u1 read flops/inputs
//!   ready   : {u0:0, u1:1}   pop 0 -> u0 gets C0
//!                            pop 1 -> u1 gets C0+1; u2 becomes ready
//!   ready   : {u2:2}         pop 2 -> u2 gets C0+2
//! ```
//!
//! ## Resource bounds (the audit table is in the README)
//!
//! `flatten()` runs first and bounds everything that follows: at most
//! `MAX_FLAT_CELLS` (100,000) instances and `MAX_FLAT_BITS` (1,000,000) net
//! bits, with the total bytes of names charged to `MAX_FLAT_BYTES`. Every
//! loop below is over those instances, their at most five connections each,
//! the declared port and net bits, or a count that the caller's [`Limits`]
//! bounds. Nothing here recurses (the sort and the heap are iterative), so
//! the stack use is constant.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use gate_netlist_format::{
    Direction, Instance, Module, NetSlice, Netlist, NetlistError, MAX_FLAT_BITS,
};

use super::{cell_pins, ConvertError, NameKind, NameProblem};
use crate::error::ErrorKind;
use crate::model::{check_name, is_state_independent};
use crate::sort::sorted_indices;
use crate::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, Limits, OutputPort, Symbol};

/// `from_netlist` with the hard ceilings of the format as the limits.
///
/// The result is a value any reader configured at `Limits::CEILING` accepts
/// after `write`. Use [`from_netlist_with`] to refuse more (for example a
/// consumer's default reader policy). The output never depends on the limits:
/// they can only turn an `Ok` into a `LimitExceeded`.
///
/// ```
/// use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};
///
/// // y = NOT a, in one module.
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
/// let flat = hnl_flat::from_netlist(&nl).unwrap();
/// assert_eq!(
///     hnl_flat::write(&flat).unwrap(),
///     b"hnlf 1 inv 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n"
/// );
/// ```
pub fn from_netlist(nl: &Netlist) -> Result<FlatNetlist, ConvertError> {
    from_netlist_with(nl, &Limits::CEILING)
}

/// `from_netlist`, refusing any result above `limits` (which must not exceed
/// the ceilings). `limits.max_bytes` is not consulted: the size of the file
/// is `write`'s business.
pub fn from_netlist_with(nl: &Netlist, limits: &Limits) -> Result<FlatNetlist, ConvertError> {
    limits.validate().map_err(ConvertError::Hnlf)?;

    // ---- step 1: validate the hierarchy, flatten, validate the result ----
    //
    // `flatten` quietly tolerates defects that the hierarchical `validate`
    // reports (a duplicate port name, an input left unconnected by its
    // parent, a child driving its own input): it resolves each by an accident
    // of its own algorithm. A design whose meaning depends on that accident
    // must not get an identity, so the hierarchy is validated first. Its cost
    // is bounded by `gate-netlist-format`'s own limits (MAX_MODULES, its size
    // checks run before the bit-level rules).
    let hier = nl.validate();
    if let Some(first) = hier.errors.first() {
        return Err(ConvertError::from_report(first));
    }
    check_declarations(nl)?;
    let flat = nl.flatten().map_err(from_flatten_error)?;
    let report = flat.validate();
    if let Some(first) = report.errors.first() {
        return Err(ConvertError::from_report(first));
    }
    let module = top_module(&flat)?;
    name_ok(NameKind::Top, &flat.top, limits)?;

    // ---- step 2: ports ----------------------------------------------------
    let ports = collect_ports(module, limits)?;
    let space = Space::new(module)?;

    // ---- classify every instance (steps 3, 4, 5, 8) ----------------------
    let classes = classify(module, limits)?;
    let f = classes.flops.len() as u64;
    let q0 = 2 + ports.ib;
    let c0 = q0 + f;

    // ---- who drives which net bit -----------------------------------------
    let mut drv: Vec<Option<Rd>> = vec![None; space.total];

    // Input bits get ids 2.. in port order, LSB first.
    let mut next_in = 2u32;
    for p in &ports.inputs {
        // `space` indexes ports first, so this finds the port itself.
        let base = space.base(&p.name);
        for b in 0..p.width as usize {
            drv[base + b] = Some(Rd::Id(next_in));
            next_in += 1;
        }
    }
    // Step 3: constants are not cells. Whatever reads their output reads
    // id 0 or id 1 instead. An unconnected constant is simply dropped.
    for &(inst, value) in &classes.consts {
        if let Some(node) = pin_node(&space, inst, "Y")? {
            drive(&mut drv, node, Rd::Id(u32::from(value)), inst)?;
        }
    }
    // Step 4: flops sorted by flattened instance name; flop k drives Q0 + k.
    let flops = sort_by_name(&classes.flops, |&(inst, _)| inst.name.as_bytes())?;
    let mut symbols: Vec<Symbol> = Vec::with_capacity(flops.len());
    for (k, &(inst, _)) in flops.iter().enumerate() {
        let q = u32::try_from(q0 + k as u64).unwrap_or(u32::MAX);
        let Some(slice) = inst.connections.get("Q") else {
            return Err(ConvertError::FlopWithoutQNet {
                instance: ConvertError::echo(&inst.name),
            });
        };
        let node = space.node(slice).ok_or_else(|| malformed(inst, "Q"))?;
        drive(&mut drv, node, Rd::Id(q), inst)?;
        // Step 6: one symbol per flop, the flattened name of its Q net and
        // the bit within that net. Checked before it is copied, so a
        // 10 KB net name costs a comparison, not an allocation.
        name_ok(NameKind::Symbol, &slice.net, limits)?;
        let bit = slice.bits[0];
        if u64::from(bit) >= limits.max_port_width {
            return Err(ConvertError::LimitExceeded {
                what: "symbol bit index",
                value: u64::from(bit),
                limit: limits.max_port_width,
            });
        }
        symbols.push(Symbol {
            id: q,
            name: slice.net.clone(),
            bit,
        });
    }
    // Step 5, first half: combinational cells, in input order for now.
    let mut pcells: Vec<PCell> = Vec::with_capacity(classes.cells.len());
    for (j, &(inst, kind)) in classes.cells.iter().enumerate() {
        if let Some(node) = pin_node(&space, inst, "Y")? {
            drive(&mut drv, node, Rd::Cell(j as u32), inst)?;
        }
        pcells.push(PCell {
            inst,
            kind,
            ins: [Rd::Id(0); 4],
        });
    }
    // Reads. A cell input is the id of the driver, or (for a cell) a pending
    // dependency that Kahn's algorithm resolves below.
    let pins = Pins {
        space: &space,
        drv: &drv,
    };
    for pc in &mut pcells {
        for (slot, pin) in pc.ins.iter_mut().zip(cell_pins(pc.kind)) {
            *slot = pins.rd(pc.inst, pin)?;
        }
    }

    // ---- step 5: Kahn's algorithm, smallest name first --------------------
    let by_rank = sort_indices_by_name(&pcells, |pc| pc.inst.name.as_bytes())?;
    let pos = kahn(&pcells, &by_rank)?;

    // From here every id is known: cell j has id c0 + pos[j].
    let id_of = |rd: Rd| -> u32 {
        match rd {
            Rd::Id(x) => x,
            Rd::Cell(j) => u32::try_from(c0 + u64::from(pos[j as usize])).unwrap_or(u32::MAX),
        }
    };

    // ---- build the value ---------------------------------------------------
    let mut cells: Vec<Cell> = Vec::with_capacity(pcells.len());
    for &j in &by_pos(&pos) {
        let pc = &pcells[j as usize];
        let n = pc.kind.arity();
        cells.push(Cell {
            kind: pc.kind,
            ins: pc.ins[..n].iter().map(|&rd| id_of(rd)).collect(),
        });
    }

    let mut flat_flops: Vec<Flop> = Vec::with_capacity(flops.len());
    for &(inst, kind) in &flops {
        let opt = |pin: &str, wanted: bool| -> Result<Option<u32>, ConvertError> {
            if wanted {
                Ok(Some(id_of(pins.rd(inst, pin)?)))
            } else {
                Ok(None)
            }
        };
        flat_flops.push(Flop {
            kind,
            d: id_of(pins.rd(inst, "D")?),
            clk: id_of(pins.rd(inst, "CLK")?),
            r: opt("R", kind.has_r())?,
            s: opt("S", kind.has_s())?,
        });
    }

    let mut outputs: Vec<OutputPort> = Vec::with_capacity(ports.outs.len());
    for p in &ports.outs {
        let base = space.base(&p.name);
        let mut bits = Vec::with_capacity(p.width as usize);
        for b in 0..p.width {
            match drv[base + b as usize] {
                Some(rd) => bits.push(id_of(rd)),
                None => {
                    return Err(ConvertError::UndrivenOutput {
                        port: ConvertError::echo(&p.name),
                        bit: b,
                    })
                }
            }
        }
        outputs.push(OutputPort {
            name: p.name.clone(),
            bits,
        });
    }

    // ---- step 8: the single clock, the clock is not data, R/S ------------
    check_clock_and_resets(
        &flops,
        &flat_flops,
        &pcells,
        &by_pos(&pos),
        &cells,
        q0 as u32,
        c0 as u32,
    )?;

    let out = FlatNetlist {
        top: flat.top.clone(),
        inputs: ports.inputs,
        outputs,
        flops: flat_flops,
        cells,
        symbols,
    };
    // The backstop: whatever was built must pass the crate's own validator,
    // so `write` cannot refuse it and `read` accepts what `write` emits.
    out.validate_with(limits).map_err(ConvertError::Hnlf)?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// Step 1 helpers
// ---------------------------------------------------------------------------

/// A `gate-netlist-format` refusal, as a [`ConvertError`]. Its `Display` is
/// already sanitised and capped at 1,024 characters.
fn from_flatten_error(e: NetlistError) -> ConvertError {
    match e {
        NetlistError::LimitExceeded(_) => ConvertError::FlattenLimit(e.to_string()),
        other => ConvertError::Flatten(other.to_string()),
    }
}

/// What `validate` does not look at and `flatten` erases: an `inout` port or a
/// repeated port or net name in any module reachable from the top. Iterative
/// (an explicit stack), each module visited once, each instance looked at once
/// per module: `O(total declarations + instances)`, which `validate` has just
/// bounded by `MAX_MODULES` and its size limits.
fn check_declarations(nl: &Netlist) -> Result<(), ConvertError> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut stack: Vec<&str> = vec![nl.top.as_str()];
    while let Some(name) = stack.pop() {
        if !seen.insert(name) {
            continue;
        }
        let Some(m) = nl.modules.get(name) else {
            continue; // a built-in cell, or a module `flatten` will name
        };
        let mut names: HashSet<&str> = HashSet::with_capacity(m.ports.len() + m.nets.len());
        for p in &m.ports {
            if p.direction == Direction::Inout {
                return Err(ConvertError::InoutPort {
                    port: ConvertError::echo(&p.name),
                });
            }
        }
        for n in m
            .ports
            .iter()
            .map(|p| p.name.as_str())
            .chain(m.nets.iter().map(|n| n.name.as_str()))
        {
            if !names.insert(n) {
                return Err(ConvertError::DuplicateDeclaration {
                    module: ConvertError::echo(name),
                    name: ConvertError::echo(n),
                });
            }
        }
        for i in &m.instances {
            if nl.modules.contains_key(i.cell_type.as_str()) {
                stack.push(i.cell_type.as_str());
            }
        }
    }
    Ok(())
}

/// The one module `flatten` leaves. (Its absence is an internal
/// inconsistency; reported, not unwrapped.)
fn top_module(flat: &Netlist) -> Result<&Module, ConvertError> {
    flat.modules.get(&flat.top).ok_or_else(|| {
        ConvertError::Malformed("the flattened netlist has no top module".to_string())
    })
}

/// Step 7: a name is verbatim or it is an error.
fn name_ok(kind: NameKind, name: &str, limits: &Limits) -> Result<(), ConvertError> {
    check_name(name.as_bytes(), limits.max_name_len).map_err(|k| ConvertError::BadName {
        kind,
        problem: if k == ErrorKind::NameTooLong {
            NameProblem::TooLong
        } else {
            NameProblem::Grammar
        },
        name: ConvertError::echo(name),
    })
}

fn within(what: &'static str, value: u64, limit: u64) -> Result<(), ConvertError> {
    if value > limit {
        Err(ConvertError::LimitExceeded { what, value, limit })
    } else {
        Ok(())
    }
}

/// A consistency failure on a netlist that `validate` accepted (unreachable
/// by design; reported instead of panicking).
fn malformed(inst: &Instance, pin: &str) -> ConvertError {
    ConvertError::Malformed(format!(
        "pin {pin} of `{}` is not exactly one bit of a declared net",
        ConvertError::echo(&inst.name)
    ))
}

// ---------------------------------------------------------------------------
// Step 2: ports
// ---------------------------------------------------------------------------

struct Ports<'a> {
    /// The value's input ports, in order.
    inputs: Vec<InputPort>,
    /// The module's output ports, in order (ids are filled in later).
    outs: Vec<&'a gate_netlist_format::Port>,
    /// `IB`.
    ib: u64,
}

/// Inputs in the order of the top module's `ports` list, skipping outputs;
/// outputs likewise. Every count is compared with its limit *before* the
/// vectors are built, so the allocation is bounded by a number the caller
/// chose.
fn collect_ports<'a>(module: &'a Module, limits: &Limits) -> Result<Ports<'a>, ConvertError> {
    let (mut pi, mut po, mut ib, mut ob) = (0u64, 0u64, 0u64, 0u64);
    for p in &module.ports {
        let w = u64::from(p.width);
        match p.direction {
            Direction::Input => {
                pi += 1;
                ib += w;
            }
            Direction::Output => {
                po += 1;
                ob += w;
            }
            Direction::Inout => {
                return Err(ConvertError::InoutPort {
                    port: ConvertError::echo(&p.name),
                })
            }
        }
        within("port width", w, limits.max_port_width)?;
    }
    within("input ports", pi, limits.max_ports)?;
    within("output ports", po, limits.max_ports)?;
    within("input bits", ib, limits.max_bits)?;
    within("output bits", ob, limits.max_bits)?;

    let mut inputs = Vec::with_capacity(pi as usize);
    let mut outs = Vec::with_capacity(po as usize);
    for p in &module.ports {
        if p.direction == Direction::Input {
            name_ok(NameKind::InputPort, &p.name, limits)?;
            inputs.push(InputPort {
                name: p.name.clone(),
                width: p.width,
            });
        } else {
            name_ok(NameKind::OutputPort, &p.name, limits)?;
            outs.push(p);
        }
    }
    Ok(Ports { inputs, outs, ib })
}

// ---------------------------------------------------------------------------
// Net bits
// ---------------------------------------------------------------------------

/// One node per net bit of the flat module, numbered port by port and then
/// net by net. On a repeated name the **first** declaration wins, exactly as
/// in `gate-netlist-format`'s own analysis, so a net that shadows a port
/// resolves to the port here too.
///
/// Memory: one map entry per port or net (at most 65,536 + 65,536 ports at
/// the ceilings plus the at most 1,000,000 flat nets of `MAX_FLAT_BITS`) and
/// one node per bit. The map is only ever *looked up*, never iterated, so its
/// random hash seed cannot reach the output.
struct Space<'a> {
    index: HashMap<&'a str, (usize, u32)>,
    total: usize,
}

impl<'a> Space<'a> {
    fn new(module: &'a Module) -> Result<Self, ConvertError> {
        let mut index: HashMap<&str, (usize, u32)> =
            HashMap::with_capacity(module.ports.len() + module.nets.len());
        let mut total = 0u64;
        let decls = module
            .ports
            .iter()
            .map(|p| (p.name.as_str(), p.width))
            .chain(module.nets.iter().map(|n| (n.name.as_str(), n.width)));
        for (name, width) in decls {
            // Declared once: `check_declarations` refused repeats before
            // `flatten`, and `flatten` only makes names more distinct, so
            // this is defence in depth, not a path the public API reaches.
            if index.insert(name, (total as usize, width)).is_some() {
                return Err(ConvertError::DuplicateDeclaration {
                    module: ConvertError::echo(&module.name),
                    name: ConvertError::echo(name),
                });
            }
            total += u64::from(width);
            // Declared bits are limited by `flatten` already; this keeps the
            // table bounded even if that ever changes.
            within("net bits", total, 2 * MAX_FLAT_BITS)?;
        }
        Ok(Space {
            index,
            total: total as usize,
        })
    }

    /// First node of port or net `name` (which exists: it was declared).
    fn base(&self, name: &str) -> usize {
        self.index.get(name).map_or(0, |&(b, _)| b)
    }

    /// The node of a one-bit connection, or `None` when the slice is not
    /// exactly one in-range bit of a declared net.
    fn node(&self, s: &NetSlice) -> Option<usize> {
        let &(base, width) = self.index.get(s.net.as_str())?;
        match s.bits.as_slice() {
            [b] if *b < width => Some(base + *b as usize),
            _ => None,
        }
    }
}

/// The node on `pin` of `inst`: `Ok(None)` when the pin is not connected.
fn pin_node(space: &Space, inst: &Instance, pin: &str) -> Result<Option<usize>, ConvertError> {
    match inst.connections.get(pin) {
        None => Ok(None),
        Some(s) => space.node(s).map(Some).ok_or_else(|| malformed(inst, pin)),
    }
}

/// What drives a net bit, in terms of the final numbering: a fixed id (a
/// constant, an input bit, a flop's Q), or comb cell `j`, whose id is only
/// known once the cells are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rd {
    Id(u32),
    Cell(u32),
}

/// Record the driver of `node`. A second driver is already an R8 error from
/// `validate`; this stays as a check, not an assumption.
fn drive(drv: &mut [Option<Rd>], node: usize, d: Rd, inst: &Instance) -> Result<(), ConvertError> {
    if drv[node].is_some() {
        return Err(ConvertError::MultipleDrivers(format!(
            "instance `{}` drives a net bit that already has a driver",
            ConvertError::echo(&inst.name)
        )));
    }
    drv[node] = Some(d);
    Ok(())
}

/// Read access to the driver table.
struct Pins<'a, 'b> {
    space: &'b Space<'a>,
    drv: &'b [Option<Rd>],
}

impl Pins<'_, '_> {
    /// What input pin `pin` of `inst` reads.
    fn rd(&self, inst: &Instance, pin: &str) -> Result<Rd, ConvertError> {
        // `validate` (R3) already refused an unconnected input pin, so
        // `None` here would be an internal inconsistency.
        let node = pin_node(self.space, inst, pin)?.ok_or_else(|| malformed(inst, pin))?;
        self.drv[node].ok_or_else(|| {
            ConvertError::UndrivenRead(format!(
                "pin {pin} of `{}` reads a net bit nothing drives",
                ConvertError::echo(&inst.name)
            ))
        })
    }
}

// ---------------------------------------------------------------------------
// Classifying instances (steps 3, 4, 5 and the refusals of step 8)
// ---------------------------------------------------------------------------

struct Classes<'a> {
    flops: Vec<(&'a Instance, FlopKind)>,
    cells: Vec<(&'a Instance, CellKind)>,
    consts: Vec<(&'a Instance, bool)>,
}

/// One pass over the flat module's instances. After `flatten` every instance
/// is a built-in cell, so this is a closed table: a flop, a combinational
/// cell, a constant, or a refusal. At most `MAX_FLAT_CELLS` instances.
fn classify<'a>(module: &'a Module, limits: &Limits) -> Result<Classes<'a>, ConvertError> {
    let mut cl = Classes {
        flops: Vec::new(),
        cells: Vec::new(),
        consts: Vec::new(),
    };
    for inst in &module.instances {
        let t = inst.cell_type.as_bytes();
        if let Some(k) = FlopKind::from_name(t) {
            cl.flops.push((inst, k));
        } else if let Some(k) = CellKind::from_name(t) {
            cl.cells.push((inst, k));
        } else {
            match inst.cell_type.as_str() {
                "CONST_0" => cl.consts.push((inst, false)),
                "CONST_1" => cl.consts.push((inst, true)),
                "DLATCH" => {
                    return Err(ConvertError::Latch {
                        instance: ConvertError::echo(&inst.name),
                    })
                }
                "TBUF" => {
                    return Err(ConvertError::Tristate {
                        instance: ConvertError::echo(&inst.name),
                    })
                }
                other => {
                    return Err(ConvertError::UnsupportedCell {
                        instance: ConvertError::echo(&inst.name),
                        cell_type: ConvertError::echo(other),
                    })
                }
            }
        }
    }
    within("flops", cl.flops.len() as u64, limits.max_flops)?;
    within("cells", cl.cells.len() as u64, limits.max_cells)?;
    // One symbol per flop (spec 1.7).
    within("symbols", cl.flops.len() as u64, limits.max_symbols)?;
    Ok(cl)
}

// ---------------------------------------------------------------------------
// Ordering by name
// ---------------------------------------------------------------------------

/// Rank the items by bytewise name: `result[r]` is the index of the item with
/// rank `r`. Two equal names are an error (the order would not be total, so
/// the output would depend on the order of the input).
fn sort_indices_by_name<T>(
    items: &[T],
    name: impl Fn(&T) -> &[u8],
) -> Result<Vec<u32>, ConvertError> {
    let order = sorted_indices(items.len(), |a, b| {
        name(&items[a as usize]).cmp(name(&items[b as usize]))
    });
    for w in order.windows(2) {
        let (a, b) = (name(&items[w[0] as usize]), name(&items[w[1] as usize]));
        if a == b {
            return Err(ConvertError::DuplicateInstanceName { name: escape(a) });
        }
    }
    Ok(order)
}

fn escape(bytes: &[u8]) -> String {
    crate::escape_token(bytes)
}

/// The items themselves in name order.
fn sort_by_name<T: Copy>(items: &[T], name: impl Fn(&T) -> &[u8]) -> Result<Vec<T>, ConvertError> {
    Ok(sort_indices_by_name(items, name)?
        .iter()
        .map(|&i| items[i as usize])
        .collect())
}

// ---------------------------------------------------------------------------
// Step 5: Kahn's algorithm
// ---------------------------------------------------------------------------

/// A combinational cell with its inputs as drivers.
struct PCell<'a> {
    inst: &'a Instance,
    kind: CellKind,
    /// The first `kind.arity()` entries are meaningful.
    ins: [Rd; 4],
}

/// Order the cells: repeatedly take, among the cells whose inputs are all
/// numbered, the one with the smallest name. Returns `pos`, where `pos[j]` is
/// the place of cell `j` in the output (so its id is `C0 + pos[j]`).
///
/// ```text
///   indegree[j] = number of j's inputs that are other cells
///   consumers   = for each cell, the cells that read it (compressed rows)
///   ready heap  = ranks of cells with indegree 0       (BinaryHeap<Reverse>)
///   pop smallest rank -> emit -> for each consumer: indegree -= 1, push at 0
/// ```
///
/// Each cell is pushed and popped once and each input edge (at most four per
/// cell) is visited once: `O(C log C)`. If the heap runs dry before every
/// cell was emitted, the rest are on a cycle. (`validate` rule R10 refuses
/// loops first; this is the independent check that does not trust it.)
fn kahn(pcells: &[PCell], by_rank: &[u32]) -> Result<Vec<u32>, ConvertError> {
    let c = pcells.len();
    let mut rank = vec![0u32; c];
    for (r, &j) in by_rank.iter().enumerate() {
        rank[j as usize] = r as u32;
    }
    let mut start = vec![0u32; c + 1];
    for pc in pcells {
        for rd in &pc.ins[..pc.kind.arity()] {
            if let Rd::Cell(i) = rd {
                start[*i as usize + 1] += 1;
            }
        }
    }
    for i in 0..c {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut consumers = vec![0u32; start[c] as usize];
    let mut indeg = vec![0u32; c];
    for (j, pc) in pcells.iter().enumerate() {
        for rd in &pc.ins[..pc.kind.arity()] {
            if let Rd::Cell(i) = rd {
                consumers[fill[*i as usize] as usize] = j as u32;
                fill[*i as usize] += 1;
                indeg[j] += 1;
            }
        }
    }
    let mut ready: BinaryHeap<Reverse<u32>> = BinaryHeap::new();
    for j in 0..c {
        if indeg[j] == 0 {
            ready.push(Reverse(rank[j]));
        }
    }
    let mut pos = vec![u32::MAX; c];
    let mut emitted = 0u32;
    while let Some(Reverse(r)) = ready.pop() {
        let j = by_rank[r as usize] as usize;
        pos[j] = emitted;
        emitted += 1;
        for &k in &consumers[start[j] as usize..start[j + 1] as usize] {
            indeg[k as usize] -= 1;
            if indeg[k as usize] == 0 {
                ready.push(Reverse(rank[k as usize]));
            }
        }
    }
    if (emitted as usize) < c {
        // The smallest-named cell that was never emitted is on or behind a
        // cycle; naming it is deterministic.
        let stuck = by_rank
            .iter()
            .find(|&&j| pos[j as usize] == u32::MAX)
            .map_or("?".to_string(), |&j| {
                ConvertError::echo(&pcells[j as usize].inst.name)
            });
        return Err(ConvertError::CombinationalLoop(format!(
            "cell `{stuck}` is part of, or reads, a combinational loop"
        )));
    }
    Ok(pos)
}

/// The inverse permutation of `pos`: `result[p]` is the cell placed at `p`.
fn by_pos(pos: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; pos.len()];
    for (j, &p) in pos.iter().enumerate() {
        out[p as usize] = j as u32;
    }
    out
}

// ---------------------------------------------------------------------------
// Step 8: the clock and the resets
// ---------------------------------------------------------------------------

/// The refusals that need the final ids: one clock, a top input; the clock
/// is not data; `R` and `S` are state-independent (spec 1.3, 1.4).
///
/// Order of the checks (so that the error for a design with several defects
/// is the same every time): every flop's clock, in flop order; then the clock
/// as data in the flops (`D`, `R`, `S`) and the cells; then `R` and `S`
/// independence.
///
/// An output port bit cannot read the clock: in HNL a port net is driven by
/// an instance, so an output reads a cell, a flop or a constant, and a cell
/// that reads the clock is already refused above. (The final
/// `validate_with` would still refuse such a value.)
fn check_clock_and_resets(
    flops: &[(&Instance, FlopKind)],
    flat_flops: &[Flop],
    pcells: &[PCell],
    order: &[u32],
    cells: &[Cell],
    q0: u32,
    c0: u32,
) -> Result<(), ConvertError> {
    // The clock id is the first flop's CLK; each CLK must be an input bit.
    let mut clock: Option<u32> = None;
    for (&(inst, _), fl) in flops.iter().zip(flat_flops) {
        if fl.clk < 2 || fl.clk >= q0 {
            return Err(ConvertError::ClockNotTopInput {
                instance: ConvertError::echo(&inst.name),
            });
        }
        match clock {
            None => clock = Some(fl.clk),
            Some(c) if c != fl.clk => {
                return Err(ConvertError::MultipleClocks {
                    instance: ConvertError::echo(&inst.name),
                })
            }
            Some(_) => {}
        }
    }
    if let Some(clk) = clock {
        let data = |instance: &str, pin: &str| ConvertError::ClockUsedAsData {
            instance: ConvertError::echo(instance),
            pin: pin.to_string(),
        };
        for (&(inst, _), fl) in flops.iter().zip(flat_flops) {
            for (pin, id) in [("D", Some(fl.d)), ("R", fl.r), ("S", fl.s)] {
                if id == Some(clk) {
                    return Err(data(&inst.name, pin));
                }
            }
        }
        for (cell, &j) in cells.iter().zip(order) {
            let pc = &pcells[j as usize];
            for (pin, &id) in cell_pins(pc.kind).iter().zip(&cell.ins) {
                if id == clk {
                    return Err(data(&pc.inst.name, pin));
                }
            }
        }
    }
    // State independence, one bit per cell id, in id order.
    let mut indep: Vec<bool> = Vec::with_capacity(cells.len());
    for cell in cells {
        let all = cell
            .ins
            .iter()
            .all(|&id| is_state_independent(id, q0, c0, clock, &indep));
        indep.push(all);
    }
    for (&(inst, _), fl) in flops.iter().zip(flat_flops) {
        for (pin, id) in [("R", fl.r), ("S", fl.s)] {
            if let Some(id) = id {
                if !is_state_independent(id, q0, c0, clock, &indep) {
                    return Err(ConvertError::ResetNotStateIndependent {
                        instance: ConvertError::echo(&inst.name),
                        pin: pin.to_string(),
                    });
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Unit tests of the branches `flatten` and `validate` make unreachable through
// the public API. The conversion does not trust them (spec 5.1 step 1 says
// "flatten and validate"; it never says "and therefore nothing below can go
// wrong"), so each defensive refusal is exercised directly.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use gate_netlist_format::{Net, Port};

    fn inst(name: &str, ty: &str, pins: &[(&str, &str, u32)]) -> Instance {
        let mut i = Instance::new(name, ty);
        for &(p, n, b) in pins {
            i = i.connect(p, NetSlice::single(n, b));
        }
        i
    }

    fn module_with_nets(names: &[&str]) -> Module {
        let mut m = Module::new("m");
        m.ports = vec![Port::new("a", Direction::Input, 2)];
        m.nets = names.iter().map(|n| Net::new(*n, 1)).collect();
        m
    }

    #[test]
    fn a_missing_top_module_is_reported_not_unwrapped() {
        let nl = Netlist::new("nowhere");
        assert!(matches!(top_module(&nl), Err(ConvertError::Malformed(_))));
    }

    #[test]
    fn a_slice_must_be_exactly_one_in_range_bit_of_a_declared_net() {
        let m = module_with_nets(&["n"]);
        let space = Space::new(&m).unwrap();
        assert_eq!(space.node(&NetSlice::single("a", 1)), Some(1));
        assert_eq!(space.node(&NetSlice::single("n", 0)), Some(2));
        // out of range, unknown net, two bits, no bits
        assert_eq!(space.node(&NetSlice::single("a", 2)), None);
        assert_eq!(space.node(&NetSlice::single("zzz", 0)), None);
        let two = NetSlice {
            net: "a".into(),
            bits: vec![0, 1],
        };
        assert_eq!(space.node(&two), None);
        let none = NetSlice {
            net: "a".into(),
            bits: vec![],
        };
        assert_eq!(space.node(&none), None);
        // ... and `pin_node` turns that into Malformed, not a panic
        let i = inst("g", "NOT", &[("A", "a", 7)]);
        assert!(matches!(
            pin_node(&space, &i, "A"),
            Err(ConvertError::Malformed(_))
        ));
        assert_eq!(pin_node(&space, &i, "Y").unwrap(), None);
    }

    #[test]
    fn a_net_that_shadows_a_port_is_refused_by_the_table() {
        // Port `a` (2 bits), then net `a` again.
        let m = module_with_nets(&["a", "n"]);
        assert!(matches!(
            Space::new(&m),
            Err(ConvertError::DuplicateDeclaration { name, .. }) if name == "a"
        ));
        let m = module_with_nets(&["n"]);
        let space = Space::new(&m).unwrap();
        assert_eq!(space.total, 3);
        assert_eq!(space.base("n"), 2);
        assert_eq!(space.base("undeclared"), 0);
    }

    #[test]
    fn a_second_driver_is_refused_even_though_validate_refuses_it_first() {
        let i = inst("g", "NOT", &[]);
        let mut drv = vec![None; 2];
        drive(&mut drv, 1, Rd::Id(5), &i).unwrap();
        assert!(matches!(
            drive(&mut drv, 1, Rd::Cell(0), &i),
            Err(ConvertError::MultipleDrivers(m)) if m.contains("`g`")
        ));
        assert_eq!(drv[1], Some(Rd::Id(5)), "the first driver stays");
    }

    #[test]
    fn a_read_of_an_undriven_or_unconnected_pin_is_refused() {
        let m = module_with_nets(&["n"]);
        let space = Space::new(&m).unwrap();
        let drv = vec![None; space.total];
        let pins = Pins {
            space: &space,
            drv: &drv,
        };
        let reads_n = inst("g", "NOT", &[("A", "n", 0)]);
        assert!(matches!(
            pins.rd(&reads_n, "A"),
            Err(ConvertError::UndrivenRead(_))
        ));
        // pin not connected at all
        assert!(matches!(
            pins.rd(&reads_n, "B"),
            Err(ConvertError::Malformed(_))
        ));
    }

    #[test]
    fn an_instance_of_an_unknown_type_is_refused_by_classify() {
        let mut m = Module::new("m");
        m.instances = vec![inst("x", "FROBNICATE", &[])];
        assert!(matches!(
            classify(&m, &Limits::CEILING),
            Err(ConvertError::UnsupportedCell { cell_type, .. }) if cell_type == "FROBNICATE"
        ));
        m.instances = vec![inst("x", "DLATCH", &[])];
        assert!(matches!(
            classify(&m, &Limits::CEILING),
            Err(ConvertError::Latch { .. })
        ));
    }

    #[test]
    fn kahn_finds_a_cycle_on_its_own_and_names_the_smallest_stuck_cell() {
        // b reads c, c reads b: a cycle. a reads an input and is fine.
        let (a, b, c) = (
            inst("a", "NOT", &[]),
            inst("b", "BUF", &[]),
            inst("c", "BUF", &[]),
        );
        fn cell(i: &Instance, rd: Rd) -> PCell<'_> {
            PCell {
                inst: i,
                kind: CellKind::Buf,
                ins: [rd, Rd::Id(0), Rd::Id(0), Rd::Id(0)],
            }
        }
        let pcells = vec![
            cell(&a, Rd::Id(2)),
            cell(&b, Rd::Cell(2)),
            cell(&c, Rd::Cell(1)),
        ];
        let by_rank = vec![0u32, 1, 2];
        match kahn(&pcells, &by_rank) {
            Err(ConvertError::CombinationalLoop(m)) => assert!(m.contains("`b`"), "{m}"),
            other => panic!("{other:?}"),
        }
        // without the back edge it is a chain and gets an order
        let pcells = vec![
            cell(&a, Rd::Id(2)),
            cell(&b, Rd::Cell(0)),
            cell(&c, Rd::Cell(1)),
        ];
        assert_eq!(kahn(&pcells, &by_rank).unwrap(), vec![0, 1, 2]);
    }

    #[test]
    fn the_inverse_permutation_inverts() {
        assert_eq!(by_pos(&[2, 0, 1]), vec![1, 2, 0]);
    }
}
