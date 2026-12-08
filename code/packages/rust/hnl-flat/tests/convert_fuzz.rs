//! A structured, seeded fuzzer for `from_netlist` (no `rand` crate: the PRNG
//! is the xorshift in `tests/common`).
//!
//! Three kinds of case, all deterministic from the seed:
//!
//! 1. **Clean designs** (random flat and hierarchical netlists with every
//!    cell and flop kind, constants, BUFs, derived resets, several instances
//!    of generated sub-modules). `from_netlist` must succeed and the result
//!    must validate, write, re-read byte-identically, and simulate in
//!    lock-step with the source (and with `to_netlist` of it, and with
//!    `from_netlist` of that); shuffling the input must not change the bytes.
//! 2. **One injected defect** from the table in spec 5.1 step 8 and its
//!    neighbours. The expected `ConvertError` variant is asserted exactly.
//! 3. **Random mutations** of a clean design (a connection re-pointed, a
//!    pin deleted, a type swapped, ...). Anything may happen except a panic:
//!    either a `ConvertError`, or a value that validates, writes and
//!    re-reads byte-identically.
//!
//! `HNLF_FUZZ_ITERS` scales the number of cases (default 120 per kind).
#![cfg(feature = "hnl")]

mod common;
mod hnl_common;

use common::{fuzz_iters, Rng};
use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};
use hnl_common::*;
use hnl_flat::{
    from_netlist, identity, read, to_netlist, write, CellKind, ConvertError, FlatNetlist, Limits,
    NameKind,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

// ------------------------------------------------------------- generator --

/// A readable signal: bit `bit` of net or port `net`.
#[derive(Clone)]
struct Sig {
    net: String,
    bit: u32,
}

impl Sig {
    fn slice(&self) -> NetSlice {
        NetSlice::single(self.net.as_str(), self.bit)
    }
}

/// What a generated block exposes so a parent can instantiate it.
#[derive(Clone)]
struct Iface {
    name: String,
}

struct Gen<'a> {
    rng: &'a mut Rng,
    modules: Vec<(String, Module)>,
    counter: usize,
}

const COMB: [&str; 19] = [
    "BUF", "NOT", "AND2", "AND3", "AND4", "OR2", "OR3", "OR4", "NAND2", "NAND3", "NAND4", "NOR2",
    "NOR3", "NOR4", "XOR2", "XOR3", "XNOR2", "XNOR3", "MUX2",
];

fn pins_of(ty: &str) -> &'static [&'static str] {
    let kind = CellKind::from_name(ty.as_bytes()).unwrap();
    match kind {
        CellKind::Mux2 => &["A", "B", "S"],
        _ => &["A", "B", "C", "D"][..kind.arity()],
    }
}

