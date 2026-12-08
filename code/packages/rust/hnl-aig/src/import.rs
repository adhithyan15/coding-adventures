//! # `import`: HNLF value in, cut AIG out
//!
//! The entry points are [`import`] and [`import_with`]. The algorithm has two
//! halves, and the split is the whole safety story:
//!
//! ```text
//!   FlatNetlist (hostile)
//!        |
//!        |  CHECK  no AIG yet, nothing allocated that scales with a lie
//!        |    1  counts and port shapes   against ImportLimits
//!        |    2  flops: kind/pins, ids in range, one clock, clock not data
//!        |    3  outputs: ids in range, clock not data
//!        |    4  cells: arity, read only smaller ids, clock not data,
//!        |              and the state-independence flag of each cell
//!        |    5  R and S cones state-independent
//!        |    (symbols are not read here: see symbols.rs, StateSymbols)
//!        v
//!   BUILD  every precondition holds; only the AND budget can still refuse
//!        |    inputs i, state inputs s
//!        |    pass A: state-independent cells      (R and S cones live here)
//!        |    flops:  q_eff from R, S, Q
//!        |    pass B: the remaining cells          (they may read q_eff)
//!        |    outputs o, next state d
//!        v
//!   CutAig
//! ```
//!
//! The importer does **not** call `FlatNetlist::validate` and does not assume
//! the value came from the reader: every check of spec 3.1 marked "itself" is
//! repeated here, on the value, in code of this crate.
//!
//! ## Why two passes over the cells
//!
//! A cell may read a flop id, and a flop id means `q_eff`, which needs the
//! flop's `R` and `S` edges. Those are state-independent cones, but they may
//! sit at *any* cell id, including one after a cell that reads the flop:
//!
//! ```text
//!   id order:   Q0 (flop)   y5 = XOR2(Q0, a)   y6 = NOT(rst)   <- flop's R = y6
//!                            ^ needs q_eff       ^ needs to exist first
//! ```
//!
//! So pass A builds every state-independent cell (they read only constants,
//! inputs and each other), the flops get their `q_eff`, and pass B builds the
//! rest in id order. Both passes go in increasing id order, so every cell
//! finds its inputs already built.
//!
//! ## Bounds (the audit; the README repeats it with line-level detail)
//!
//! Let `P` = ports, `IB`/`OB` = input/output bits, `F` = flops, `C` = cells,
//! `N` = symbols, all checked against [`ImportLimits`] before use, and
//! `T = 2 + IB + F + C` (below 2^23 at the ceilings).
//!
//! | what | bound |
//! |---|---|
//! | every `for` loop | `P`, `IB`, `OB`, `F`, `C` (each cell has at most 4 pins), `N`: all limited |
//! | `ids`, `indep`, `i`, `s`, `o`, `d`, `flops` vectors | `T`, `C`, `IB`, `F`, `OB`, `F`: allocated after the counts passed |
//! | AIG nodes | `1 + IB + F + max_ands + 6` (budget checked per cell and flop) |
//! | `Aig::and` calls | at most 6 per cell, 4 per flop |
//! | name index | `P_in + P_out` `u32` indices, sorted by borrowed name, no copy |
//! | names | each port name copied once into its `Port`, at most `max_name_len` bytes (checked first) |
//! | recursion | none |
//! | hash-map iteration | none (`BTreeMap` only, and it is never iterated into output) |

use crate::cells::{controlled, lower};
use crate::cut::{CutAig, FlopCut, Port};
use crate::error::{ClockSite, ControlPin, ImportError};
use crate::limits::ImportLimits;
use crate::symbols::legal_name;
use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::BitVec;
use hnl_flat::{escape_token, FlatNetlist};

/// Import with the default limits ([`ImportLimits::default`]).
pub fn import(net: &FlatNetlist) -> Result<CutAig, ImportError> {
    import_with(net, &ImportLimits::default())
}

/// Import `net` as a cut AIG, or refuse it with the first violation found.
///
/// Deterministic: the same value gives the same AIG (same nodes in the same
/// order), the same edges and the same port maps on every run and machine.
pub fn import_with(net: &FlatNetlist, limits: &ImportLimits) -> Result<CutAig, ImportError> {
    limits.validate()?;
    let shape = check_shape(net, limits)?;
    check_flops(net, &shape)?;
    check_outputs(net, &shape)?;
    let indep = check_cells(net, &shape)?;
    check_controls(net, &shape, &indep)?;
    build(net, limits, &shape, &indep)
}

/// The facts every later step uses, derived once from counts that have
/// already passed the limits.
struct Shape {
    /// First flop id (`2 + IB`).
    q0: u32,
    /// First cell id (`Q0 + F`).
    c0: u32,
    /// Number of ids (`C0 + C`).
    t: u32,
    /// The clock id (the `CLK` of flop 0), `None` when `F = 0`.
    clock: Option<u32>,
    /// Combined port indices (inputs, then outputs) sorted by name.
    port_order: Vec<u32>,
}

