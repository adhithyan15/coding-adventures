//! Builder-only workloads written from plain gates.
//!
//! Before ING05 slice K2 several builder tests (budgets, iterative generation,
//! module reuse, hierarchy against flattening) used `hnl_builder::datapath`
//! blocks as their workload.  Those blocks moved to `hnl-bricks-comb` and
//! `hnl-bricks-mem`, which this crate cannot depend on, so the same behaviours
//! are exercised here with gates written out by hand.  The brick-level
//! versions live in `hnl-bricks-mem/tests`.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator;
use hnl_builder::{BuildError, Bus, Limits, NetlistBuilder, Sig};

fn lim(max_cells: usize, max_nets: usize) -> Limits {
    Limits {
        max_width: 64,
        max_cells,
        max_nets,
        ..Limits::DEFAULT
    }
}

/// `a + b + cin`, written as a ripple of XOR / AND / OR gates.
fn ripple(b: &mut NetlistBuilder, a: &Bus, x: &Bus, cin: Sig) -> (Bus, Sig) {
    let mut carry = cin;
    let mut sum = Vec::new();
    for (&p, &q) in a.iter().zip(x) {
        let t = b.xor(p, q);
        sum.push(b.xor(t, carry));
        let g = b.and(p, q);
        let pc = b.and(t, carry);
        carry = b.or(g, pc);
    }
    (sum, carry)
}

/// A mux chain: `inputs[i]` is chosen when `sel == i` (the last wins beyond).
fn mux_chain(b: &mut NetlistBuilder, inputs: &[Bus], sel: &Bus) -> Bus {
    let mut level: Vec<Bus> = inputs.to_vec();
    for &s in sel {
        let mut next = Vec::new();
        for pair in level.chunks(2) {
            next.push(match pair {
                [x, y] => b.mux_bus(x, y, s),
                [x] => x.clone(),
                _ => Vec::new(),
            });
        }
        level = next;
    }
    level.into_iter().next().unwrap_or_default()
}

fn adder_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("add_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let a = m.input("a", w);
            let x = m.input("b", w);
            let cin = m.input("cin", 1)[0];
            let (s, co) = ripple(m, &a, &x, cin);
            m.output_bus("sum", &s);
            m.output_sig("cout", co);
        });
    });
    name
}

#[test]
fn generators_are_iterative_at_large_width() {
    // A 4096-bit ripple and a 4095-deep mux chain build on a default
    // test-thread stack: every generator is a loop over a bounded count.
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 4096);
    let x = b.input("b", 4096);
    let z = b.konst(false);
    let (s, _) = ripple(&mut b, &a, &x, z);
    assert_eq!(s.len(), 4096);
    let inputs: Vec<_> = (0..4096).map(|i| b.input(&format!("d{i}"), 1)).collect();
    let sel = b.input("sel", 12);
    let y = mux_chain(&mut b, &inputs, &sel);
    assert_eq!(y.len(), 1);
    assert!(b.finish().is_ok());
}

#[test]
fn a_cell_budget_stops_a_gate_workload() {
    let mut b = NetlistBuilder::with_limits("t", lim(3, 1000));
    let x = b.input("x", 8);
    let y = b.input("y", 8);
    let s = b.input("s", 1)[0];
    let _ = b.mux_bus(&x, &y, s);
    assert!(matches!(b.error(), Some(BuildError::TooManyCells { .. })));
}

#[test]
fn an_instance_with_wide_output_against_a_small_net_budget_stays_sound() {
    let mut b = NetlistBuilder::with_limits("t", lim(1000, 40));
    let name = adder_module(&mut b, 16);
    let a = b.input("a", 16);
    let c = b.input("c", 16);
    let cin = b.input("cin", 1);
    let _ = b.instance("u", &name, &[("a", &a), ("b", &c), ("cin", &cin)]);
    let _ = b.finish();
}

#[test]
fn modules_defined_twice_are_reused() {
    let mut b = NetlistBuilder::new("t");
    assert_eq!(adder_module(&mut b, 4), adder_module(&mut b, 4));
    assert_ne!(adder_module(&mut b, 4), adder_module(&mut b, 8));
    assert!(b.is_ok(), "{:?}", b.error());
}

fn design() -> Netlist {
    // top: two hierarchical 4-bit adders in series, plus an inline one.
    let mut b = NetlistBuilder::new("top");
    let name = adder_module(&mut b, 4);
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let c = b.input("c", 4);
    let z = b.konst_bus(0, 1);
    let o1 = b.instance("u1", &name, &[("a", &a), ("b", &x), ("cin", &z)]);
    let s1 = o1.get("sum").unwrap().clone();
    let o2 = b.instance("u2", &name, &[("a", &s1), ("b", &c), ("cin", &z)]);
    let s2 = o2.get("sum").unwrap().clone();
    b.output_bus("hier", &s2);
    let cin = b.konst(false);
    let (i1, _) = ripple(&mut b, &a, &x, cin);
    let (i2, _) = ripple(&mut b, &i1, &c, cin);
    b.output_bus("inline", &i2);
    b.finish().expect("design builds")
}

#[test]
fn builder_flatten_validate_json_simulate() {
    let nl = design();
    assert_valid(&nl);
    let flat = nl.flatten().unwrap();
    assert_eq!(flat.modules.len(), 1);
    let json = serde_json::to_string(&serde_json::to_value(&nl).unwrap()).unwrap();
    let back: Netlist = serde_json::from_str(&json).unwrap();
    assert_valid(&back);
    for (a, x, c) in [(1u64, 2, 3), (15, 15, 15), (9, 7, 0), (0, 0, 0)] {
        for n in [&nl, &flat, &back] {
            let mut s = HnlSimulator::new(n).unwrap();
            s.set_input("a", a).unwrap();
            s.set_input("b", x).unwrap();
            s.set_input("c", c).unwrap();
            let want = (a + x + c) & 15;
            assert_eq!(s.read("hier").unwrap(), want);
            assert_eq!(s.read("inline").unwrap(), want);
        }
    }
}