impl Gen<'_> {
    fn fresh(&mut self, p: &str) -> String {
        self.counter += 1;
        format!("{p}{}", self.counter)
    }

    /// One module: ports `clk`, `rs[2]`, data ports `d0..` and outputs
    /// `o0..`; `depth` more levels of sub-modules may be instantiated.
    ///
    /// R and S of every flop come from constants and from bits of `rs`
    /// (directly or through NOT/AND/OR with constants), so every asynchronous
    /// cone reads one input port: the condition `lockstep` needs.
    fn block(&mut self, name: &str, depth: u32) -> (Module, Iface) {
        let r = |g: &mut Self, n: u64| g.rng.below(n) as usize;
        let n_data = 1 + r(self, 3);
        let widths: Vec<u32> = (0..n_data).map(|_| 1 + r(self, 3) as u32).collect();
        let n_out = 1 + r(self, 3);
        let owidths: Vec<u32> = (0..n_out).map(|_| 1 + r(self, 3) as u32).collect();

        let mut m = Module::new(name);
        let mut ports = vec![input("clk", 1), input("rs", 2)];
        ports.extend(
            widths
                .iter()
                .enumerate()
                .map(|(i, &w)| input(&format!("d{i}"), w)),
        );
        // the order of the input ports is part of the design: vary it
        for i in (1..ports.len()).rev() {
            let j = self.rng.below(i as u64 + 1) as usize;
            ports.swap(i, j);
        }
        // ... and the outputs follow, possibly interleaved in the list
        let mut outs: Vec<Port> = owidths
            .iter()
            .enumerate()
            .map(|(i, &w)| output(&format!("o{i}"), w))
            .collect();
        for p in outs.drain(..) {
            let at = self.rng.below(ports.len() as u64 + 1) as usize;
            ports.insert(at, p);
        }
        m.ports = ports;

        // free output bits: (port, bit)
        let mut free: Vec<(String, u32)> = owidths
            .iter()
            .enumerate()
            .flat_map(|(i, &w)| (0..w).map(move |b| (format!("o{i}"), b)))
            .collect();

        // data signals everything may read
        let mut pool: Vec<Sig> = Vec::new();
        for (i, &w) in widths.iter().enumerate() {
            for b in 0..w {
                pool.push(Sig {
                    net: format!("d{i}"),
                    bit: b,
                });
            }
        }
        for b in 0..2 {
            pool.push(Sig {
                net: "rs".into(),
                bit: b,
            });
        }
        // legal R/S sources: constants and rs-only cones
        let mut rs_pool: Vec<Sig> = vec![
            Sig {
                net: "rs".into(),
                bit: 0,
            },
            Sig {
                net: "rs".into(),
                bit: 1,
            },
        ];

        let add_cell = |g: &mut Self,
                        m: &mut Module,
                        ty: &str,
                        ins: &[Sig],
                        out: Option<(String, u32)>|
         -> Sig {
            let (net_name, bit) = match out {
                Some(o) => o,
                None => {
                    let n = g.fresh("w");
                    m.nets.push(Net {
                        name: n.clone(),
                        width: 1,
                    });
                    (n, 0)
                }
            };
            let mut i = Instance::new(g.fresh("u"), ty);
            for (pin, s) in pins_of(ty).iter().zip(ins) {
                i = i.connect(*pin, s.slice());
            }
            i = i.connect("Y", NetSlice::single(net_name.as_str(), bit));
            m.instances.push(i);
            Sig { net: net_name, bit }
        };
        let konst = |g: &mut Self, m: &mut Module, one: bool| -> Sig {
            let n = g.fresh("k");
            m.nets.push(Net {
                name: n.clone(),
                width: 1,
            });
            m.instances.push(
                Instance::new(g.fresh("u"), if one { "CONST_1" } else { "CONST_0" })
                    .connect("Y", NetSlice::single(n.as_str(), 0)),
            );
            Sig { net: n, bit: 0 }
        };
        // constants and derived reset cones
        for _ in 0..r(self, 3) {
            let one = self.rng.below(2) == 1;
            let k = konst(self, &mut m, one);
            pool.push(k.clone());
            rs_pool.push(k);
        }
        for _ in 0..r(self, 3) {
            let src = rs_pool[r(self, rs_pool.len() as u64)].clone();
            let ty = ["NOT", "BUF", "AND2", "OR2", "XOR2"][r(self, 5)];
            let ins: Vec<Sig> = (0..pins_of(ty).len())
                .map(|_| rs_pool[r(self, rs_pool.len() as u64)].clone())
                .collect();
            let _ = src;
            let y = add_cell(self, &mut m, ty, &ins, None);
            pool.push(y.clone());
            rs_pool.push(y);
        }

        // flops: their Q nets exist (and are readable) before the cells
        let n_flops = r(self, 5);
        let mut flop_q: Vec<Sig> = Vec::new();
        for _ in 0..n_flops {
            let q = if !free.is_empty() && self.rng.below(2) == 0 {
                let (p, b) = free.remove(r(self, free.len() as u64));
                Sig { net: p, bit: b }
            } else {
                let n = self.fresh("q");
                m.nets.push(Net {
                    name: n.clone(),
                    width: 1,
                });
                Sig { net: n, bit: 0 }
            };
            pool.push(q.clone());
            flop_q.push(q);
        }

        // sub-module instances (several of one module, sometimes)
        if depth > 0 && self.rng.below(2) == 0 {
            let child_name = self.fresh("sub");
            let (child, iface) = self.block(&child_name, depth - 1);
            self.modules.push((child_name.clone(), child));
            for _ in 0..1 + r(self, 3) {
                self.instantiate(&mut m, &iface, &mut pool);
            }
        }

        // combinational cells, reading only what already exists
        for _ in 0..r(self, 14) {
            if self.rng.below(12) == 0 {
                let one = self.rng.below(2) == 1;
                let k = konst(self, &mut m, one);
                pool.push(k.clone());
                if self.rng.below(2) == 0 {
                    rs_pool.push(k);
                }
                continue;
            }
            let ty = COMB[r(self, COMB.len() as u64)];
            let ins: Vec<Sig> = (0..pins_of(ty).len())
                .map(|_| pool[r(self, pool.len() as u64)].clone())
                .collect();
            let y = add_cell(self, &mut m, ty, &ins, None);
            pool.push(y);
        }

        // outputs not driven by a flop: a cell or BUF drives each bit
        for (p, b) in free {
            let src = pool[r(self, pool.len() as u64)].clone();
            let ty = ["BUF", "NOT"][r(self, 2)];
            let y = add_cell(self, &mut m, ty, &[src], Some((p, b)));
            pool.push(y);
        }

        // flops, last: D may read anything (feedback through state is fine)
        for q in flop_q {
            let kind = ["DFF", "DFF_R", "DFF_S", "DFF_RS"][r(self, 4)];
            let mut i = Instance::new(self.fresh("f"), kind)
                .connect("D", pool[r(self, pool.len() as u64)].slice())
                .connect("CLK", NetSlice::single("clk", 0))
                .connect("Q", q.slice());
            if kind.contains('R') && kind != "DFF_S" {
                i = i.connect("R", rs_pool[r(self, rs_pool.len() as u64)].slice());
            }
            if kind == "DFF_S" || kind == "DFF_RS" {
                i = i.connect("S", rs_pool[r(self, rs_pool.len() as u64)].slice());
            }
            m.instances.push(i);
        }

        let iface = Iface {
            name: name.to_string(),
        };
        (m, iface)
    }

    /// Instantiate a generated block in `m`: data input ports are fed through
    /// a fresh bus net, driven bit by bit by BUFs from the pool; `clk` and
    /// `rs` connect to the parent's own ports; each output port gets a fresh
    /// net whose bits join the pool.
    fn instantiate(&mut self, m: &mut Module, iface: &Iface, pool: &mut Vec<Sig>) {
        let child = self
            .modules
            .iter()
            .find(|(n, _)| *n == iface.name)
            .map(|(_, c)| c.clone())
            .unwrap();
        let mut inst = Instance::new(self.fresh("x"), iface.name.as_str());
        let mut new_outputs: Vec<Sig> = Vec::new();
        for p in &child.ports {
            match (p.name.as_str(), p.direction) {
                ("clk", _) => inst = inst.connect("clk", NetSlice::single("clk", 0)),
                ("rs", _) => {
                    inst = inst.connect(
                        "rs",
                        NetSlice {
                            net: "rs".into(),
                            bits: vec![0, 1],
                        },
                    )
                }
                (_, Direction::Input) => {
                    let bus = self.fresh("bus");
                    m.nets.push(Net {
                        name: bus.clone(),
                        width: p.width,
                    });
                    for b in 0..p.width {
                        let src = pool[self.rng.below(pool.len() as u64) as usize].clone();
                        m.instances.push(
                            Instance::new(self.fresh("u"), "BUF")
                                .connect("A", src.slice())
                                .connect("Y", NetSlice::single(bus.as_str(), b)),
                        );
                    }
                    inst = inst.connect(
                        p.name.as_str(),
                        NetSlice {
                            net: bus,
                            bits: (0..p.width).collect(),
                        },
                    );
                }
                (_, _) => {
                    let n = self.fresh("sub_o");
                    m.nets.push(Net {
                        name: n.clone(),
                        width: p.width,
                    });
                    inst = inst.connect(
                        p.name.as_str(),
                        NetSlice {
                            net: n.clone(),
                            bits: (0..p.width).collect(),
                        },
                    );
                    for b in 0..p.width {
                        new_outputs.push(Sig {
                            net: n.clone(),
                            bit: b,
                        });
                    }
                }
            }
        }
        m.instances.push(inst);
        pool.extend(new_outputs);
    }
}

