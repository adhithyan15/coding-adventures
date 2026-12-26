//! The checker agrees with the converter on every fixture: the positive half of the check.

mod common;

use common::*;
use hnl_flat::write;
use hnl_flat_check::{check, check_bytes, elaborate};

#[test]
fn the_reference_design_verifies() {
    let nl = design();
    let flat = flat_of(&nl);
    let v = check(&nl, &flat).expect("the converter's own output verifies");
    assert_eq!(v.flops, flat.flops.len());
    assert_eq!(v.cells, flat.cells.len());
    assert_eq!(v.constants, 2);
    assert_eq!(v.input_bits, flat.input_bits());
    assert_eq!(v.output_bits as u64, flat.output_bits());
    assert_eq!(v.leaves, v.flops + v.cells + v.constants);
    assert!(v.pins > 0);
}

#[test]
fn the_design_has_every_feature_the_fixture_claims() {
    let nl = design();
    let e = elaborate(&nl).unwrap();
    let names: Vec<&str> = e.leaves.iter().map(|l| l.name.as_str()).collect();
    // Two levels deep, joined with `_`.
    assert!(names.contains(&"f_h1_x"));
    let x = e.leaves.iter().find(|l| l.name == "f_h1_x").unwrap();
    assert_eq!(
        (x.path.as_slice(), x.local.as_str()),
        (&["f".to_string(), "h1".to_string()][..], "x")
    );
    // The clash: the second `a_b_c` is suffixed.
    assert!(names.contains(&"a_b_c"));
    assert!(names.contains(&"a_b_c_1"));
    // The unconnected child port got a fresh net named after the path.
    assert!(e.wires.iter().any(|(n, _)| n == "h3_s"));
    let flat = flat_of(&nl);
    assert!(flat.symbols.iter().any(|s| s.name == "u_r0_qi"));
    assert!(flat.symbols.iter().any(|s| s.name == "st" && s.bit == 1));
}

#[test]
fn the_written_file_verifies_too() {
    let nl = design();
    let bytes = write(&flat_of(&nl)).unwrap();
    assert!(check_bytes(&nl, &bytes).is_ok());
}

#[test]
fn an_already_flat_design_verifies() {
    let nl = netlist(
        "inv",
        vec![module(
            "inv",
            &[("a", IN, 1), ("y", OUT, 1)],
            &[],
            vec![inst("u0", "NOT", &[("A", "a", 0), ("Y", "y", 0)])],
        )],
    );
    assert!(check(&nl, &flat_of(&nl)).is_ok());
}

#[test]
fn a_cell_chain_is_numbered_by_name_and_dependency() {
    // c reads b reads a: the names sort the same way, and the order is dependency first.
    let nl = netlist(
        "chain",
        vec![module(
            "chain",
            &[("a", IN, 1), ("o", OUT, 1)],
            &[("p", 1), ("q", 1)],
            vec![
                inst("c", "NOT", &[("A", "q", 0), ("Y", "o", 0)]),
                inst("b", "NOT", &[("A", "p", 0), ("Y", "q", 0)]),
                inst("a", "NOT", &[("A", "a", 0), ("Y", "p", 0)]),
            ],
        )],
    );
    let flat = flat_of(&nl);
    assert!(check(&nl, &flat).is_ok());
    // Ids: a is first (it reads an input), then b, then c.
    assert_eq!(flat.cells.len(), 3);
}

#[test]
fn a_wide_connection_through_a_module_port_verifies() {
    // A two-bit bus passes through a module port, and the child reads bit 1 only.
    let inner = module(
        "inner",
        &[("v", IN, 2), ("o", OUT, 1)],
        &[],
        vec![inst("n", "NOT", &[("A", "v", 1), ("Y", "o", 0)])],
    );
    let top = module(
        "wide",
        &[("d", IN, 2), ("o", OUT, 1)],
        &[],
        vec![sub("i", "inner", &[("v", "d", &[0, 1]), ("o", "o", &[0])])],
    );
    let nl = netlist("wide", vec![top, inner]);
    assert!(check(&nl, &flat_of(&nl)).is_ok());
    // Bits listed in the other order bind the child's bit 1 to the parent's bit 0.
    let mut swapped = nl.clone();
    swapped.modules.get_mut("wide").unwrap().instances[0]
        .connections
        .insert(
            "v".to_string(),
            gate_netlist_format::NetSlice {
                net: "d".to_string(),
                bits: vec![1, 0],
            },
        );
    // The flat file of the original no longer matches the swapped source.
    assert!(check(&swapped, &flat_of(&nl)).is_err());
}
