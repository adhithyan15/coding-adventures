//! # The corpus: what the vote is run on
//!
//! Fifteen hierarchical HNL designs:
//!
//! * the **thirteen netlists the Ingot-4 proofs cite** (`ingot4-proofs`: eleven blocks, each with
//!   its own module as the top, and the two CPU tops at W = 8 and W = 12), built by the same
//!   generators from `ingot4-netlist` and `hnl-bricks-mem`, so that the flat form of each has the
//!   `hnlf-sha256` identity the receipts under `ingot4-proofs/receipts/` name;
//! * **`reference`**, a small hand-written hierarchical design with every feature the flattening has
//!   to get right: two levels of module, a child port left unconnected, joined names that clash,
//!   all four flip-flop kinds, constants, a bus through a module port, and one of each of the 19
//!   cell kinds inside a sub-module.
//! * **`wide`**, a design that passes a bus through two module levels with reordered bits.
//!
//! The first thirteen are the proofs' own netlists (the object of the assumption); the last two
//! widen the vote to flattening features the Ingot-4 netlists do not use.

use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};
use hnl_bricks_mem::{regfile_module as regfile_module_cfg, RegFileCfg};
use hnl_builder::NetlistBuilder;
use ingot4_netlist::{
    acc_cy_module, alu_module, build_top, decode_module, jcn_taken_module, pc_module,
    regfile_module, return_stack_module,
};

/// One design of the corpus.
#[derive(Clone, Debug)]
pub struct Entry {
    /// `[a-z0-9_]+`: the file stem of everything written for it.
    pub name: String,
    /// One line on what it is.
    pub role: String,
    /// The hierarchical source.
    pub source: Netlist,
}

fn fail<E: std::fmt::Debug>(what: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{what}: {e:?}")
}

/// A block's module as the top of its own netlist (the way `ingot4-proofs` builds it).
fn module_top(
    what: &str,
    define: impl FnOnce(&mut NetlistBuilder) -> String,
) -> Result<Netlist, String> {
    let mut b = NetlistBuilder::new("ingot4_unused_root");
    let name = define(&mut b);
    let mut nl = b.finish().map_err(fail(what))?;
    nl.top = name;
    Ok(nl)
}

fn entry(name: &str, role: &str, source: Netlist) -> Entry {
    Entry {
        name: name.to_string(),
        role: role.to_string(),
        source,
    }
}

/// The whole corpus, in the order the files are written.
pub fn corpus() -> Result<Vec<Entry>, String> {
    let cfg4x1 = |b: &mut NetlistBuilder| {
        regfile_module_cfg(
            b,
            RegFileCfg {
                regs: 4,
                width: 1,
                read_ports: 1,
                write_ports: 2,
            },
        )
    };
    let cited = "an Ingot-4 netlist the committed proofs cite";
    Ok(vec![
        entry("alu", cited, module_top("alu", alu_module)?),
        entry("decoder", cited, module_top("decoder", decode_module)?),
        entry("jcn", cited, module_top("jcn", jcn_taken_module)?),
        entry("pc8", cited, module_top("pc8", |b| pc_module(b, 8))?),
        entry("pc12", cited, module_top("pc12", |b| pc_module(b, 12))?),
        entry("acc", cited, module_top("acc", acc_cy_module)?),
        entry("stack8", cited, module_top("stack8", |b| return_stack_module(b, 8))?),
        entry("stack12", cited, module_top("stack12", |b| return_stack_module(b, 12))?),
        entry("stack3", cited, module_top("stack3", |b| return_stack_module(b, 3))?),
        entry("regs", cited, module_top("regs", regfile_module)?),
        entry("regs4x1", cited, module_top("regs4x1", cfg4x1)?),
        entry("cpu_w8", cited, build_top(8).map_err(fail("cpu w8"))?),
        entry("cpu_w12", cited, build_top(12).map_err(fail("cpu w12"))?),
        entry(
            "reference",
            "a hand-written hierarchy with every flattening feature and every cell and flip-flop kind",
            reference(),
        ),
        entry(
            "wide",
            "a bus passed through two module levels with its bits reordered",
            wide(),
        ),
    ])
}

// ---- tiny constructors ------------------------------------------------------------------------

use Direction::{Input as IN, Output as OUT};

fn inst(name: &str, ty: &str, conns: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(pin, net, bit) in conns {
        i = i.connect(pin, NetSlice::single(net, bit));
    }
    i
}

