//! Name generation: generated wire and cell names never collide with each
//! other or with caller-chosen port names, and the new error variants
//! render usefully.

use hnl_builder::{BuildError, NetlistBuilder};

#[test]
fn generated_wire_names_skip_existing_port_names() {
    let mut b = NetlistBuilder::new("t");
    let _ = b.input("w_0", 1);
    let w = b.wire("w"); // would have been w_0
    assert!(b.is_ok());
    let a = b.input_bit("a");
    b.cell_into("NOT", &[a], w);
    b.output_sig("y", w);
    let nl = b.finish().expect("valid");
    let m = &nl.modules["t"];
    assert!(m.ports.iter().any(|p| p.name == "w_0"));
    // The wire became output port bit `y`; no net or port is called twice.
    let mut names: Vec<&str> = m.ports.iter().map(|p| p.name.as_str()).collect();
    names.extend(m.nets.iter().map(|n| n.name.as_str()));
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
}

#[test]
fn a_port_named_like_an_already_generated_wire_is_a_duplicate() {
    let mut b = NetlistBuilder::new("t");
    let _ = b.wire("w"); // w_0
    let _ = b.wire("w"); // w_1
    let _ = b.input("w_1", 1);
    assert!(matches!(b.error(), Some(BuildError::DuplicateName(n)) if n == "w_1"));
}

#[test]
fn a_port_named_like_a_not_yet_generated_wire_is_fine() {
    let mut b = NetlistBuilder::new("t");
    let _ = b.wire("w"); // w_0
    let _ = b.input("w_7", 1); // 7 >= counter: not generated yet
    let _ = b.input("w_01", 1); // non-canonical: never generated
    let _ = b.input("w_x", 1);
    let _ = b.input("plain", 1);
    assert!(b.is_ok(), "{:?}", b.error());
    // ... and the later wires skip w_7.
    for _ in 0..10 {
        let _ = b.wire("w");
    }
    assert!(b.is_ok());
}

#[test]
fn cell_name_collision_between_a_bit_and_a_net_is_resolved() {
    // Instance output `x_n_0` is 2 bits wide; its bit 1 is driven by cell
    // `u_x_n_0_1`.  A later 1-bit wire is also called `x_n_0_1`.
    let mut b = NetlistBuilder::new("top");
    b.define_module("m", |m| m.output("n", 2));
    let o = b.instance("x", "m", &[]);
    let n = b.out_bus(&o, "n");
    let a = b.input_bit("a");
    b.cell_into("NOT", &[a], n[1]);
    let _ = b.wire("x_n_0"); // x_n_0_0
    let w = b.wire("x_n_0"); // x_n_0_1
    b.cell_into("NOT", &[a], w);
    assert!(b.is_ok(), "{:?}", b.error());
}

#[test]
fn cell_into_rejects_a_foreign_output_wire() {
    let mut other = NetlistBuilder::new("other");
    let w = other.input_bit("w");
    let mut b = NetlistBuilder::new("top");
    let a = b.input_bit("a");
    b.cell_into("NOT", &[a], w);
    assert!(matches!(b.error(), Some(BuildError::ForeignSignal)));
}

#[test]
fn new_error_variants_display() {
    let msgs = [
        BuildError::ReservedName("BUF".into()).to_string(),
        BuildError::TooManyTotalBits { limit: 7 }.to_string(),
        BuildError::TooMuchStorage { limit: 9 }.to_string(),
        BuildError::Invalid("R9: x".into()).to_string(),
    ];
    assert!(msgs[0].contains("BUF"));
    assert!(msgs[1].contains('7'));
    assert!(msgs[2].contains('9'));
    assert!(msgs[3].contains("R9"));
}

#[test]
fn cell_name_probe_skips_a_name_that_is_also_taken() {
    // `u_a_1` is taken by a cell on net `a_1`; two cells on net `a` then
    // need `u_a`, skip the taken `u_a_1`, and settle on `u_a_2`.
    let mut b = NetlistBuilder::new("t");
    let x = b.input_bit("x");
    let a1 = b.input_bit("a_1");
    let a = b.input_bit("a");
    b.cell_into("NOT", &[x], a1);
    b.cell_into("NOT", &[x], a);
    b.cell_into("NOT", &[x], a);
    assert!(b.is_ok(), "{:?}", b.error());
}

#[test]
fn a_port_name_ending_in_an_underscore_is_not_a_generated_name() {
    let mut b = NetlistBuilder::new("t");
    let _ = b.wire("w");
    let _ = b.input("w_", 1);
    assert!(b.is_ok());
}