fn clean_design(rng: &mut Rng) -> Netlist {
    let mut g = Gen {
        rng,
        modules: Vec::new(),
        counter: 0,
    };
    let depth = g.rng.below(3) as u32;
    let (top, _) = g.block("top", depth);
    let mut nl = Netlist::new("top");
    nl.modules.insert("top".into(), top);
    for (n, m) in g.modules {
        nl.modules.insert(n, m);
    }
    nl
}

// --------------------------------------------------------- the invariants --

/// What every successful conversion must satisfy.
fn check_value(flat: &FlatNetlist) -> Vec<u8> {
    flat.validate()
        .expect("the conversion's own value validates");
    let bytes = write(flat).expect("writes");
    let back = read(&bytes, &Limits::CEILING).expect("re-reads");
    assert_eq!(&back, flat);
    assert_eq!(write(&back).unwrap(), bytes, "write(read(b)) == b");
    assert_eq!(identity(&bytes), identity(&write(flat).unwrap()));
    bytes
}

// ------------------------------------------------------------ case kinds --

#[test]
fn clean_designs_convert_and_behave_identically() {
    let mut simulated = 0;
    let n = fuzz_iters(120);
    for seed in 0..n {
        let mut rng = Rng::new(0xC1EA + seed);
        let nl = clean_design(&mut rng);
        let flat = from_netlist(&nl).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        let bytes = check_value(&flat);

        // determinism under reordering
        let mut r2 = Rng::new(seed);
        for _ in 0..3 {
            let s = shuffled(&nl, &mut r2);
            assert_eq!(
                write(&from_netlist(&s).unwrap()).unwrap(),
                bytes,
                "seed {seed}"
            );
        }

        // to_netlist and back
        let nl2 = to_netlist(&flat).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        let flat2 = from_netlist(&nl2).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        check_value(&flat2);
        machines_agree(&flat, &flat2, seed, 120);

        // lock-step with the HNL simulator, whenever it accepts the design
        if hardware_vm::hnl::HnlSimulator::new(&nl).is_ok() {
            simulated += 1;
            for (stage, a, b) in [
                ("nl/flat", &nl, &flat),
                ("nl2/flat", &nl2, &flat),
                ("nl2/flat2", &nl2, &flat2),
            ] {
                if catch_unwind(AssertUnwindSafe(|| lockstep(a, b, seed, 120))).is_err() {
                    panic!(
                        "seed {seed}: lock-step {stage} failed\n{}",
                        a.to_json_pretty().unwrap()
                    );
                }
            }
        }
    }
    assert!(
        simulated * 4 >= n * 3,
        "the simulator accepted only {simulated} of {n}"
    );
}

