//! Shared fixtures: small hierarchical designs written by hand, in the data model of
//! `gate-netlist-format`, and the flat form the converter gives them.
//!
//! The designs are chosen so that every feature of the flattening shows up at least once:
//! two levels of module, a child port left unconnected, a net that is renamed on the way down,
//! constants, all four flip-flop kinds, a bus, a flop inside a module (so its symbol carries a
//! path), an output tied to an input, and two leaves whose joined names clash.
#![allow(dead_code)]

use gate_netlist_format::{Direction, Instance, Module, NetSlice, Netlist, Port};
use hnl_flat::{from_netlist, FlatNetlist};

pub use Direction::{Input as IN, Output as OUT};

/// An instance with `(pin, net, bit)` connections.
pub fn inst(name: &str, ty: &str, conns: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(pin, net, bit) in conns {
        i = i.connect(pin, NetSlice::single(net, bit));
    }
    i
}

/// An instance of a module, with whole-net connections `(pin, net)` of the given widths.
pub fn sub(name: &str, ty: &str, conns: &[(&str, &str, &[u32])]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(pin, net, bits) in conns {
        i = i.connect(
            pin,
            NetSlice {
                net: net.to_string(),
                bits: bits.to_vec(),
            },
        );
    }
    i
}

/// A module from ports, nets and instances.
pub fn module(
    name: &str,
    ports: &[(&str, Direction, u32)],
    nets: &[(&str, u32)],
    insts: Vec<Instance>,
) -> Module {
    let mut m = Module::new(name);
    for &(n, d, w) in ports {
        m.ports.push(Port::new(n, d, w));
    }
    for &(n, w) in nets {
        m.nets.push(gate_netlist_format::Net::new(n, w));
    }
    m.instances = insts;
    m
}

/// A netlist from a top name and its modules.
pub fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

/// The reference design: see the module comment.
pub fn design() -> Netlist {
    let half = module(
        "half",
        &[("a", IN, 1), ("b", IN, 1), ("s", OUT, 1), ("c", OUT, 1)],
        &[],
        vec![
            inst("x", "XOR2", &[("A", "a", 0), ("B", "b", 0), ("Y", "s", 0)]),
            inst("g", "AND2", &[("A", "a", 0), ("B", "b", 0), ("Y", "c", 0)]),
        ],
    );
    let full = module(
        "full",
        &[
            ("a", IN, 1),
            ("b", IN, 1),
            ("ci", IN, 1),
            ("s", OUT, 1),
            ("co", OUT, 1),
        ],
        &[("t", 1), ("c1", 1), ("c2", 1)],
        vec![
            sub(
                "h1",
                "half",
                &[
                    ("a", "a", &[0]),
                    ("b", "b", &[0]),
                    ("s", "t", &[0]),
                    ("c", "c1", &[0]),
                ],
            ),
            sub(
                "h2",
                "half",
                &[
                    ("a", "t", &[0]),
                    ("b", "ci", &[0]),
                    ("s", "s", &[0]),
                    ("c", "c2", &[0]),
                ],
            ),
            inst(
                "o",
                "OR2",
                &[("A", "c1", 0), ("B", "c2", 0), ("Y", "co", 0)],
            ),
        ],
    );
    // A flop inside a module: its Q net, and so its symbol, carries the instance path.
    let reg1 = module(
        "reg1",
        &[("d", IN, 1), ("clk", IN, 1), ("q", OUT, 1)],
        &[("qi", 1)],
        vec![
            inst(
                "ff",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "qi", 0)],
            ),
            inst("bq", "BUF", &[("A", "qi", 0), ("Y", "q", 0)]),
        ],
    );
    // Two leaves whose joined names clash: a + b_c, and a_b + c, both `a_b_c`.
    let mm = module(
        "mm",
        &[("i", IN, 1), ("o", OUT, 1)],
        &[],
        vec![inst("b_c", "NOT", &[("A", "i", 0), ("Y", "o", 0)])],
    );
    let nn = module(
        "nn",
        &[("i", IN, 1), ("o", OUT, 1)],
        &[],
        vec![inst("c", "NOT", &[("A", "i", 0), ("Y", "o", 0)])],
    );
    let top = module(
        "top",
        &[
            ("a", IN, 1),
            ("b", IN, 1),
            ("ci", IN, 1),
            ("d", IN, 2),
            ("clk", IN, 1),
            ("rst", IN, 1),
            ("set", IN, 1),
            ("sum", OUT, 1),
            ("co", OUT, 1),
            ("st", OUT, 2),
            ("r0", OUT, 1),
            ("r1", OUT, 1),
            ("one", OUT, 1),
            ("zero", OUT, 1),
            ("thru", OUT, 1),
            ("y1", OUT, 1),
            ("y2", OUT, 1),
            ("m", OUT, 1),
        ],
        &[("sn", 1), ("sel", 1)],
        vec![
            sub(
                "f",
                "full",
                &[
                    ("a", "a", &[0]),
                    ("b", "b", &[0]),
                    ("ci", "ci", &[0]),
                    ("s", "sn", &[0]),
                    ("co", "co", &[0]),
                ],
            ),
            // `h3` leaves its outputs unconnected: they become fresh nets `h3_s`, `h3_c`.
            sub("h3", "half", &[("a", "a", &[0]), ("b", "b", &[0])]),
            inst("sbuf", "BUF", &[("A", "sn", 0), ("Y", "sum", 0)]),
            // All four flop kinds, on the bus `st` and on single bits.
            inst(
                "r_dff",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "st", 0)],
            ),
            inst(
                "r_dffr",
                "DFF_R",
                &[
                    ("D", "d", 1),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("Q", "st", 1),
                ],
            ),
            inst(
                "r_dffs",
                "DFF_S",
                &[
                    ("D", "a", 0),
                    ("CLK", "clk", 0),
                    ("S", "set", 0),
                    ("Q", "r0", 0),
                ],
            ),
            inst(
                "r_dffrs",
                "DFF_RS",
                &[
                    ("D", "b", 0),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("S", "set", 0),
                    ("Q", "r1", 0),
                ],
            ),
            sub("u_r0", "reg1", &[("d", "a", &[0]), ("clk", "clk", &[0])]),
            sub("u_r1", "reg1", &[("d", "b", &[0]), ("clk", "clk", &[0])]),
            inst("k1", "CONST_1", &[("Y", "one", 0)]),
            inst("k0", "CONST_0", &[("Y", "zero", 0)]),
            sub("a", "mm", &[("i", "a", &[0]), ("o", "y1", &[0])]),
            sub("a_b", "nn", &[("i", "a", &[0]), ("o", "y2", &[0])]),
            inst(
                "mx",
                "MUX2",
                &[("A", "a", 0), ("B", "b", 0), ("S", "sel", 0), ("Y", "m", 0)],
            ),
            inst("sel_buf", "BUF", &[("A", "ci", 0), ("Y", "sel", 0)]),
        ],
    );
    // `thru` is an output driven straight by an input: wire it through a BUF-free alias.
    let mut top = top;
    top.instances
        .push(inst("tb", "BUF", &[("A", "ci", 0), ("Y", "thru", 0)]));
    netlist("top", vec![top, full, half, reg1, mm, nn])
}

/// The flat form of `design()`, by the converter under check.
pub fn flat_of(nl: &Netlist) -> FlatNetlist {
    from_netlist(nl).expect("the converter accepts the fixture")
}
