//! # Mutation sanity: a one-cell change must change the text and the read-back
//!
//! If the writer ignored a cell kind (or a pin) the read-back tests would
//! still pass for *that* netlist, because both sides would agree on the wrong
//! thing. These tests flip one element of a netlist at a time and require:
//!
//! 1. the emitted text changes;
//! 2. the read-back of the mutated text equals the **mutated** netlist and
//!    differs from the original (the HNLF identity differs).

mod common;

use common::{all_cells, all_flops, ident, ingot4_top, read_back};
use hnl_flat::{CellKind, FlatNetlist, FlopKind};
use hnl_verilog::write_verilog;

/// Check the three properties for `mutated` against `original`.
fn assert_detected(original: &FlatNetlist, mutated: &FlatNetlist, what: &str) {
    mutated
        .validate()
        .unwrap_or_else(|e| panic!("{what}: invalid mutant {e}"));
    let a = write_verilog(original).unwrap();
    let b = write_verilog(mutated).unwrap();
    assert_ne!(a, b, "{what}: the text did not change");
    let back = read_back(&b).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(&back, mutated, "{what}: read-back lost the mutation");
    assert_ne!(ident(&back), ident(original), "{what}: identity unchanged");
}

/// Another kind with the same arity.
fn sibling(kind: CellKind) -> CellKind {
    use CellKind::*;
    match kind {
        Buf => Not,
        Not => Buf,
        And2 => Nand2,
        And3 => Nand3,
        And4 => Nand4,
        Or2 => Nor2,
        Or3 => Nor3,
        Or4 => Nor4,
        Nand2 => And2,
        Nand3 => And3,
        Nand4 => And4,
        Nor2 => Or2,
        Nor3 => Or3,
        Nor4 => Or4,
        Xor2 => Xnor2,
        Xor3 => Xnor3,
        Xnor2 => Xor2,
        Xnor3 => Xor3,
        Mux2 => Xor3,
    }
}

#[test]
fn flipping_any_one_cell_kind_is_detected() {
    let base = all_cells();
    for j in 0..base.cells.len() {
        let mut m = base.clone();
        m.cells[j].kind = sibling(m.cells[j].kind);
        assert_detected(&base, &m, &format!("cell {j} {:?}", base.cells[j].kind));
    }
}

#[test]
fn and_versus_or_versus_xor_are_all_distinguished() {
    let base = all_cells();
    let and2 = CellKind::ALL
        .iter()
        .position(|&k| k == CellKind::And2)
        .unwrap();
    for other in [
        CellKind::Or2,
        CellKind::Xor2,
        CellKind::Nand2,
        CellKind::Xnor2,
        CellKind::Nor2,
    ] {
        let mut m = base.clone();
        m.cells[and2].kind = other;
        assert_detected(&base, &m, &format!("AND2 -> {other:?}"));
    }
}

#[test]
fn swapping_the_mux_pins_is_detected() {
    // MUX2 pins are A B S. Swapping A and B inverts the function; swapping
    // B and S is a different circuit again.
    let base = all_cells();
    let mux = CellKind::ALL
        .iter()
        .position(|&k| k == CellKind::Mux2)
        .unwrap();
    for (i, j) in [(0, 1), (1, 2), (0, 2)] {
        let mut m = base.clone();
        m.cells[mux].ins.swap(i, j);
        assert_detected(&base, &m, &format!("MUX2 swap {i}<->{j}"));
    }
}

#[test]
fn moving_one_input_pin_is_detected() {
    let base = all_cells();
    for j in 0..base.cells.len() {
        let mut m = base.clone();
        let last = m.cells[j].ins.len() - 1;
        // x@0..x@3 are ids 4..=7: move the last pin to an id it does not use.
        let old = m.cells[j].ins[last];
        m.cells[j].ins[last] = if old == 7 { 3 } else { 7 };
        assert_detected(&base, &m, &format!("cell {j} pin"));
    }
}

#[test]
fn changing_any_one_flop_kind_is_detected() {
    let base = all_flops();
    for k in 0..base.flops.len() {
        for target in FlopKind::ALL {
            if target == base.flops[k].kind {
                continue;
            }
            let mut m = base.clone();
            let f = &mut m.flops[k];
            f.kind = target;
            // Give the new kind exactly the pins it needs.
            f.r = target
                .has_r()
                .then(|| base.flops[k].r.or(base.flops[k].s).unwrap_or(3));
            f.s = target
                .has_s()
                .then(|| base.flops[k].s.or(base.flops[k].r).unwrap_or(4));
            assert_detected(
                &base,
                &m,
                &format!("flop {k} {:?} -> {target:?}", base.flops[k].kind),
            );
        }
    }
}

#[test]
fn swapping_reset_and_set_on_a_dff_rs_is_detected() {
    let base = all_flops();
    let mut m = base.clone();
    // Flop 3 is DFF_RS with R = rst (3) and S = set (4).
    assert_eq!(m.flops[3].kind, FlopKind::DffRs);
    let f = &mut m.flops[3];
    std::mem::swap(&mut f.r, &mut f.s);
    assert_detected(&base, &m, "R <-> S");
}

#[test]
fn changing_d_or_the_symbol_or_an_output_bit_is_detected() {
    let base = all_flops();
    let mut m = base.clone();
    m.flops[0].d = 4;
    assert_detected(&base, &m, "D pin");
    let mut m = base.clone();
    m.symbols[0].name = "r".into();
    assert_detected(&base, &m, "symbol name");
    let mut m = base.clone();
    m.outputs[0].bits.swap(0, 1);
    assert_detected(&base, &m, "output bit order");
    let mut m = base.clone();
    m.top = "other".into();
    assert_detected(&base, &m, "top name");
}

#[test]
fn flipping_one_cell_of_the_ingot4_top_is_detected() {
    let base = ingot4_top(8);
    let j = base
        .cells
        .iter()
        .position(|c| c.kind == CellKind::And2)
        .unwrap();
    let mut m = base.clone();
    m.cells[j].kind = CellKind::Or2;
    assert_detected(&base, &m, "ingot4 AND2 -> OR2");
}
