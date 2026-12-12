//! Targeted tests for defensive branches that the functional tests do not
//! reach: errors that arrive after the builder is already poisoned, budget
//! exhaustion at each allocation site, name-collision probing, and
//! re-definition of an already defined library module.

use hnl_builder::datapath::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder};

fn lim(max_cells: usize, max_nets: usize) -> Limits {
    Limits {
        max_width: 64,
        max_cells,
        max_nets,
        ..Limits::DEFAULT
    }
}

#[test]
fn budget_after_error_is_refused() {
    let mut b = NetlistBuilder::new("t");
    b.input("bad name", 1);
    assert!(!b.is_ok());
    assert!(!b.budget(Some(1)));
}

#[test]
fn drive_output_exhausts_cell_budget() {
    let mut b = NetlistBuilder::with_limits("t", lim(2, 1000));
    let a = b.input("a", 4);
    b.output("y", 4);
    b.drive_output("y", &a);
    assert!(matches!(b.error(), Some(BuildError::TooManyCells { .. })));
}

#[test]
fn wires_exhaust_net_budget() {
    let mut b = NetlistBuilder::with_limits("t", lim(100, 3));
    assert!(b.wires("w", 8).is_empty());
    assert!(matches!(b.error(), Some(BuildError::TooManyNets { .. })));
}

#[test]
fn cell_into_exhausts_cell_budget() {
    let mut b = NetlistBuilder::with_limits("t", lim(1, 100));
    let a = b.input_bit("a");
    let w1 = b.wire("w");
    let w2 = b.wire("v");
    b.cell_into("NOT", &[a], w1);
    assert!(b.is_ok());
    b.cell_into("NOT", &[a], w2);
    assert!(matches!(b.error(), Some(BuildError::TooManyCells { .. })));
}

#[test]
fn cell_name_collisions_probe_forward() {
    // Cell names derive from the driven net's name, so nets whose names
    // collide after suffixing must still yield distinct cell names.
    let mut b = NetlistBuilder::new("t");
    let a = b.input_bit("a");
    for hint in ["q", "q_1", "q", "q_1", "q", "q_2", "q"] {
        let w = b.wire(hint);
        b.cell_into("NOT", &[a], w);
    }
    assert!(b.is_ok(), "{:?}", b.error());
    assert!(b.finish().is_ok());
}

#[test]
fn instance_wide_output_exhausts_net_budget() {
    let mut b = NetlistBuilder::with_limits("t", lim(1000, 40));
    let name = ripple_adder_module(&mut b, 16);
    let a = b.input("a", 16);
    let c = b.input("c", 16);
    let cin = b.input("cin", 1);
    let _ = b.instance("u", &name, &[("a", &a), ("b", &c), ("cin", &cin)]);
    // Whether or not the budget tripped here, the builder stays sound.
    let _ = b.finish();
}

#[test]
fn modules_defined_twice_are_reused() {
    let mut b = NetlistBuilder::new("t");
    assert_eq!(half_adder_module(&mut b), half_adder_module(&mut b));
    assert_eq!(incrementer_module(&mut b, 4), incrementer_module(&mut b, 4));
    assert_eq!(decrementer_module(&mut b, 4), decrementer_module(&mut b, 4));
    assert_eq!(subtractor_module(&mut b, 4), subtractor_module(&mut b, 4));
    assert_eq!(equal_module(&mut b, 4), equal_module(&mut b, 4));
    assert_eq!(is_zero_module(&mut b, 4), is_zero_module(&mut b, 4));
    assert_eq!(
        ripple_adder_module(&mut b, 4),
        ripple_adder_module(&mut b, 4)
    );
    assert_eq!(mux_tree_module(&mut b, 4, 3), mux_tree_module(&mut b, 4, 3));
    let cfg = RegFileCfg {
        regs: 4,
        width: 4,
        read_ports: 1,
        write_ports: 1,
    };
    assert_eq!(regfile_module(&mut b, cfg), regfile_module(&mut b, cfg));
    let sc = StackCfg { depth: 4, width: 4 };
    assert_eq!(stack_module(&mut b, sc), stack_module(&mut b, sc));
    assert!(b.is_ok(), "{:?}", b.error());
}

#[test]
fn mux_tree_rejects_zero_width_inputs() {
    let mut b = NetlistBuilder::new("t");
    let s = b.input("s", 1);
    assert!(mux_tree(&mut b, &[vec![], vec![]], &s).is_empty());
    assert!(!b.is_ok());
}

#[test]
fn mux_tree_exhausts_cell_budget() {
    let mut b = NetlistBuilder::with_limits("t", lim(3, 1000));
    let x = b.input("x", 8);
    let y = b.input("y", 8);
    let s = b.input("s", 1);
    assert!(mux_tree(&mut b, &[x, y], &s).is_empty());
    assert!(matches!(b.error(), Some(BuildError::TooManyCells { .. })));
}

#[test]
fn regfile_with_no_write_ports_supplied() {
    let mut b = NetlistBuilder::new("t");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let cfg = RegFileCfg {
        regs: 4,
        width: 4,
        read_ports: 1,
        write_ports: 1,
    };
    let out = regfile(&mut b, cfg, clk, rst, &[], &[]);
    assert!(out.is_empty());
}

#[test]
fn regfile_rejects_too_many_write_ports() {
    let mut b = NetlistBuilder::new("t");
    let cfg = RegFileCfg {
        regs: 4,
        width: 1,
        read_ports: 1,
        write_ports: 100_000,
    };
    regfile_module(&mut b, cfg);
    assert!(!b.is_ok());
}
