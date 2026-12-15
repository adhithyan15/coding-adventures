//! Resource-consumption attack tests (CWE-400 / CWE-770 / CWE-409 class) for
//! the datapath bricks: huge shapes hit the documented caps before anything is
//! built, the generators are iterative, and a refused register file does no
//! work for its port count.  These were the datapath-using tests of
//! `hnl-builder`'s `hostile_resource.rs`; they moved here with
//! `hnl_builder::datapath` (ING05 slice K2) and are otherwise unchanged.

use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder};

#[test]
fn huge_blocks_hit_the_documented_cap_before_building_anything() {
    let cap = Limits::DEFAULT.max_width;
    // 65 536 inputs x 65 536 bits: 4 billion mux cells.
    let mut b = NetlistBuilder::new("t");
    mux_tree_module(&mut b, cap, cap);
    assert!(!b.has_module(&format!("mux_tree_n{cap}_w{cap}")));
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooManyCells {
            limit: Limits::DEFAULT.max_cells
        }
    );

    for cfg in [
        RegFileCfg {
            regs: cap,
            width: cap,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 1 << 20,
            width: 8,
            read_ports: 1,
            write_ports: 1,
        },
        RegFileCfg {
            regs: 65_536,
            width: 16,
            read_ports: 256,
            write_ports: 256,
        },
    ] {
        let mut b = NetlistBuilder::new("t");
        regfile_module(&mut b, cfg);
        let e = b.finish().unwrap_err();
        assert!(
            matches!(
                e,
                BuildError::TooManyCells { .. } | BuildError::WidthTooLarge { .. }
            ),
            "{cfg:?}: {e}"
        );
    }
    let mut b = NetlistBuilder::new("t");
    stack_module(
        &mut b,
        StackCfg {
            depth: cap,
            width: cap,
        },
    );
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::TooManyCells { .. }
    ));
    // The widest decoder (16 select bits) needs 1.1 million cells: over the
    // default cap, so refused; 17 bits is refused by its own bound.
    let mut b = NetlistBuilder::new("t");
    decoder_module(&mut b, 16);
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::TooManyCells { .. }
    ));
    let mut b = NetlistBuilder::new("t");
    decoder_module(&mut b, 17);
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::WidthTooLarge { .. }
    ));
    // ... and a 12-bit decoder (4096 outputs) is fine.
    let mut b = NetlistBuilder::new("t");
    decoder_module(&mut b, 12);
    assert!(b.finish().is_ok());
}

#[test]
fn observed_library_generators_are_iterative() {
    // OBSERVED: every library block is a loop over a bounded count; the
    // deepest function nesting is block -> block -> builder method (constant),
    // independent of the width or depth parameter.  A 4096-bit ripple adder
    // and a 4095-deep mux chain build on a default test-thread stack.
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 4096);
    let x = b.input("b", 4096);
    let z = b.konst(false);
    let (s, _) = ripple_adder(&mut b, &a, &x, z);
    assert_eq!(s.len(), 4096);
    let inputs: Vec<_> = (0..4096).map(|i| b.input(&format!("d{i}"), 1)).collect();
    let sel = b.input("sel", 12);
    let y = mux_tree(&mut b, &inputs, &sel);
    assert_eq!(y.len(), 1);
    assert!(b.finish().is_ok());
}

/// `regfile_inst` used to loop `0..cfg.read_ports` over the caller's count
/// even when `regfile_check` had refused the shape: `read_ports = usize::MAX`
/// was a capacity-overflow panic and `1 << 40` an uncatchable allocation
/// abort.  A refused shape now returns no outputs before any loop, at no cost.
#[test]
fn a_refused_regfile_instance_does_no_work_for_its_read_port_count() {
    for read_ports in [usize::MAX, 1usize << 40, 1usize << 20] {
        for regs in [0usize, 4] {
            let mut b = NetlistBuilder::new("t");
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let cfg = RegFileCfg {
                regs,
                width: 4,
                read_ports,
                write_ports: 1,
            };
            let outs = regfile_inst(&mut b, "rf", cfg, clk, rst, &[], &[]);
            assert!(outs.is_empty(), "read_ports {read_ports}: {outs:?}");
            assert!(!b.is_ok(), "read_ports {read_ports} must be refused");
        }
    }
}

/// `regfile_check` runs only when the derived module name is new, so a caller
/// that defines `regfile_4x4_r<huge>w1` first used to skip it and reach the
/// read-port loop with a healthy builder.  `regfile_inst` bounds the port
/// counts itself, before anything else.
#[test]
fn a_decoy_module_with_the_regfile_name_does_not_skip_the_port_bound() {
    for read_ports in [usize::MAX, 1usize << 40, MAX_PORTS + 1] {
        let mut b = NetlistBuilder::new("t");
        let clk = b.input_bit("clk");
        let rst = b.input_bit("rst");
        b.define_module(&format!("regfile_4x4_r{read_ports}w1"), |m| {
            let _ = m.input_bit("clk");
            let _ = m.input_bit("rst");
        });
        assert!(b.is_ok(), "the decoy itself is a valid module");
        let cfg = RegFileCfg {
            regs: 4,
            width: 4,
            read_ports,
            write_ports: 1,
        };
        let outs = regfile_inst(&mut b, "rf", cfg, clk, rst, &[], &[]);
        assert!(outs.is_empty(), "read_ports {read_ports}: {outs:?}");
        assert!(
            matches!(b.error(), Some(BuildError::BadParameter(_))),
            "read_ports {read_ports}: {:?}",
            b.error()
        );
    }
}
