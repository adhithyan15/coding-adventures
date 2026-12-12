//! # `to_netlist`: HNLF back to a one-module HNL netlist (spec 5.2)
//!
//! HNL tools (the HNL simulator, the synthesis back end, JSON interchange)
//! speak names, not ids. This function gives them a netlist **with the same
//! behaviour**: it is not an inverse of `from_netlist` (re-conversion renames
//! instances, so cell order and symbols can differ; spec 5.3).
//!
//! ## The mapping
//!
//! ```text
//!   HNLF id            HNL net bit
//!   -----------------  ---------------------------------------------
//!   0, 1               net `hnlf_0` / `hnlf_1`, driven by a CONST_0 / CONST_1
//!                      cell (created only if something reads it)
//!   input bit          bit i of the input port, which IS the port's net
//!   flop Q  (Q0 + k)   net `hnlf_<id>`, driven by the flop
//!   cell Y  (C0 + j)   net `hnlf_<id>`, driven by the cell
//!   output bit         bit i of the output port's net, driven by a BUF
//!                      that reads the id's net
//! ```
//!
//! An output port bit may read *any* id (an input, a constant, a flop), but
//! in HNL a port net needs a driving cell, so each output bit is one `BUF`.
//! That is the only structure `to_netlist` adds.
//!
//! ## Names
//!
//! * Every net the function creates is `hnlf_<id>`: the reserved prefix and
//!   the decimal id. A port whose own name starts with `hnlf_` could collide
//!   with one, so it is refused ([`ConvertError::ReservedName`]) instead of
//!   renamed (names are never rewritten).
//! * Instances are `hnlf_u<id, 7 digits>` for the driver of an id and
//!   `hnlf_o<n, 7 digits>` for the n-th output buffer. The ids are zero
//!   padded so that bytewise name order equals numeric order, which makes
//!   `from_netlist(to_netlist(x))` keep the flop order of `x`.
//!
//! ## Bounds
//!
//! The input is validated at the hard ceilings first, so a hand-built value
//! with a wild id is an `Err`, never an out-of-range index. The *output* must
//! be something HNL tools accept, so it is held to `gate-netlist-format`'s own
//! limits **before anything is allocated**: at most `MAX_FLAT_CELLS`
//! instances (`F + C + OB + constants`), at most `MAX_FLAT_BITS` declared
//! bits, port widths at most `MAX_WIDTH`. (HNLF itself allows more; such a
//! design cannot be expressed as an HNL netlist those tools would load.)

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, Port, MAX_FLAT_BITS, MAX_FLAT_CELLS,
    MAX_WIDTH,
};

use super::{cell_pins, flop_pins, ConvertError};
use crate::FlatNetlist;

/// The reserved prefix of every generated net and instance name.
const PREFIX: &str = "hnlf_";