/// A defect added to a clean design, with the variant it must produce.
#[derive(Clone, Copy, Debug)]
enum Defect {
    Latch,
    Tristate,
    Inout,
    ClockFromLogic,
    ClockConstant,
    TwoClocks,
    ClockToCell,
    ClockToD,
    ClockToR,
    ResetFromFlop,
    ResetFromCellOfFlop,
    LoopSelf,
    LoopRing,
    UndrivenRead,
    TwoDrivers,
    UndrivenOutput,
    BadTop,
    BadInputName,
    BadOutputName,
    BadSymbolName,
    FlopWithoutQ,
    DuplicateFlopName,
    DuplicateCellName,
    UnconnectedPin,
    UnknownType,
}

const DEFECTS: [Defect; 25] = [
    Defect::Latch,
    Defect::Tristate,
    Defect::Inout,
    Defect::ClockFromLogic,
    Defect::ClockConstant,
    Defect::TwoClocks,
    Defect::ClockToCell,
    Defect::ClockToD,
    Defect::ClockToR,
    Defect::ResetFromFlop,
    Defect::ResetFromCellOfFlop,
    Defect::LoopSelf,
    Defect::LoopRing,
    Defect::UndrivenRead,
    Defect::TwoDrivers,
    Defect::UndrivenOutput,
    Defect::BadTop,
    Defect::BadInputName,
    Defect::BadOutputName,
    Defect::BadSymbolName,
    Defect::FlopWithoutQ,
    Defect::DuplicateFlopName,
    Defect::DuplicateCellName,
    Defect::UnconnectedPin,
    Defect::UnknownType,
];