fn too_large(what: &'static str, got: u64, max: u64) -> ImportError {
    ImportError::TooLarge { what, got, max }
}

fn echo(name: &str) -> String {
    escape_token(name.as_bytes())
}

/// Step 1: counts, widths, name lengths, name uniqueness. Allocates only the
/// sorted index of port names, at most `2 * max_ports` `u32`s because the port
/// counts are checked first. The symbol *count* is limited here too, but
/// symbols themselves are not read by `import`.
fn check_shape(net: &FlatNetlist, lim: &ImportLimits) -> Result<Shape, ImportError> {
    // The design name: bounded length first, then one scan of the grammar.
    if net.top.len() as u64 > lim.max_name_len {
        return Err(too_large(
            "top name length",
            net.top.len() as u64,
            lim.max_name_len,
        ));
    }
    if !legal_name(net.top.as_bytes()) {
        return Err(ImportError::BadTopName);
    }
    let (pi, po) = (net.inputs.len() as u64, net.outputs.len() as u64);
    if pi > lim.max_ports {
        return Err(too_large("input ports", pi, lim.max_ports));
    }
    if po > lim.max_ports {
        return Err(too_large("output ports", po, lim.max_ports));
    }
    // Both loops below run at most `max_ports` times, and each width is
    // checked before it is added, so the sums stay below 65,536 * 65,536.
    let mut ib = 0u64;
    for p in &net.inputs {
        if p.width == 0 {
            return Err(ImportError::PortWidthZero {
                port: echo(&p.name),
            });
        }
        if u64::from(p.width) > lim.max_port_width {
            return Err(too_large(
                "input port width",
                u64::from(p.width),
                lim.max_port_width,
            ));
        }
        if p.name.len() as u64 > lim.max_name_len {
            return Err(too_large(
                "port name length",
                p.name.len() as u64,
                lim.max_name_len,
            ));
        }
        if !legal_name(p.name.as_bytes()) {
            return Err(ImportError::BadPortName {
                port: echo(&p.name),
            });
        }
        ib += u64::from(p.width);
    }
    if ib > lim.max_bits {
        return Err(too_large("input bits", ib, lim.max_bits));
    }
    let mut ob = 0u64;
    for p in &net.outputs {
        if p.bits.is_empty() {
            return Err(ImportError::PortWidthZero {
                port: echo(&p.name),
            });
        }
        if p.bits.len() as u64 > lim.max_port_width {
            return Err(too_large(
                "output port width",
                p.bits.len() as u64,
                lim.max_port_width,
            ));
        }
        if p.name.len() as u64 > lim.max_name_len {
            return Err(too_large(
                "port name length",
                p.name.len() as u64,
                lim.max_name_len,
            ));
        }
        if !legal_name(p.name.as_bytes()) {
            return Err(ImportError::BadPortName {
                port: echo(&p.name),
            });
        }
        ob += p.bits.len() as u64;
    }
    if ob > lim.max_bits {
        return Err(too_large("output bits", ob, lim.max_bits));
    }
    let (f, c, n) = (
        net.flops.len() as u64,
        net.cells.len() as u64,
        net.symbols.len() as u64,
    );
    if f > lim.max_flops {
        return Err(too_large("flops", f, lim.max_flops));
    }
    if c > lim.max_cells {
        return Err(too_large("cells", c, lim.max_cells));
    }
    if n > lim.max_symbols {
        return Err(too_large("symbols", n, lim.max_symbols));
    }
    // Every count is within a ceiling, so T < 2^23 and these casts are exact.
    let q0 = 2 + ib;
    let c0 = q0 + f;
    let t = c0 + c;

    // Port names share one namespace across inputs and outputs (HNLF 1.6).
    // Sort the combined port indices by the *borrowed* names (no copy) and
    // look for equal neighbours. At most 2 * max_ports indices of 4 bytes.
    let pin = net.inputs.len();
    let name_at = |k: u32| -> &str {
        let k = k as usize;
        if k < pin {
            &net.inputs[k].name
        } else {
            &net.outputs[k - pin].name
        }
    };
    let mut port_order: Vec<u32> = (0..(pin + net.outputs.len()) as u32).collect();
    port_order.sort_by(|&a, &b| name_at(a).cmp(name_at(b)));
    if let Some(w) = port_order
        .windows(2)
        .find(|w| name_at(w[0]) == name_at(w[1]))
    {
        return Err(ImportError::DuplicatePortName {
            name: echo(name_at(w[0])),
        });
    }
    Ok(Shape {
        q0: q0 as u32,
        c0: c0 as u32,
        t: t as u32,
        clock: net.flops.first().map(|f| f.clk),
        port_order,
    })
}

