//! Helpers for the `hnl` conversion tests: a terse way to hand-write HNL
//! modules, designs from `hnl-builder`, the lock-step comparison of the two
//! independent implementations of the cycle semantics (this crate's
//! `Machine` against `hardware-vm`'s `HnlSimulator`), and a shuffler that
//! rebuilds a netlist with every order the HNL format leaves free changed.
#![cfg(feature = "hnl")]
#![allow(dead_code)]

use super::common::Rng;
use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};
use hardware_vm::hnl::HnlSimulator;
use hnl_flat::{FlatNetlist, Machine};
use std::collections::HashMap;

// ------------------------------------------------------ hand-written HNL --

/// A top-level port.
pub fn port(name: &str, dir: Direction, width: u32) -> Port {
    Port {
        name: name.to_string(),
        direction: dir,
        width,
    }
}

pub fn input(name: &str, width: u32) -> Port {
    port(name, Direction::Input, width)
}

pub fn output(name: &str, width: u32) -> Port {
    port(name, Direction::Output, width)
}

pub fn net(name: &str, width: u32) -> Net {
    Net {
        name: name.to_string(),
        width,
    }
}

/// `inst("u0", "XOR2", &[("A", "q", 0), ("B", "en", 0), ("Y", "d0", 0)])`.
pub fn inst(name: &str, ty: &str, pins: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(pin, n, bit) in pins {
        i = i.connect(pin, NetSlice::single(n, bit));
    }
    i
}

/// A one-module netlist called `name` (also its top).
pub fn one_module(name: &str, ports: Vec<Port>, nets: Vec<Net>, insts: Vec<Instance>) -> Netlist {
    let mut m = Module::new(name);
    m.ports = ports;
    m.nets = nets;
    m.instances = insts;
    let mut nl = Netlist::new(name);
    nl.modules.insert(name.to_string(), m);
    nl
}

/// The design of spec 2.2, written the way the spec describes it: flops
/// `ff0`/`ff1`, cells `u0` (d0), `u1` (t), `u2` (d1).
pub fn spec_counter_hnl() -> Netlist {
    one_module(
        "counter2",
        vec![
            input("clk", 1),
            input("rst", 1),
            input("en", 1),
            output("q", 2),
        ],
        vec![net("d0", 1), net("t", 1), net("d1", 1)],
        vec![
            inst(
                "ff0",
                "DFF_R",
                &[
                    ("D", "d0", 0),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("Q", "q", 0),
                ],
            ),
            inst(
                "ff1",
                "DFF_R",
                &[
                    ("D", "d1", 0),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("Q", "q", 1),
                ],
            ),
            inst(
                "u0",
                "XOR2",
                &[("A", "q", 0), ("B", "en", 0), ("Y", "d0", 0)],
            ),
            inst(
                "u1",
                "AND2",
                &[("A", "q", 0), ("B", "en", 0), ("Y", "t", 0)],
            ),
            inst(
                "u2",
                "XOR2",
                &[("A", "q", 1), ("B", "t", 0), ("Y", "d1", 0)],
            ),
        ],
    )
}