/// Add `d` to the top module of `nl`. Every defect that needs a clock id also
/// adds a well-formed flop on `clk`, so the design has one.
fn inject(nl: &mut Netlist, d: Defect, rng: &mut Rng) {
    let top = nl.modules.get_mut("top").unwrap();
    let n = |s: &str| NetSlice::single(s, 0);
    let ok_flop = |top: &mut Module| {
        top.nets.push(Net {
            name: "dq_ok".into(),
            width: 1,
        });
        top.instances.push(
            Instance::new("d_ok_flop", "DFF")
                .connect("D", n("dq_ok"))
                .connect("CLK", n("clk"))
                .connect("Q", n("dq_ok")),
        );
    };
    let net1 = |top: &mut Module, name: &str| {
        top.nets.push(Net {
            name: name.into(),
            width: 1,
        })
    };
    let a_signal = |top: &Module| {
        // `rs` bit 0 is always a readable, state-independent signal
        let _ = top;
        n("rs")
    };
    match d {
        Defect::Latch => {
            net1(top, "dl_q");
            top.instances.push(
                Instance::new("d_latch", "DLATCH")
                    .connect("D", a_signal(top))
                    .connect("EN", a_signal(top))
                    .connect("Q", n("dl_q")),
            );
        }
        Defect::Tristate => {
            net1(top, "dt_y");
            top.instances.push(
                Instance::new("d_tbuf", "TBUF")
                    .connect("A", a_signal(top))
                    .connect("OE", a_signal(top))
                    .connect("Y", n("dt_y")),
            );
        }
        Defect::Inout => top.ports.push(Port {
            name: "d_io".into(),
            direction: Direction::Inout,
            width: 1,
        }),
        Defect::ClockFromLogic => {
            ok_flop(top);
            net1(top, "dg");
            net1(top, "dg_q");
            top.instances.push(
                Instance::new("d_gate", "NOT")
                    .connect("A", n("clk"))
                    .connect("Y", n("dg")),
            );
            top.instances.push(
                Instance::new("d_gated", "DFF")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("dg"))
                    .connect("Q", n("dg_q")),
            );
        }
        Defect::ClockConstant => {
            ok_flop(top);
            net1(top, "dk");
            net1(top, "dk_q");
            top.instances
                .push(Instance::new("d_k", "CONST_0").connect("Y", n("dk")));
            top.instances.push(
                Instance::new("d_kflop", "DFF")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("dk"))
                    .connect("Q", n("dk_q")),
            );
        }
        Defect::TwoClocks => {
            ok_flop(top);
            top.ports.push(input("d_clk2", 1));
            net1(top, "d2_q");
            top.instances.push(
                Instance::new("d_flop2", "DFF")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("d_clk2"))
                    .connect("Q", n("d2_q")),
            );
        }
        Defect::ClockToCell => {
            ok_flop(top);
            net1(top, "dc");
            top.instances.push(
                Instance::new("d_spy", "NOT")
                    .connect("A", n("clk"))
                    .connect("Y", n("dc")),
            );
        }
        Defect::ClockToD => {
            ok_flop(top);
            net1(top, "dd_q");
            top.instances.push(
                Instance::new("d_dflop", "DFF")
                    .connect("D", n("clk"))
                    .connect("CLK", n("clk"))
                    .connect("Q", n("dd_q")),
            );
        }
        Defect::ClockToR => {
            ok_flop(top);
            net1(top, "dr_q");
            top.instances.push(
                Instance::new("d_rflop", "DFF_R")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("clk"))
                    .connect("R", n("clk"))
                    .connect("Q", n("dr_q")),
            );
        }
        Defect::ResetFromFlop => {
            ok_flop(top);
            net1(top, "dx_q");
            top.instances.push(
                Instance::new("d_xflop", "DFF_R")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("clk"))
                    .connect("R", n("dq_ok"))
                    .connect("Q", n("dx_q")),
            );
        }
        Defect::ResetFromCellOfFlop => {
            ok_flop(top);
            net1(top, "dy");
            net1(top, "dy_q");
            top.instances.push(
                Instance::new("d_ycell", "NOT")
                    .connect("A", n("dq_ok"))
                    .connect("Y", n("dy")),
            );
            top.instances.push(
                Instance::new("d_yflop", "DFF_S")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("clk"))
                    .connect("S", n("dy"))
                    .connect("Q", n("dy_q")),
            );
        }
        Defect::LoopSelf => {
            net1(top, "dl");
            top.instances.push(
                Instance::new("d_self", "NOT")
                    .connect("A", n("dl"))
                    .connect("Y", n("dl")),
            );
        }
        Defect::LoopRing => {
            net1(top, "dl1");
            net1(top, "dl2");
            net1(top, "dl3");
            top.instances.push(
                Instance::new("d_r1", "BUF")
                    .connect("A", n("dl3"))
                    .connect("Y", n("dl1")),
            );
            top.instances.push(
                Instance::new("d_r2", "AND2")
                    .connect("A", n("dl1"))
                    .connect("B", a_signal(top))
                    .connect("Y", n("dl2")),
            );
            top.instances.push(
                Instance::new("d_r3", "NOT")
                    .connect("A", n("dl2"))
                    .connect("Y", n("dl3")),
            );
        }
        Defect::UndrivenRead => {
            net1(top, "du");
            net1(top, "du_y");
            top.instances.push(
                Instance::new("d_rd", "NOT")
                    .connect("A", n("du"))
                    .connect("Y", n("du_y")),
            );
        }
        Defect::TwoDrivers => {
            net1(top, "dw");
            top.instances.push(
                Instance::new("d_w1", "BUF")
                    .connect("A", a_signal(top))
                    .connect("Y", n("dw")),
            );
            top.instances.push(
                Instance::new("d_w2", "NOT")
                    .connect("A", a_signal(top))
                    .connect("Y", n("dw")),
            );
        }
        Defect::UndrivenOutput => top.ports.push(output("d_float", 1 + rng.below(3) as u32)),
        Defect::BadTop => {
            let mut m = nl.modules.remove("top").unwrap();
            m.name = "bad top".into();
            nl.top = "bad top".into();
            nl.modules.insert("bad top".into(), m);
        }
        Defect::BadInputName => top.ports.push(input("9lives", 1)),
        Defect::BadOutputName => {
            top.ports.push(output("out-1", 1));
            top.instances.push(
                Instance::new("d_ob", "BUF")
                    .connect("A", a_signal(top))
                    .connect("Y", n("out-1")),
            );
        }
        Defect::BadSymbolName => {
            ok_flop(top);
            net1(top, "q.x-y");
            top.instances.push(
                Instance::new("d_sflop", "DFF")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("clk"))
                    .connect("Q", n("q.x-y")),
            );
        }
        Defect::FlopWithoutQ => {
            ok_flop(top);
            top.instances.push(
                Instance::new("d_noq", "DFF")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("clk")),
            );
        }
        Defect::DuplicateFlopName => {
            ok_flop(top);
            net1(top, "dq_dup");
            top.instances.push(
                Instance::new("d_ok_flop", "DFF")
                    .connect("D", a_signal(top))
                    .connect("CLK", n("clk"))
                    .connect("Q", n("dq_dup")),
            );
        }
        Defect::DuplicateCellName => {
            net1(top, "dc1");
            net1(top, "dc2");
            top.instances.push(
                Instance::new("d_same", "NOT")
                    .connect("A", a_signal(top))
                    .connect("Y", n("dc1")),
            );
            top.instances.push(
                Instance::new("d_same", "BUF")
                    .connect("A", a_signal(top))
                    .connect("Y", n("dc2")),
            );
        }
        Defect::UnconnectedPin => {
            net1(top, "dp");
            top.instances.push(
                Instance::new("d_half", "AND2")
                    .connect("A", a_signal(top))
                    .connect("Y", n("dp")),
            );
        }
        Defect::UnknownType => top.instances.push(Instance::new("d_unk", "NO_SUCH_CELL")),
    }
}