/// Step 2: every flop. `D` may read any id but the clock, including a cell
/// *after* the flop (that forward read is how state feeds back, and it is
/// legal); `R` and `S` are checked for state-independence in step 5.
fn check_flops(net: &FlatNetlist, sh: &Shape) -> Result<(), ImportError> {
    for (k, fl) in net.flops.iter().enumerate() {
        if fl.r.is_some() != fl.kind.has_r() || fl.s.is_some() != fl.kind.has_s() {
            return Err(ImportError::FlopPinsDisagreeWithKind { flop: k });
        }
        for id in [Some(fl.d), fl.r, fl.s].into_iter().flatten() {
            if id >= sh.t {
                return Err(ImportError::FlopPinOutOfRange { flop: k, id });
            }
        }
        // The clock is an input id: in [2, Q0).
        if fl.clk < 2 || fl.clk >= sh.q0 {
            return Err(ImportError::ClockNotAnInput {
                flop: k,
                id: fl.clk,
            });
        }
        if Some(fl.clk) != sh.clock {
            return Err(ImportError::SecondClock {
                flop: k,
                id: fl.clk,
            });
        }
        if Some(fl.d) == sh.clock {
            return Err(ImportError::ClockUsedAsData {
                site: ClockSite::FlopD { flop: k },
            });
        }
        if fl.r.is_some() && fl.r == sh.clock {
            return Err(ImportError::ClockUsedAsData {
                site: ClockSite::FlopR { flop: k },
            });
        }
        if fl.s.is_some() && fl.s == sh.clock {
            return Err(ImportError::ClockUsedAsData {
                site: ClockSite::FlopS { flop: k },
            });
        }
    }
    Ok(())
}

/// Step 3: every output bit exists and is not the clock.
fn check_outputs(net: &FlatNetlist, sh: &Shape) -> Result<(), ImportError> {
    for p in &net.outputs {
        for &id in &p.bits {
            if id >= sh.t {
                return Err(ImportError::OutputIdOutOfRange {
                    port: echo(&p.name),
                    id,
                });
            }
            if Some(id) == sh.clock {
                return Err(ImportError::ClockUsedAsData {
                    site: ClockSite::Output {
                        port: echo(&p.name),
                    },
                });
            }
        }
    }
    Ok(())
}

/// Is `id` state-independent (HNLF 1.4)? The constants and every non-clock
/// input are; a flop output is not; a cell is when every pin is, which the
/// caller recorded in `cell_indep` as it walked the cells in id order.
///
/// The clock never reaches here: it was refused earlier as data. `id` must
/// be `< c0 + cell_indep.len()`.
fn state_independent(id: u32, sh: &Shape, cell_indep: &[bool]) -> bool {
    if id < sh.q0 {
        true
    } else if id < sh.c0 {
        false
    } else {
        cell_indep[(id - sh.c0) as usize]
    }
}

/// Step 4: every cell. This is the combinational-cycle check of rule R10: a
/// cell may read only ids *smaller* than its own, which in a numbering where
/// every cycle must pass through a flop (flops are numbered before every
/// cell) leaves no cycle to find. Returns, per cell, whether it is
/// state-independent.
fn check_cells(net: &FlatNetlist, sh: &Shape) -> Result<Vec<bool>, ImportError> {
    let mut indep: Vec<bool> = Vec::with_capacity(net.cells.len());
    for (j, cell) in net.cells.iter().enumerate() {
        if cell.ins.len() != cell.kind.arity() {
            return Err(ImportError::CellArity { cell: j });
        }
        let own = sh.c0 + j as u32;
        let mut all = true;
        for &id in &cell.ins {
            if id >= own {
                return Err(ImportError::ForwardRead { cell: j, id });
            }
            if Some(id) == sh.clock {
                return Err(ImportError::ClockUsedAsData {
                    site: ClockSite::CellPin { cell: j },
                });
            }
            all &= state_independent(id, sh, &indep);
        }
        indep.push(all);
    }
    Ok(indep)
}

/// Step 5: the cone of every `R` and `S` pin holds no flop output.
fn check_controls(net: &FlatNetlist, sh: &Shape, indep: &[bool]) -> Result<(), ImportError> {
    for (k, fl) in net.flops.iter().enumerate() {
        for (pin, id) in [(ControlPin::R, fl.r), (ControlPin::S, fl.s)] {
            if let Some(id) = id {
                if !state_independent(id, sh, indep) {
                    return Err(ImportError::ControlNotStateIndependent { flop: k, pin, id });
                }
            }
        }
    }
    Ok(())
}

/// Refuse when the AIG has outgrown its budget. Called after every cell and
/// every flop, so the overshoot is at most the 6 ANDs of one cell.
fn within_budget(aig: &Aig, lim: &ImportLimits) -> Result<(), ImportError> {
    let ands = aig.num_ands() as u64;
    if ands > lim.max_ands {
        return Err(too_large("AND nodes", ands, lim.max_ands));
    }
    Ok(())
}

