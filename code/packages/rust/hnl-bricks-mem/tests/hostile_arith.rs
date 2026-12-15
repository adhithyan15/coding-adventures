//! Attack tests, classes CWE-190 (integer overflow) and CWE-704 (incorrect
//! type conversion / cast; the builder's `usize -> u32` index casts and
//! `u64` shifts), CWE-787/125 (out-of-bounds, via indexing and shifts), and
//! the type-confusion class CWE-843 (probed as bus/signal width confusion).
//!
//! Sizes are driven at 0, 1, the cap, cap+1, u32::MAX and usize::MAX.

use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder};

/// The default width cap, which is `gate_netlist_format::MAX_WIDTH`.
const CAP: usize = Limits::DEFAULT.max_width;
const HUGE: [usize; 5] = [
    CAP + 1,
    u32::MAX as usize,
    u32::MAX as usize + 1,
    usize::MAX / 2,
    usize::MAX,
];

fn err_of(f: impl FnOnce(&mut NetlistBuilder)) -> BuildError {
    let mut b = NetlistBuilder::new("t");
    f(&mut b);
    b.finish().unwrap_err()
}

#[test]
fn input_wires_and_konst_bus_across_the_size_ladder() {
    // 0 -> ZeroWidth; 1 and CAP -> fine; above CAP -> WidthTooLarge.
    assert!(matches!(
        err_of(|b| drop(b.input("a", 0))),
        BuildError::ZeroWidth(_)
    ));
    for w in [1, 2, CAP] {
        let mut b = NetlistBuilder::new("t");
        assert_eq!(b.input("a", w).len(), w);
        assert_eq!(b.wires("w", w).len(), w);
        assert_eq!(b.konst_bus(u64::MAX, w).len(), w);
        assert!(b.finish().is_ok(), "w={w}");
    }
    for w in HUGE {
        assert!(
            matches!(
                err_of(|b| drop(b.input("a", w))),
                BuildError::WidthTooLarge { .. }
            ),
            "{w}"
        );
        assert!(matches!(
            err_of(|b| drop(b.wires("w", w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(b.konst_bus(1, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| b.output("o", w)),
            BuildError::WidthTooLarge { .. }
        ));
    }
}

#[test]
fn every_block_rejects_huge_parameters_cleanly() {
    for w in HUGE {
        let e = err_of(|b| drop(ripple_adder_module(b, w)));
        assert!(
            matches!(e, BuildError::WidthTooLarge { .. }),
            "adder {w}: {e}"
        );
        assert!(matches!(
            err_of(|b| drop(incrementer_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(decrementer_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(subtractor_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(equal_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(is_zero_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(register_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(up_counter_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(decoder_module(b, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(mux_tree_module(b, w, 4))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(mux_tree_module(b, 4, w))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(stack_module(b, StackCfg { depth: w, width: 4 }))),
            BuildError::WidthTooLarge { .. }
        ));
        assert!(matches!(
            err_of(|b| drop(stack_module(b, StackCfg { depth: 3, width: w }))),
            BuildError::WidthTooLarge { .. }
        ));
        for cfg in [
            RegFileCfg {
                regs: w,
                width: 4,
                read_ports: 1,
                write_ports: 1,
            },
            RegFileCfg {
                regs: 4,
                width: w,
                read_ports: 1,
                write_ports: 1,
            },
            RegFileCfg {
                regs: 4,
                width: 4,
                read_ports: w,
                write_ports: 1,
            },
            RegFileCfg {
                regs: 4,
                width: 4,
                read_ports: 1,
                write_ports: w,
            },
        ] {
            assert!(
                matches!(
                    err_of(|b| drop(regfile_module(b, cfg))),
                    BuildError::WidthTooLarge { .. }
                ),
                "{cfg:?}"
            );
        }
    }
}

#[test]
fn product_overflow_paths_are_checked() {
    // On a 64-bit target the width caps keep every product in range, so
    // overflow is exercised directly: `budget(None)` is what every
    // `checked_mul` failure feeds.
    let mut b = NetlistBuilder::new("t");
    assert!(!b.budget(None));
    assert_eq!(b.finish().unwrap_err(), BuildError::Overflow("cell count"));
    // And a budget request larger than the cap, including usize::MAX.
    for n in [Limits::DEFAULT.max_cells + 1, usize::MAX] {
        let mut b = NetlistBuilder::new("t");
        assert!(!b.budget(Some(n)));
        assert!(matches!(
            b.finish().unwrap_err(),
            BuildError::TooManyCells { .. }
        ));
    }
    // Exactly at the cap is accepted, one past is not.
    let mut b = NetlistBuilder::new("t");
    assert!(b.budget(Some(Limits::DEFAULT.max_cells)));
    assert!(b.finish().is_ok());
}

#[test]
fn mux_tree_cell_count_at_the_boundary() {
    // (N-1)*W cells: just under and just over the cell cap.
    let under = Limits {
        max_cells: 4_095 * 8 + 16,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("t", under);
    mux_tree_module(&mut b, 4096, 8);
    assert!(b.finish().is_ok());
    let mut b = NetlistBuilder::with_limits(
        "t",
        Limits {
            max_cells: 4_095 * 8 - 1,
            ..under
        },
    );
    mux_tree_module(&mut b, 4096, 8);
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::TooManyCells { .. }
    ));
}

#[test]
fn shifts_and_conversions_near_the_edges() {
    // clog2 is total: no overflow at either end.
    assert_eq!(clog2(0), 0);
    assert_eq!(clog2(1), 0);
    assert_eq!(clog2(usize::MAX), usize::BITS as usize);
    assert_eq!(clog2(1 << 40), 40);
    assert_eq!(clog2((1 << 40) + 1), 41);
    // A decoder over usize::MAX select bits never evaluates `1 << bits`.
    assert!(matches!(
        err_of(|b| drop(decoder_module(b, usize::MAX))),
        BuildError::WidthTooLarge { .. }
    ));
    // OBSERVED: konst_bus bits above 63 are 0 (no shift past the u64 width),
    // so a 100-bit constant is the 64-bit value zero-extended.
    let mut b = NetlistBuilder::new("t");
    let k = b.konst_bus(u64::MAX, 100);
    assert_eq!(k.len(), 100);
    assert_eq!(k[63], k[0]);
    assert_eq!(k[64], k[99]);
    assert_ne!(k[63], k[64]);
    // equals_const on a >64-bit bus: high bits compare against 0, no shift panic.
    let a = b.input("a", 100);
    let eq = equals_const(&mut b, &a, u64::MAX);
    b.output_sig("eq", eq);
    assert!(b.finish().is_ok());
}

#[test]
fn type_confusion_probe_buses_and_bits_are_distinct_types() {
    // A 1-bit "signal" and a 1-wide "bus" cannot be confused: ports that need
    // a bit demand width exactly 1, and a bus of the wrong width is an error.
    let e = err_of(|b| {
        b.define_module("m", |m| {
            let x = m.input_bit("x");
            m.output_sig("y", x);
        });
        let wide = b.input("w", 2);
        b.instance("u", "m", &[("x", &wide)]);
    });
    assert!(matches!(
        e,
        BuildError::WidthMismatch {
            expected: 1,
            got: 2,
            ..
        }
    ));
    // A 2-bit instance output read as a single signal is an error.
    let e = err_of(|b| {
        b.define_module("m", |m| {
            let x = m.input("x", 2);
            m.output_bus("y", &x);
        });
        let w = b.input("w", 2);
        let o = b.instance("u", "m", &[("x", &w)]);
        b.out_sig(&o, "y");
    });
    assert!(matches!(
        e,
        BuildError::WidthMismatch {
            expected: 1,
            got: 2,
            ..
        }
    ));
}

#[test]
fn indexing_is_never_out_of_bounds_after_a_failure() {
    // After an error, blocks that normally index (stack, regfile, mux tree)
    // must still run to completion on empty placeholder buses.
    let mut b = NetlistBuilder::new("t");
    b.input("", 1);
    let cfg = StackCfg { depth: 3, width: 4 };
    let c = b.placeholder();
    let out = stack(&mut b, cfg, c, c, &Vec::new(), c, c);
    assert!(out.top.is_empty() && out.ptr.is_empty());
    let rf = RegFileCfg {
        regs: 4,
        width: 4,
        read_ports: 2,
        write_ports: 2,
    };
    assert!(regfile(&mut b, rf, c, c, &[], &[]).is_empty());
    assert!(mux_tree(&mut b, &[], &Vec::new()).is_empty());
    assert!(decoder(&mut b, &Vec::new(), None).is_empty());
    assert!(b.finish().is_err());
}