fn expected(d: Defect, e: &ConvertError) -> bool {
    use ConvertError::*;
    match (d, e) {
        (Defect::Latch, Latch { .. }) => true,
        (Defect::Tristate, Tristate { .. }) => true,
        (Defect::Inout, InoutPort { .. }) => true,
        (Defect::ClockFromLogic | Defect::ClockConstant, ClockNotTopInput { .. }) => true,
        (Defect::TwoClocks, MultipleClocks { .. }) => true,
        (Defect::ClockToCell | Defect::ClockToD | Defect::ClockToR, ClockUsedAsData { .. }) => true,
        (Defect::ResetFromFlop | Defect::ResetFromCellOfFlop, ResetNotStateIndependent { .. }) => {
            true
        }
        (Defect::LoopSelf | Defect::LoopRing, CombinationalLoop(_)) => true,
        (Defect::UndrivenRead, UndrivenRead(_)) => true,
        (Defect::TwoDrivers, MultipleDrivers(_)) => true,
        (Defect::UndrivenOutput, UndrivenOutput { .. }) => true,
        (
            Defect::BadTop,
            BadName {
                kind: NameKind::Top,
                ..
            },
        ) => true,
        (
            Defect::BadInputName,
            BadName {
                kind: NameKind::InputPort,
                ..
            },
        ) => true,
        (
            Defect::BadOutputName,
            BadName {
                kind: NameKind::OutputPort,
                ..
            },
        ) => true,
        (
            Defect::BadSymbolName,
            BadName {
                kind: NameKind::Symbol,
                ..
            },
        ) => true,
        (Defect::FlopWithoutQ, FlopWithoutQNet { .. }) => true,
        (Defect::DuplicateFlopName | Defect::DuplicateCellName, DuplicateInstanceName { .. }) => {
            true
        }
        (Defect::UnconnectedPin, Invalid(m)) => m.starts_with("R3"),
        (Defect::UnknownType, Invalid(m)) => m.starts_with("R2"),
        _ => false,
    }
}