/// The build half. Every structural precondition holds, so nothing below can
/// index out of range or fail except the AND budget.
fn build(
    net: &FlatNetlist,
    lim: &ImportLimits,
    sh: &Shape,
    indep: &[bool],
) -> Result<CutAig, ImportError> {
    let (q0, c0) = (sh.q0 as usize, sh.c0 as usize);
    let mut aig = Aig::new();
    // `edge[id]` is the edge that carries the value of HNLF id `id`.
    // Flop ids will carry q_eff, not the raw state input.
    let mut edge = vec![Edge::FALSE; sh.t as usize];
    edge[1] = Edge::TRUE;

    // AIG inputs, part 1: the vector i (HNLF input ids ascending, no clock).
    let mut i = Vec::with_capacity(q0 - 2);
    let mut i_ids = Vec::with_capacity(q0 - 2);
    for (id, slot) in edge.iter_mut().enumerate().take(q0).skip(2) {
        if Some(id as u32) != sh.clock {
            let e = aig.input();
            *slot = e;
            i.push(e);
            i_ids.push(id as u32);
        }
    }
    // AIG inputs, part 2: the vector s (one raw Q per flop, in flop order).
    let s: Vec<Edge> = net.flops.iter().map(|_| aig.input()).collect();

    // Pass A: the state-independent cells. They read constants, inputs and
    // each other only, so all of their inputs are already in `edge`.
    let mut ins = [Edge::FALSE; 4];
    for (j, cell) in net.cells.iter().enumerate() {
        if indep[j] {
            for (slot, &id) in ins.iter_mut().zip(&cell.ins) {
                *slot = edge[id as usize];
            }
            edge[c0 + j] = lower(&mut aig, cell.kind, &ins);
            within_budget(&aig, lim)?;
        }
    }

    // The flops: q_eff from R and S (both built in pass A) and the raw Q.
    let mut flops: Vec<FlopCut> = Vec::with_capacity(net.flops.len());
    for (k, fl) in net.flops.iter().enumerate() {
        let r = fl.r.map(|id| edge[id as usize]);
        let st = fl.s.map(|id| edge[id as usize]);
        let q_eff = controlled(&mut aig, r, st, s[k]);
        within_budget(&aig, lim)?;
        edge[q0 + k] = q_eff;
        flops.push(FlopCut {
            kind: fl.kind,
            q: s[k],
            q_eff,
            r,
            s: st,
            d_pin: Edge::FALSE, // filled in below, after pass B
            next: Edge::FALSE,
        });
    }

    // Pass B: every other cell, in id order. They may read q_eff.
    for (j, cell) in net.cells.iter().enumerate() {
        if !indep[j] {
            for (slot, &id) in ins.iter_mut().zip(&cell.ins) {
                *slot = edge[id as usize];
            }
            edge[c0 + j] = lower(&mut aig, cell.kind, &ins);
            within_budget(&aig, lim)?;
        }
    }

    // Next state: the same asynchronous rule applied to the D pin.
    for (fc, fl) in flops.iter_mut().zip(&net.flops) {
        fc.d_pin = edge[fl.d as usize];
        fc.next = controlled(&mut aig, fc.r, fc.s, fc.d_pin);
        within_budget(&aig, lim)?;
    }
    let d: Vec<Edge> = flops.iter().map(|f| f.next).collect();

    // Ports, as bit-vectors.
    let mut input_ports = Vec::with_capacity(net.inputs.len());
    let mut id = 2usize;
    for p in &net.inputs {
        let bits = (0..p.width as usize).map(|b| edge[id + b]).collect();
        // Which bit of this port (if any) is the clock: it reads FALSE.
        let clock_bit = sh
            .clock
            .map(|c| c as usize)
            .filter(|&c| c >= id && c < id + p.width as usize)
            .map(|c| c - id);
        id += p.width as usize;
        input_ports.push(Port {
            name: p.name.clone(),
            bits: BitVec { bits },
            clock_bit,
        });
    }
    let mut o = Vec::new();
    let mut output_ports = Vec::with_capacity(net.outputs.len());
    for p in &net.outputs {
        let bits: Vec<Edge> = p.bits.iter().map(|&b| edge[b as usize]).collect();
        o.extend_from_slice(&bits);
        output_ports.push(Port {
            name: p.name.clone(),
            bits: BitVec { bits },
            clock_bit: None,
        });
    }

    Ok(CutAig {
        aig,
        i,
        i_ids,
        s,
        o,
        d,
        flops,
        input_ports,
        output_ports,
        clock: sh.clock,
        port_order: sh.port_order.clone(),
    })
}