fn sub(name: &str, ty: &str, conns: &[(&str, &str, &[u32])]) -> Instance {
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

fn module(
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
        m.nets.push(Net::new(n, w));
    }
    m.instances = insts;
    m
}

fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

// ---- the hand-written designs -----------------------------------------------------------------

/// One of each combinational cell kind, each driving one bit of the output bus `o`; the inputs
/// are the four bits of `i`.
fn kinds() -> Module {
    const ONE: [&str; 2] = ["BUF", "NOT"];
    const TWO: [&str; 6] = ["AND2", "OR2", "NAND2", "NOR2", "XOR2", "XNOR2"];
    const THREE: [&str; 6] = ["AND3", "OR3", "NAND3", "NOR3", "XOR3", "XNOR3"];
    const FOUR: [&str; 4] = ["AND4", "OR4", "NAND4", "NOR4"];
    let mut insts = Vec::new();
    let mut k = 0u32;
    let mut add = |ty: &str, pins: &[&str]| {
        let mut conns: Vec<(&str, &str, u32)> = pins
            .iter()
            .enumerate()
            .map(|(n, p)| (*p, "i", ((n as u32) + k) % 4))
            .collect();
        conns.push(("Y", "o", k));
        insts.push(inst(&format!("g{k}_{}", ty.to_lowercase()), ty, &conns));
        k += 1;
    };
    for t in ONE {
        add(t, &["A"]);
    }
    for t in TWO {
        add(t, &["A", "B"]);
    }
    for t in THREE {
        add(t, &["A", "B", "C"]);
    }
    for t in FOUR {
        add(t, &["A", "B", "C", "D"]);
    }
    add("MUX2", &["A", "B", "S"]);
    module("kinds", &[("i", IN, 4), ("o", OUT, 19)], &[], insts)
}

const ALL_19: [u32; 19] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
];

fn reference() -> Netlist {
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
        "reference",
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
            ("y1", OUT, 1),
            ("y2", OUT, 1),
            ("m", OUT, 1),
            ("ko", OUT, 19),
            ("q0", OUT, 1),
            ("q1", OUT, 1),
        ],
        &[("sn", 1), ("sel", 1), ("ki", 4)],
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
            // `h3` leaves its outputs unconnected: fresh nets `h3_s` and `h3_c`.
            sub("h3", "half", &[("a", "a", &[0]), ("b", "b", &[0])]),
            inst("sbuf", "BUF", &[("A", "sn", 0), ("Y", "sum", 0)]),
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
            sub(
                "u_r0",
                "reg1",
                &[("d", "a", &[0]), ("clk", "clk", &[0]), ("q", "q0", &[0])],
            ),
            sub(
                "u_r1",
                "reg1",
                &[("d", "b", &[0]), ("clk", "clk", &[0]), ("q", "q1", &[0])],
            ),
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
            inst("ki0", "BUF", &[("A", "a", 0), ("Y", "ki", 0)]),
            inst("ki1", "BUF", &[("A", "b", 0), ("Y", "ki", 1)]),
            inst("ki2", "BUF", &[("A", "ci", 0), ("Y", "ki", 2)]),
            inst("ki3", "BUF", &[("A", "rst", 0), ("Y", "ki", 3)]),
            sub(
                "uk",
                "kinds",
                &[("i", "ki", &[0, 1, 2, 3]), ("o", "ko", &ALL_19)],
            ),
        ],
    );
    netlist("reference", vec![top, full, half, reg1, mm, nn, kinds()])
}

fn wide() -> Netlist {
    let inner = module(
        "inner",
        &[("v", IN, 3), ("w", OUT, 3)],
        &[],
        vec![
            inst("n0", "NOT", &[("A", "v", 0), ("Y", "w", 0)]),
            inst("n1", "AND2", &[("A", "v", 1), ("B", "v", 2), ("Y", "w", 1)]),
            inst("n2", "XOR2", &[("A", "v", 0), ("B", "v", 2), ("Y", "w", 2)]),
        ],
    );
    let mid = module(
        "mid",
        &[("p", IN, 3), ("q", OUT, 3)],
        &[],
        vec![sub(
            "i",
            "inner",
            &[("v", "p", &[2, 0, 1]), ("w", "q", &[1, 2, 0])],
        )],
    );
    let top = module(
        "wide",
        &[("d", IN, 3), ("o", OUT, 3)],
        &[],
        vec![sub(
            "m",
            "mid",
            &[("p", "d", &[1, 2, 0]), ("q", "o", &[0, 1, 2])],
        )],
    );
    netlist("wide", vec![top, mid, inner])
}