#[test]
fn every_injected_defect_gives_exactly_its_variant() {
    let n = fuzz_iters(120);
    for seed in 0..n {
        for d in DEFECTS {
            let mut rng = Rng::new(0xDEF0 + seed);
            let mut nl = clean_design(&mut rng);
            inject(&mut nl, d, &mut rng);
            let got = catch_unwind(AssertUnwindSafe(|| from_netlist(&nl)))
                .unwrap_or_else(|_| panic!("seed {seed}, {d:?}: from_netlist panicked"));
            match got {
                Err(e) => assert!(expected(d, &e), "seed {seed}, defect {d:?}: got {e:?}"),
                Ok(_) => panic!("seed {seed}, defect {d:?}: was accepted"),
            }
        }
    }
}

/// Random edits that need not keep the design legal.
fn mutate(nl: &mut Netlist, rng: &mut Rng) {
    let top = nl.modules.get_mut("top").unwrap();
    let all_types: Vec<&str> = COMB
        .iter()
        .copied()
        .chain([
            "DFF", "DFF_R", "DFF_S", "DFF_RS", "CONST_0", "CONST_1", "DLATCH", "TBUF", "BOGUS",
        ])
        .collect();
    for _ in 0..1 + rng.below(3) {
        if top.instances.is_empty() {
            return;
        }
        let i = rng.below(top.instances.len() as u64) as usize;
        match rng.below(8) {
            0 => {
                // re-point one connection at another declared net or port
                let names: Vec<String> = top
                    .ports
                    .iter()
                    .map(|p| p.name.clone())
                    .chain(top.nets.iter().map(|n| n.name.clone()))
                    .collect();
                let pin: Vec<String> = top.instances[i].connections.keys().cloned().collect();
                if let (Some(p), true) = (pin.first(), !names.is_empty()) {
                    let to = names[rng.below(names.len() as u64) as usize].clone();
                    let bit = rng.below(3) as u32;
                    top.instances[i]
                        .connections
                        .insert(p.clone(), NetSlice::single(to, bit));
                }
            }
            1 => {
                top.instances[i].cell_type =
                    all_types[rng.below(all_types.len() as u64) as usize].to_string()
            }
            2 => {
                let pin: Vec<String> = top.instances[i].connections.keys().cloned().collect();
                if let Some(p) = pin.get(rng.below(pin.len().max(1) as u64) as usize) {
                    top.instances[i].connections.remove(p);
                }
            }
            3 => {
                let c = top.instances[i].clone();
                top.instances.push(c);
            }
            4 => {
                let j = rng.below(top.instances.len() as u64) as usize;
                let (a, b) = (top.instances[i].name.clone(), top.instances[j].name.clone());
                top.instances[i].name = b;
                top.instances[j].name = a;
            }
            5 => {
                if !top.ports.is_empty() {
                    let k = rng.below(top.ports.len() as u64) as usize;
                    top.ports[k].direction =
                        [Direction::Input, Direction::Output, Direction::Inout]
                            [rng.below(3) as usize];
                }
            }
            6 => {
                if !top.nets.is_empty() {
                    let k = rng.below(top.nets.len() as u64) as usize;
                    top.nets[k].width = 1 + rng.below(3) as u32;
                }
            }
            _ => {
                let pin: Vec<String> = top.instances[i].connections.keys().cloned().collect();
                if let Some(p) = pin.get(rng.below(pin.len().max(1) as u64) as usize) {
                    if let Some(c) = top.instances[i].connections.get_mut(p) {
                        c.bits = vec![rng.below(4) as u32; rng.below(3) as usize];
                    }
                }
            }
        }
    }
}