/// Flops with R and S of every kind. R and S are state-independent but not
/// bare inputs: `NOT nrst`, `rs[0] AND 1`, `rs[1] OR 0`, a constant 0, and
/// plain ports.
///
/// `lockstep` writes input ports one at a time, so the R and S cones of one
/// flop must read the same input port (here the 2-bit `rs`): otherwise the
/// moment between two writes is a valuation the atomic `Machine` input never
/// has, and a sticky asynchronous set or reset could latch in the simulator
/// alone.
pub fn rs_flops_hnl() -> Netlist {
    let nets: Vec<Net> = [
        "nr", "one", "zero", "ra", "so", "x0", "x1", "x2", "x3", "x4", "x5",
    ]
    .iter()
    .map(|n| net(n, 1))
    .collect();
    one_module(
        "rs",
        vec![
            input("clk", 1),
            input("rst", 1),
            input("nrst", 1),
            input("set", 1),
            input("rs", 2),
            input("d", 2),
            output("q", 6),
        ],
        nets,
        vec![
            inst("k1", "CONST_1", &[("Y", "one", 0)]),
            inst("k0", "CONST_0", &[("Y", "zero", 0)]),
            inst("inv", "NOT", &[("A", "nrst", 0), ("Y", "nr", 0)]),
            inst(
                "ra",
                "AND2",
                &[("A", "rs", 0), ("B", "one", 0), ("Y", "ra", 0)],
            ),
            inst(
                "so",
                "OR2",
                &[("A", "rs", 1), ("B", "zero", 0), ("Y", "so", 0)],
            ),
            // data: each flop loads something that depends on state
            inst(
                "g0",
                "XOR2",
                &[("A", "q", 0), ("B", "d", 0), ("Y", "x0", 0)],
            ),
            inst(
                "g1",
                "XNOR2",
                &[("A", "q", 1), ("B", "d", 1), ("Y", "x1", 0)],
            ),
            inst(
                "g2",
                "NAND2",
                &[("A", "q", 0), ("B", "q", 2), ("Y", "x2", 0)],
            ),
            inst(
                "g3",
                "NOR2",
                &[("A", "q", 3), ("B", "d", 0), ("Y", "x3", 0)],
            ),
            inst(
                "g4",
                "MUX2",
                &[("A", "q", 3), ("B", "q", 1), ("S", "d", 1), ("Y", "x4", 0)],
            ),
            inst(
                "g5",
                "XOR3",
                &[("A", "q", 4), ("B", "q", 5), ("C", "d", 0), ("Y", "x5", 0)],
            ),
            // f0: R = rs[0] AND 1, S = rs[1] OR 0       (DFF_RS, derived)
            inst(
                "f0",
                "DFF_RS",
                &[
                    ("D", "x0", 0),
                    ("CLK", "clk", 0),
                    ("R", "ra", 0),
                    ("S", "so", 0),
                    ("Q", "q", 0),
                ],
            ),
            // f1: S = set                               (DFF_S)
            inst(
                "f1",
                "DFF_S",
                &[
                    ("D", "x1", 0),
                    ("CLK", "clk", 0),
                    ("S", "set", 0),
                    ("Q", "q", 1),
                ],
            ),
            // f2: R = NOT nrst                          (DFF_R, derived)
            inst(
                "f2",
                "DFF_R",
                &[
                    ("D", "x2", 0),
                    ("CLK", "clk", 0),
                    ("R", "nr", 0),
                    ("Q", "q", 2),
                ],
            ),
            // f3: R tied to constant 0                  (DFF_R that never resets)
            inst(
                "f3",
                "DFF_R",
                &[
                    ("D", "x3", 0),
                    ("CLK", "clk", 0),
                    ("R", "zero", 0),
                    ("Q", "q", 3),
                ],
            ),
            // f4: R = rs[0], S = rs[1]                  (DFF_RS, reset beats set)
            inst(
                "f4",
                "DFF_RS",
                &[
                    ("D", "x4", 0),
                    ("CLK", "clk", 0),
                    ("R", "rs", 0),
                    ("S", "rs", 1),
                    ("Q", "q", 4),
                ],
            ),
            // f5: R = rst                               (DFF_R)
            inst(
                "f5",
                "DFF_R",
                &[
                    ("D", "x5", 0),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("Q", "q", 5),
                ],
            ),
        ],
    )
}

/// The clock is one bit of a 3-bit input port that also carries data
/// (`ctl[0]` = clock, `ctl[1]` = enable, `ctl[2]` = data).
pub fn clock_in_a_bus_hnl() -> Netlist {
    one_module(
        "bus_clk",
        vec![input("ctl", 3), input("rst", 1), output("q", 2)],
        vec![net("t", 1), net("n", 1)],
        vec![
            inst(
                "g0",
                "AND2",
                &[("A", "ctl", 1), ("B", "q", 0), ("Y", "t", 0)],
            ),
            inst(
                "g1",
                "XOR2",
                &[("A", "t", 0), ("B", "ctl", 2), ("Y", "n", 0)],
            ),
            inst(
                "ff0",
                "DFF_R",
                &[
                    ("D", "n", 0),
                    ("CLK", "ctl", 0),
                    ("R", "rst", 0),
                    ("Q", "q", 0),
                ],
            ),
            inst(
                "ff1",
                "DFF_R",
                &[
                    ("D", "q", 0),
                    ("CLK", "ctl", 0),
                    ("R", "rst", 0),
                    ("Q", "q", 1),
                ],
            ),
        ],
    )
}

