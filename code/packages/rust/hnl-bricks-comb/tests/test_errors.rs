//! Refusal paths of the combinational bricks: mismatched widths, oversize
//! constants, ragged mux inputs, out-of-range decoder shapes and exhausted
//! budgets.  `hnl-bricks-mem/tests/hostile_*` also reach these, but coverage
//! is measured per crate, so this crate carries its own copy of the checks
//! (added by ING05 slice K2; the bricks themselves are unchanged).

use hnl_bricks_comb::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder};

fn fails(f: impl FnOnce(&mut NetlistBuilder)) -> BuildError {
    let mut b = NetlistBuilder::new("top");
    f(&mut b);
    b.finish().unwrap_err()
}

#[test]
fn mismatched_widths_are_refused() {
    assert!(matches!(
        fails(|b| {
            let a = b.input("a", 3);
            let c = b.input("c", 4);
            let z = b.konst(false);
            let (s, _) = ripple_adder(b, &a, &c, z);
            assert!(s.is_empty());
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let a = b.input("a", 3);
            let c = b.input("c", 4);
            equal(b, &a, &c);
        }),
        BuildError::WidthMismatch { .. }
    ));
}

#[test]
fn a_constant_that_does_not_fit_is_refused() {
    assert!(matches!(
        fails(|b| {
            let a = b.input("a", 2);
            equals_const(b, &a, 4);
        }),
        BuildError::BadParameter(_)
    ));
}

#[test]
fn mux_tree_shapes_are_refused() {
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 1);
            assert!(mux_tree(b, &[], &s).is_empty());
        }),
        BuildError::ZeroWidth(_)
    ));
    assert!(matches!(
        fails(|b| {
            let x = b.input("x", 2);
            let y = b.input("y", 3);
            let s = b.input("s", 1);
            mux_tree(b, &[x, y], &s);
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let x = b.input("x", 2);
            let y = b.input("y", 2);
            let s = b.input("s", 2);
            mux_tree(b, &[x, y], &s);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // Cell budget exhausted before any cell is built.
    let mut b = NetlistBuilder::with_limits(
        "t",
        Limits {
            max_cells: 3,
            ..Limits::DEFAULT
        },
    );
    let x = b.input("x", 8);
    let y = b.input("y", 8);
    let s = b.input("s", 1);
    assert!(mux_tree(&mut b, &[x, y], &s).is_empty());
    assert!(!b.is_ok());
    // Module and instance forms: a refused shape and an already failed builder.
    let mut b = NetlistBuilder::new("t");
    mux_tree_module(&mut b, 0, 0);
    assert!(!b.is_ok());
    let s = b.input("s", 1);
    assert!(mux_tree_inst(&mut b, "u", &[], &s).is_empty());
    let mut b = NetlistBuilder::with_limits(
        "t",
        Limits {
            max_cells: 3,
            ..Limits::DEFAULT
        },
    );
    mux_tree_module(&mut b, 4, 8);
    assert!(!b.is_ok());
}

#[test]
fn decoder_shapes_are_refused() {
    assert!(matches!(
        fails(|b| {
            decoder_n(b, &Vec::new(), None, 1);
        }),
        BuildError::ZeroWidth(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 17);
            decoder_n(b, &s, None, 4);
        }),
        BuildError::WidthTooLarge { .. } | BuildError::BadParameter(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 2);
            decoder_n(b, &s, None, 5);
        }),
        BuildError::BadParameter(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 2);
            decoder_n(b, &s, None, 0);
        }),
        BuildError::BadParameter(_)
    ));
    let mut b = NetlistBuilder::with_limits(
        "t",
        Limits {
            max_cells: 3,
            ..Limits::DEFAULT
        },
    );
    let s = b.input("s", 4);
    assert!(decoder_n(&mut b, &s, None, 16).is_empty());
    assert!(!b.is_ok());
}