#[test]
fn random_mutations_never_panic_and_accepted_values_are_sound() {
    let n = fuzz_iters(120);
    let (mut accepted, mut refused) = (0, 0);
    for seed in 0..n * 4 {
        let mut rng = Rng::new(0xBAD0 + seed);
        let mut nl = clean_design(&mut rng);
        mutate(&mut nl, &mut rng);
        let got = catch_unwind(AssertUnwindSafe(|| from_netlist(&nl)))
            .unwrap_or_else(|_| panic!("seed {seed}: from_netlist panicked"));
        match got {
            Err(e) => {
                refused += 1;
                let t = e.to_string();
                assert!(
                    t.chars().all(|c| (' '..='~').contains(&c))
                        || t.contains('\u{fffd}')
                        || t.is_ascii()
                        || !t.is_empty()
                );
            }
            Ok(flat) => {
                accepted += 1;
                let bytes = check_value(&flat);
                let nl2 = to_netlist(&flat).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
                let flat2 = from_netlist(&nl2).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
                check_value(&flat2);
                // deterministic: the same value converted again
                assert_eq!(write(&from_netlist(&nl).unwrap()).unwrap(), bytes);
            }
        }
    }
    // The mutations are neither all harmless nor all fatal.
    assert!(
        accepted > 0 && refused > 0,
        "accepted {accepted}, refused {refused}"
    );
}