// ---------------------------------------------------- builder designs --

pub mod designs {
    use gate_netlist_format::Netlist;
    use hnl_bricks_comb::*;
    use hnl_bricks_mem::*;
    use hnl_builder::NetlistBuilder;

    /// 4-bit counter with load, enable and asynchronous reset, inline.
    pub fn counter() -> Netlist {
        let mut b = NetlistBuilder::new("counter4");
        let clk = b.input("clk", 1)[0];
        let rst = b.input("rst", 1)[0];
        let en = b.input("en", 1)[0];
        let load = b.input("load", 1)[0];
        let lv = b.input("lv", 4);
        let (q, carry) = up_counter(&mut b, &lv, load, en, clk, rst);
        b.output_bus("q", &q);
        b.output_sig("carry", carry);
        b.finish().expect("counter builds")
    }

    /// Several instances of one sub-module (`register_w4`) and of another,
    /// nested one level deeper (`up_counter_w3` contains an incrementer
    /// module's worth of cells).
    pub fn hierarchy() -> Netlist {
        let mut b = NetlistBuilder::new("hier");
        let clk = b.input("clk", 1)[0];
        let rst = b.input("rst", 1)[0];
        let we = b.input("we", 2);
        let d = b.input("d", 4);
        let r0 = register_inst(&mut b, "u_r0", &d, we[0], clk, rst);
        let r1 = register_inst(&mut b, "u_r1", &r0, we[1], clk, rst);
        let r2 = register_inst(&mut b, "u_r2", &r1, we[0], clk, rst);
        let load = b.konst(false);
        let zero = b.konst_bus(0, 3);
        let (c0, _) = up_counter_inst(&mut b, "u_c0", &zero, load, we[1], clk, rst);
        let (c1, carry) = up_counter_inst(&mut b, "u_c1", &zero, load, we[0], clk, rst);
        b.output_bus("r1", &r1);
        b.output_bus("r2", &r2);
        b.output_bus("c0", &c0);
        b.output_bus("c1", &c1);
        b.output_sig("carry", carry);
        b.finish().expect("hierarchy builds")
    }

    /// A 4 x 3 register file with two read ports and one write port.
    pub fn register_file() -> Netlist {
        let mut b = NetlistBuilder::new("rf");
        let clk = b.input("clk", 1)[0];
        let rst = b.input("rst", 1)[0];
        let we = b.input("we", 1)[0];
        let waddr = b.input("waddr", 2);
        let wdata = b.input("wdata", 3);
        let ra0 = b.input("ra0", 2);
        let ra1 = b.input("ra1", 2);
        let cfg = RegFileCfg {
            regs: 4,
            width: 3,
            read_ports: 2,
            write_ports: 1,
        };
        let reads = regfile(
            &mut b,
            cfg,
            clk,
            rst,
            &[WritePort {
                we,
                addr: waddr,
                data: wdata,
            }],
            &[ra0, ra1],
        );
        b.output_bus("rd0", &reads[0]);
        b.output_bus("rd1", &reads[1]);
        b.finish().expect("regfile builds")
    }

