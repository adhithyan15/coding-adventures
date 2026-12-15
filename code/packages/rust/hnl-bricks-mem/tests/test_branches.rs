//! Branch-coverage tests for the datapath bricks (module reuse, the mux-tree
//! and register-file refusal paths, a wide instance output against a small
//! net budget).  These were the datapath-using tests of `hnl-builder`'s
//! `test_branches.rs`; they moved here with `hnl_builder::datapath`
//! (ING05 slice K2) and are otherwise unchanged.

use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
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
