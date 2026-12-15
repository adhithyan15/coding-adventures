//! Attack tests (CWE-20 class) for the datapath bricks: bad shapes, zero and
//! mismatched widths, and port mismatches on the library blocks.  These were
//! the datapath-using tests of `hnl-builder`'s `hostile_input.rs`; they moved
//! here with `hnl_builder::datapath` (ING05 slice K2) and are otherwise
//! unchanged.  The builder-only half stays in `hnl-builder`.

use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{BuildError, NetlistBuilder};

#[test]
fn datapath_zero_and_mismatched_widths_are_errors_not_panics() {
    // zero
    for f in [
        |b: &mut NetlistBuilder| drop(ripple_adder_module(b, 0)),
        |b: &mut NetlistBuilder| drop(up_counter_module(b, 0)),
    ] {
        let mut b = NetlistBuilder::new("top");
        f(&mut b);
        assert!(matches!(b.finish().unwrap_err(), BuildError::ZeroWidth(_)));
    }
    // mismatched
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 3);
    let c = b.input("c", 4);
    let z = b.konst(false);
    let (s, co) = ripple_adder(&mut b, &a, &c, z);
    assert!(s.is_empty());
    assert_eq!(co, b.placeholder());
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::WidthMismatch { .. }
    ));
}

fn fails(f: impl FnOnce(&mut NetlistBuilder)) -> BuildError {
    let mut b = NetlistBuilder::new("top");
    f(&mut b);
    b.finish().unwrap_err()
}

#[test]
fn library_blocks_reject_bad_shapes() {
    // mux tree: no inputs, ragged inputs, wrong select width.
    assert!(matches!(
        fails(|b| drop(mux_tree(b, &[], &Vec::new()))),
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
            let s = b.input("s", 3);
            mux_tree(b, &[x, y], &s);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // decoder: zero select, too many select bits, n out of range.
    assert!(matches!(
        fails(|b| drop(decoder(b, &Vec::new(), None))),
        BuildError::ZeroWidth(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 3);
            decoder_n(b, &s, None, 9);
        }),
        BuildError::BadParameter(_)
    ));
    assert!(matches!(
        fails(|b| {
            let s = b.input("s", 3);
            decoder_n(b, &s, None, 0);
        }),
        BuildError::BadParameter(_)
    ));
    // constant too wide for the bus
    assert!(matches!(
        fails(|b| {
            let a = b.input("a", 4);
            equals_const(b, &a, 16);
        }),
        BuildError::BadParameter(_)
    ));
    // register file shapes
    for cfg in [
        RegFileCfg {
            regs: 0,
            width: 4,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 4,
            width: 0,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 4,
            width: 4,
            read_ports: 0,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 4,
            width: 4,
            read_ports: 1,
            write_ports: 0,
        },
    ] {
        assert!(
            matches!(
                fails(|b| drop(regfile_module(b, cfg))),
                BuildError::ZeroWidth(_)
            ),
            "{cfg:?}"
        );
    }
    assert!(matches!(
        fails(|b| drop(regfile_module(
            b,
            RegFileCfg {
                regs: 1,
                width: 4,
                read_ports: 1,
                write_ports: 1
            }
        ))),
        BuildError::BadParameter(_)
    ));
    assert!(matches!(
        fails(|b| drop(regfile_module(
            b,
            RegFileCfg {
                regs: 4,
                width: 4,
                read_ports: MAX_PORTS + 1,
                write_ports: 1
            }
        ))),
        BuildError::BadParameter(_)
    ));
    // stack shapes
    for cfg in [
        StackCfg { depth: 0, width: 4 },
        StackCfg { depth: 3, width: 0 },
    ] {
        assert!(matches!(
            fails(|b| drop(stack_module(b, cfg))),
            BuildError::ZeroWidth(_)
        ));
    }
}

#[test]
fn regfile_and_stack_port_mismatches_are_errors() {
    let cfg = RegFileCfg {
        regs: 4,
        width: 4,
        read_ports: 1,
        write_ports: 1,
    };
    // wrong number of write/read ports passed
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            regfile(b, cfg, clk, rst, &[], &[]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // wrong address / data widths
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let w = WritePort {
                we: clk,
                addr: b.input("wa", 3),
                data: b.input("wd", 4),
            };
            let r = b.input("ra", 2);
            regfile(b, cfg, clk, rst, &[w], &[r]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let w = WritePort {
                we: clk,
                addr: b.input("wa", 2),
                data: b.input("wd", 5),
            };
            let r = b.input("ra", 2);
            regfile(b, cfg, clk, rst, &[w], &[r]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    assert!(matches!(
        fails(|b| {
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let w = WritePort {
                we: clk,
                addr: b.input("wa", 2),
                data: b.input("wd", 4),
            };
            let r = b.input("ra", 3);
            regfile(b, cfg, clk, rst, &[w], &[r]);
        }),
        BuildError::WidthMismatch { .. }
    ));
    // stack data width
    assert!(matches!(
        fails(|b| {
            let c = b.input_bit("c");
            let d = b.input("d", 3);
            stack(b, StackCfg { depth: 3, width: 4 }, c, c, &d, c, c);
        }),
        BuildError::WidthMismatch { .. }
    ));
}