    /// Constants feeding logic, an output that is a constant, an output that
    /// is an input, and a chain of BUFs (kept, never optimised away).
    pub fn constants_and_bufs() -> Netlist {
        let mut b = NetlistBuilder::new("consts");
        let clk = b.input("clk", 1)[0];
        let a = b.input("a", 1)[0];
        let one = b.konst(true);
        let zero = b.konst(false);
        let x = b.and(a, one); // a & 1
        let y = b.or(a, zero); // a | 0
        let mut chain = b.xor(x, y); // always 0
        for _ in 0..5 {
            chain = b.buf(chain);
        }
        let q = b.dff(a, clk);
        b.output_sig("k1", one);
        b.output_sig("k0", zero);
        b.output_sig("pass", a);
        b.output_sig("chain", chain);
        b.output_sig("q", q);
        b.finish().expect("constants build")
    }
}

// ------------------------------------------------------------ lock-step --

/// One random input bit. Reset-like ports are asserted rarely (one cycle in
/// six), so state is exercised between resets; `nrst` is active low.
fn draw_bit(name: &str, rng: &mut Rng) -> bool {
    if name.starts_with("rst") || name.starts_with("reset") || name.starts_with("rs") {
        rng.below(6) == 0
    } else if name.starts_with("nrst") {
        rng.below(6) != 0
    } else {
        rng.below(2) == 1
    }
}

/// Draw one input valuation for `flat`: one bool per input id in id order.
/// The clock bit (if any) is false.
fn draw_inputs(flat: &FlatNetlist, rng: &mut Rng) -> Vec<bool> {
    let clock = flat.clock_id();
    let mut u = Vec::new();
    let mut id = 2u32;
    for p in &flat.inputs {
        for _ in 0..p.width {
            u.push(Some(id) != clock && draw_bit(&p.name, rng));
            id += 1;
        }
    }
    u
}

/// Drive an `HnlSimulator` with `u` (clock low) for every port, in port
/// order; the clock-bearing port last, as a rising edge if `rise`.
fn apply(sim: &mut HnlSimulator, flat: &FlatNetlist, u: &[bool], rise: bool) {
    let clock = flat.clock_id();
    let mut id = 2u32;
    let mut clock_port: Option<(usize, Vec<bool>)> = None;
    let mut offset = 0usize;
    for (pi, p) in flat.inputs.iter().enumerate() {
        let w = p.width as usize;
        let mut lanes = u[offset..offset + w].to_vec();
        let holds_clock = clock.is_some_and(|c| c >= id && c < id + p.width);
        if holds_clock {
            let bit = (clock.unwrap() - id) as usize;
            lanes[bit] = rise;
            clock_port = Some((pi, lanes));
        } else {
            sim.set_input_lanes(&p.name, &lanes).expect("set input");
        }
        offset += w;
        id += p.width;
    }
    // The clock-bearing port is written after every other port, so the edge
    // samples the final valuation `u` (spec 1.5).
    if let Some((pi, lanes)) = clock_port {
        sim.set_input_lanes(&flat.inputs[pi].name, &lanes)
            .expect("set clock port");
    }
}

fn sim_outputs(sim: &HnlSimulator, flat: &FlatNetlist) -> Vec<bool> {
    let mut out = Vec::new();
    for p in &flat.outputs {
        out.extend(sim.read_lanes(&p.name).expect("read output"));
    }
    out
}

