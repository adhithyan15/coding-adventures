//! Targeted tests for defensive branches that the functional tests do not
//! reach: errors that arrive after the builder is already poisoned, budget
//! exhaustion at each allocation site, name-collision probing, and
//! re-definition of an already defined library module.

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