/// Convert a valid [`FlatNetlist`] into a one-module HNL netlist.
///
/// Returns `Err` when the value is not a valid HNLF value (the same check as
/// `write`), when a port name uses the reserved prefix `hnlf_`, or when the
/// result would exceed `gate-netlist-format`'s limits.
///
/// ```
/// let bytes = b"hnlf 1 inv 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n";
/// let flat = hnl_flat::read(bytes, &hnl_flat::Limits::default()).unwrap();
/// let nl = hnl_flat::to_netlist(&flat).unwrap();
/// let m = &nl.modules["inv"];
/// // one NOT for the cell, one BUF that drives the output port
/// assert_eq!(m.instances.len(), 2);
/// ```
pub fn to_netlist(f: &FlatNetlist) -> Result<Netlist, ConvertError> {
    f.validate().map_err(ConvertError::Hnlf)?;

    for p in f
        .inputs
        .iter()
        .map(|p| p.name.as_str())
        .chain(f.outputs.iter().map(|p| p.name.as_str()))
    {
        if p.starts_with(PREFIX) {
            return Err(ConvertError::ReservedName {
                port: ConvertError::echo(p),
            });
        }
    }

    let q0 = f.first_flop_id();
    let c0 = f.first_cell_id();
    let (nf, nc) = (f.flops.len() as u64, f.cells.len() as u64);
    let ob = f.output_bits();

    // ---- bound the output before building any of it ----------------------
    for p in &f.inputs {
        wide("input port width", u64::from(p.width))?;
    }
    for p in &f.outputs {
        wide("output port width", p.bits.len() as u64)?;
    }
    // Which constants does anything read?
    let reads = |id: u32| {
        f.outputs.iter().any(|p| p.bits.contains(&id))
            || f.flops
                .iter()
                .any(|fl| fl.d == id || fl.r == Some(id) || fl.s == Some(id))
            || f.cells.iter().any(|c| c.ins.contains(&id))
    };
    let used = [reads(0), reads(1)];
    let consts = u64::from(used[0]) + u64::from(used[1]);
    limit("instances", nf + nc + ob + consts, MAX_FLAT_CELLS)?;
    limit(
        "declared bits",
        f.input_bits() + ob + nf + nc + consts,
        MAX_FLAT_BITS,
    )?;

    // ---- id -> net bit ------------------------------------------------------
    // Input ports start at these ids; a binary search finds the port of an
    // input id in O(log P).
    let mut starts: Vec<(u32, &str)> = Vec::with_capacity(f.inputs.len());
    let mut next = 2u32;
    for p in &f.inputs {
        starts.push((next, p.name.as_str()));
        next += p.width;
    }
    let net_of = |id: u32| -> NetSlice {
        if u64::from(id) >= 2 && u64::from(id) < q0 {
            let k = starts.partition_point(|s| s.0 <= id) - 1;
            NetSlice::single(starts[k].1, id - starts[k].0)
        } else {
            NetSlice::single(format!("{PREFIX}{id}"), 0)
        }
    };

    let mut m = Module::new(&f.top);
    for p in &f.inputs {
        m.ports.push(Port {
            name: p.name.clone(),
            direction: Direction::Input,
            width: p.width,
        });
    }
    for p in &f.outputs {
        m.ports.push(Port {
            name: p.name.clone(),
            direction: Direction::Output,
            width: p.bits.len() as u32,
        });
    }
    let gen_net = |id: u64| Net {
        name: format!("{PREFIX}{id}"),
        width: 1,
    };
    let inst = |id: u64, ty: &str| Instance::new(format!("{PREFIX}u{id:07}"), ty);

    for (v, name) in [(0u64, "CONST_0"), (1, "CONST_1")] {
        if used[v as usize] {
            m.nets.push(gen_net(v));
            m.instances
                .push(inst(v, name).connect("Y", NetSlice::single(format!("{PREFIX}{v}"), 0)));
        }
    }
    for (k, fl) in f.flops.iter().enumerate() {
        let q = q0 + k as u64;
        m.nets.push(gen_net(q));
        let pins = [Some(fl.d), Some(fl.clk), fl.r, fl.s];
        let mut i = inst(q, fl.kind.name());
        // `D CLK [R] [S]`: the present pins, in order, are named by the table.
        for (pin, id) in flop_pins(fl.kind).iter().zip(pins.iter().flatten()) {
            i = i.connect(*pin, net_of(*id));
        }
        m.instances
            .push(i.connect("Q", NetSlice::single(format!("{PREFIX}{q}"), 0)));
    }
    for (j, c) in f.cells.iter().enumerate() {
        let y = c0 + j as u64;
        m.nets.push(gen_net(y));
        let mut i = inst(y, c.kind.name());
        for (pin, id) in cell_pins(c.kind).iter().zip(&c.ins) {
            i = i.connect(*pin, net_of(*id));
        }
        m.instances
            .push(i.connect("Y", NetSlice::single(format!("{PREFIX}{y}"), 0)));
    }
    let mut n = 0u64;
    for p in &f.outputs {
        for (bit, &id) in p.bits.iter().enumerate() {
            m.instances.push(
                Instance::new(format!("{PREFIX}o{n:07}"), "BUF")
                    .connect("A", net_of(id))
                    .connect("Y", NetSlice::single(p.name.as_str(), bit as u32)),
            );
            n += 1;
        }
    }

    let mut nl = Netlist::new(&f.top);
    nl.modules.insert(f.top.clone(), m);
    Ok(nl)
}

fn limit(what: &'static str, value: u64, limit: u64) -> Result<(), ConvertError> {
    if value > limit {
        Err(ConvertError::LimitExceeded { what, value, limit })
    } else {
        Ok(())
    }
}

/// HNL ports are at most `MAX_WIDTH` (4,096) bits wide; HNLF allows 65,536.
fn wide(what: &'static str, width: u64) -> Result<(), ConvertError> {
    limit(what, width, u64::from(MAX_WIDTH))
}