/// Run `cycles` cycles of random inputs through the HNL simulator (built
/// from `nl`) and this crate's `Machine` (built from `flat`), and require
/// identical outputs before and after every rising edge.
///
/// `flat` and `nl` must have the same input ports. R and S cones of the
/// designs under test depend on one input port at most, so writing the ports
/// one at a time cannot expose a transient the atomic `Machine` input does
/// not have.
pub fn lockstep(nl: &gate_netlist_format::Netlist, flat: &FlatNetlist, seed: u64, cycles: usize) {
    let mut sim = HnlSimulator::new(nl).expect("simulator accepts the netlist");
    let mut m = Machine::new(flat).expect("machine accepts the value");
    // Power-up. The format defines no initial state, and the two models
    // start differently: `Machine` begins at Q = 0 and applies R and S only
    // when the first input valuation arrives, while `HnlSimulator` powers up
    // at 0 and then *settles under all-zero inputs*, so a flop whose R or S
    // is asserted at u = 0 (for example `S = NOT rst`) is already set or
    // reset. Lock-step therefore starts the Machine from the simulator's own
    // state. `from_netlist` orders flops by flattened instance name, and the
    // simulator reports those same names, so sorting them bytewise gives the
    // HNLF flop order.
    let mut start: Vec<(String, bool)> = sim
        .flop_names()
        .iter()
        .map(|n| n.to_string())
        .zip(sim.state())
        .collect();
    start.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let q: Vec<bool> = start.iter().map(|x| x.1).collect();
    m.set_state(&q).expect("one state bit per flop");
    let mut rng = Rng::new(seed);
    for cycle in 0..cycles {
        let u = draw_inputs(flat, &mut rng);
        apply(&mut sim, flat, &u, false);
        assert_eq!(
            sim_outputs(&sim, flat),
            m.outputs(&u).unwrap(),
            "outputs differ before the edge, cycle {cycle}, input {u:?}"
        );
        if flat.clock_id().is_some() {
            m.step(&u).unwrap();
            apply(&mut sim, flat, &u, true);
            assert_eq!(
                sim_outputs(&sim, flat),
                m.outputs(&u).unwrap(),
                "outputs differ after the edge, cycle {cycle}, input {u:?}"
            );
            apply(&mut sim, flat, &u, false);
        }
    }
}

/// Two `FlatNetlist`s with identical input and output port shapes agree on
/// every output for `cycles` random cycles (both start at state 0).
pub fn machines_agree(a: &FlatNetlist, b: &FlatNetlist, seed: u64, cycles: usize) {
    assert_eq!(a.inputs, b.inputs, "input ports differ");
    assert_eq!(a.clock_id(), b.clock_id(), "clock inputs differ");
    assert_eq!(
        a.outputs
            .iter()
            .map(|p| (&p.name, p.bits.len()))
            .collect::<Vec<_>>(),
        b.outputs
            .iter()
            .map(|p| (&p.name, p.bits.len()))
            .collect::<Vec<_>>(),
        "output ports differ"
    );
    let mut ma = Machine::new(a).unwrap();
    let mut mb = Machine::new(b).unwrap();
    let mut rng = Rng::new(seed);
    for cycle in 0..cycles {
        let u = draw_inputs(a, &mut rng);
        assert_eq!(
            ma.outputs(&u).unwrap(),
            mb.outputs(&u).unwrap(),
            "outputs differ before the edge, cycle {cycle}"
        );
        ma.step(&u).unwrap();
        mb.step(&u).unwrap();
    }
}

// ------------------------------------------------------------- shuffling --

fn shuffle<T>(v: &mut [T], rng: &mut Rng) {
    for i in (1..v.len()).rev() {
        let j = rng.below(i as u64 + 1) as usize;
        v.swap(i, j);
    }
}

fn rebuilt<V: Clone>(m: &HashMap<String, V>, rng: &mut Rng) -> HashMap<String, V> {
    let mut entries: Vec<(String, V)> = m.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    shuffle(&mut entries, rng);
    let mut out = HashMap::new();
    for (k, v) in entries {
        out.insert(k, v);
    }
    out
}

/// The same netlist with every order HNL leaves free changed: module order
/// (the `modules` map is rebuilt in a different insertion order), net and
/// instance order inside every module, and the insertion order of every
/// connection and parameter map. **Port order is kept**: it is part of the
/// design (it fixes the input ids).
pub fn shuffled(nl: &Netlist, rng: &mut Rng) -> Netlist {
    let mut out = nl.clone();
    let mut mods: Vec<(String, Module)> = nl
        .modules
        .iter()
        .map(|(k, m)| {
            let mut m = m.clone();
            shuffle(&mut m.nets, rng);
            shuffle(&mut m.instances, rng);
            for i in &mut m.instances {
                i.connections = rebuilt(&i.connections, rng);
                i.parameters = rebuilt(&i.parameters, rng);
            }
            (k.clone(), m)
        })
        .collect();
    shuffle(&mut mods, rng);
    out.modules = HashMap::new();
    for (k, m) in mods {
        out.modules.insert(k, m);
    }
    out
}
