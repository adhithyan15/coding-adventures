//! Shared helpers for the hostile-input, fuzz and integration tests.
//!
//! Each `tests/*.rs` file is its own crate, so helpers live here and are
//! pulled in with `mod common;`.  Not every test file uses every helper.
#![allow(dead_code)]

use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};

/// `g("u1", "AND2", &[("A", "a", 0), ...])`: an instance with 1-bit pins.
pub fn g(name: &str, ty: &str, pins: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(p, n, b) in pins {
        i = i.connect(p, NetSlice::single(n, b));
    }
    i
}

pub fn input(name: &str, w: u32) -> Port {
    Port::new(name, Direction::Input, w)
}

pub fn output(name: &str, w: u32) -> Port {
    Port::new(name, Direction::Output, w)
}

pub fn module(name: &str, ports: Vec<Port>, nets: Vec<Net>, instances: Vec<Instance>) -> Module {
    let mut m = Module::new(name);
    m.ports = ports;
    m.nets = nets;
    m.instances = instances;
    m
}

pub fn netlist(top: Module) -> Netlist {
    let mut nl = Netlist::new(top.name.clone());
    nl.modules.insert(top.name.clone(), top);
    nl
}

/// 4-bit counter: 4 x DFF_R + gate incrementer.  Ports: clk, rst, q[4].
pub fn counter() -> Netlist {
    let nets = vec![Net::new("d", 4), Net::new("c1", 1), Net::new("c2", 1)];
    let mut inst = Vec::new();
    for i in 0..4 {
        inst.push(g(
            &format!("ff{i}"),
            "DFF_R",
            &[
                ("D", "d", i),
                ("CLK", "clk", 0),
                ("R", "rst", 0),
                ("Q", "q", i),
            ],
        ));
    }
    inst.push(g("i0", "NOT", &[("A", "q", 0), ("Y", "d", 0)]));
    inst.push(g(
        "i1",
        "XOR2",
        &[("A", "q", 1), ("B", "q", 0), ("Y", "d", 1)],
    ));
    inst.push(g(
        "a1",
        "AND2",
        &[("A", "q", 1), ("B", "q", 0), ("Y", "c1", 0)],
    ));
    inst.push(g(
        "i2",
        "XOR2",
        &[("A", "q", 2), ("B", "c1", 0), ("Y", "d", 2)],
    ));
    inst.push(g(
        "a2",
        "AND3",
        &[("A", "q", 2), ("B", "q", 1), ("C", "q", 0), ("Y", "c2", 0)],
    ));
    inst.push(g(
        "i3",
        "XOR2",
        &[("A", "q", 3), ("B", "c2", 0), ("Y", "d", 3)],
    ));
    netlist(module(
        "counter",
        vec![input("clk", 1), input("rst", 1), output("q", 4)],
        nets,
        inst,
    ))
}

/// A chain of `n` NOT gates from input `a` to output `y`:
/// `a -> NOT -> w0 -> NOT -> w1 ... -> y`.  Cells are listed in REVERSE of
/// dependency order so levelization has real work to do.
pub fn not_chain(n: usize) -> Netlist {
    assert!(n >= 1);
    let wire = |i: usize| -> (String, u32) {
        if i == n {
            ("y".to_string(), 0)
        } else {
            (format!("w{i}"), 0)
        }
    };
    let mut nets = Vec::new();
    for i in 1..n {
        nets.push(Net::new(format!("w{i}"), 1));
    }
    let mut inst = Vec::with_capacity(n);
    for i in (1..=n).rev() {
        let (src, _) = if i == 1 {
            ("a".to_string(), 0)
        } else {
            wire(i - 1)
        };
        let (dst, _) = wire(i);
        inst.push(g(
            &format!("n{i}"),
            "NOT",
            &[("A", &src, 0), ("Y", &dst, 0)],
        ));
    }
    netlist(module(
        "chain",
        vec![input("a", 1), output("y", 1)],
        nets,
        inst,
    ))
}

/// `n` asynchronously-set flops in a chain, listed in REVERSE order: flop
/// `i` is set by `Q[i-1]` (flop 0 by input `go`).  Raising `go` sets flop 0;
/// because the settle loop visits flops in listed order, each pass
/// propagates exactly one link, so settling takes `n` passes: the worst
/// case for the async fixed-point loop.
pub fn async_chain(n: usize) -> Netlist {
    // Each link is its own 1-bit net `q{i}`, not one n-bit bus. The format
    // caps a single net or port at MAX_WIDTH (4,096) bits, and the settle
    // budget tests need chains longer than that. The last link drives the
    // 1-bit output port `last`.
    assert!(n >= 1);
    let mut inst = Vec::new();
    let mut nets = Vec::new();
    for i in (0..n).rev() {
        let s_net = if i == 0 {
            "go".to_string()
        } else {
            format!("q{}", i - 1)
        };
        let q_net = if i == n - 1 {
            "last".to_string()
        } else {
            format!("q{i}")
        };
        if i != n - 1 {
            nets.push(Net::new(&q_net, 1));
        }
        inst.push(g(
            &format!("f{i}"),
            "DFF_S",
            &[
                ("D", "d", 0),
                ("CLK", "clk", 0),
                ("S", &s_net, 0),
                ("Q", &q_net, 0),
            ],
        ));
    }
    netlist(module(
        "chain",
        vec![
            input("clk", 1),
            input("d", 1),
            input("go", 1),
            output("last", 1),
        ],
        nets,
        inst,
    ))
}

/// splitmix64: tiny, fast, fully deterministic.  No dependency, no entropy.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}
