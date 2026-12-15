//! End to end: builder -> `flatten()` -> `validate()` -> JSON round trip ->
//! `hardware_vm::hnl` simulation.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator;
use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{Bus, NetlistBuilder};

/// A small hierarchical "CPU-ish" design: a 3-deep call stack and a program
/// counter, both as sub-modules, sharing one top.
fn design() -> Netlist {
    let mut b = NetlistBuilder::new("mini");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let call = b.input("call", 1)[0];
    let ret = b.input("ret", 1)[0];
    let target = b.input("target", 6);
    let zero = b.konst(false);
    let one = b.konst(true);
    // The PC counts when neither calling nor returning; on call it pushes pc+1.
    let pc = b.wires("pc", 6);
    let (pc1, _) = incrementer_inst(&mut b, "u_pc_inc", &pc, one);
    let stk = stack_inst(
        &mut b,
        "u_stack",
        StackCfg { depth: 3, width: 6 },
        call,
        zero,
        &pc1,
        clk,
        rst,
    );
    let _ = ret;
    // next pc: call -> target, otherwise pc+1
    let next = b.mux_bus(&pc1, &target, call);
    b.dff_r_bus_into(&next, clk, rst, &pc);
    b.output_bus("pc", &pc);
    b.output_bus("ret_addr", &stk.top);
    b.finish().unwrap()
}

#[test]
fn builder_flatten_validate_json_simulate() {
    let nl = design();
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
    assert!(nl.modules.len() > 1);

    let flat = nl.flatten().unwrap();
    assert_eq!(flat.modules.len(), 1);
    assert!(flat.validate().ok());

    // JSON round trip of both the hierarchical and the flat netlist.
    for n in [&nl, &flat] {
        let json = n.to_json().unwrap();
        let back = Netlist::from_json(&json).unwrap();
        assert_eq!(&back, n);
        assert!(back.validate().ok());
    }

    // Simulate the netlist read back from JSON.
    let back = Netlist::from_json(&nl.to_json().unwrap()).unwrap();
    let mut s = HnlSimulator::new(&back).unwrap();
    s.set_input("target", 0).unwrap();
    for expect in 1..=5u64 {
        s.tick("clk").unwrap();
        assert_eq!(s.read("pc").unwrap(), expect);
    }
    // call: jump to 40, the return address (pc+1 = 6) is pushed.
    s.set_input("target", 40).unwrap();
    s.set_input("call", 1).unwrap();
    s.tick("clk").unwrap();
    s.set_input("call", 0).unwrap();
    assert_eq!(s.read("pc").unwrap(), 40);
    assert_eq!(s.read("ret_addr").unwrap(), 6);
}

#[test]
fn hierarchical_and_flattened_simulate_identically() {
    let nl = design();
    let flat = nl.flatten().unwrap();
    let ins = [("rst", 1), ("call", 1), ("ret", 1), ("target", 6)];
    equiv_check(&nl, &flat, &ins, &["pc", "ret_addr"], true, 500, 77);
}

#[test]
fn readme_counter_example() {
    let mut b = NetlistBuilder::new("counter4");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let en = b.input("en", 1)[0];
    let load = b.konst(false);
    let zero: Bus = b.konst_bus(0, 4);
    let (q, _carry) = up_counter(&mut b, &zero, load, en, clk, rst);
    b.output_bus("q", &q);
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok());
    let mut s = HnlSimulator::new(&nl).unwrap();
    s.set_input("en", 1).unwrap();
    for i in 1..=18u64 {
        s.tick("clk").unwrap();
        assert_eq!(s.read("q").unwrap(), i % 16);
    }
}
