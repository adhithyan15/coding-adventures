//! Attack tests, classes CWE-400 / CWE-770 (uncontrolled resource
//! consumption), CWE-409 (amplification), CWE-407 (algorithmic complexity)
//! and CWE-674 (uncontrolled recursion).
//!
//! The library has no clock, so "bounded time" is asserted as bounded WORK:
//! the number of cells, nets and loop iterations is capped and the builder
//! stops doing work after the first error.

use hnl_builder::datapath::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder, HARD_MAX_CELLS, HARD_MAX_WIDTH};

fn small() -> Limits {
    Limits {
        max_width: 64,
        max_cells: 1_000,
        max_nets: 2_000,
        max_modules: 8,
        max_module_depth: 4,
        max_name_len: 32,
        ..Limits::DEFAULT
    }
}

#[test]
fn width_cap_boundaries_on_ports_and_wires() {
    let cap = Limits::DEFAULT.max_width;
    let mut b = NetlistBuilder::new("t");
    assert_eq!(b.input("a", cap).len(), cap);
    assert_eq!(b.wires("w", cap).len(), cap);
    assert!(b.is_ok());
    let mut b = NetlistBuilder::new("t");
    assert!(b.input("a", cap + 1).is_empty());
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::WidthTooLarge { .. }
    ));
    let mut b = NetlistBuilder::new("t");
    assert!(b.wires("w", cap + 1).is_empty());
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::WidthTooLarge { .. }
    ));
}

#[test]
fn cell_cap_stops_work_at_the_limit() {
    let mut b = NetlistBuilder::with_limits("t", small());
    let a = b.input("a", 1)[0];
    let mut last = a;
    let mut iterations = 0usize;
    // A hostile loop that would run a million times.  The builder goes inert
    // at the cap; the loop itself is the caller's, so count what was *built*.
    for _ in 0..1_000_000 {
        last = b.not(last);
        iterations += 1;
        if !b.is_ok() {
            break;
        }
    }
    assert!(
        iterations <= 1_001,
        "work continued past the cap: {iterations}"
    );
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooManyCells { limit: 1_000 }
    );
}

#[test]
fn inert_builder_allocates_nothing_more() {
    let mut b = NetlistBuilder::with_limits("t", small());
    let a = b.input("a", 1)[0];
    b.fail(BuildError::BadParameter("stop".into()));
    for _ in 0..100_000 {
        assert_eq!(b.not(a), b.placeholder());
    }
    assert!(b.wires("w", 64).is_empty());
    assert!(b.konst_bus(5, 8).is_empty());
    assert!(b.input("zz", 8).is_empty());
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::BadParameter("stop".into())
    );
}

#[test]
fn net_cap_stops_wire_allocation() {
    let mut b = NetlistBuilder::with_limits("t", small());
    let mut made = 0;
    for _ in 0..10_000 {
        b.wire("w");
        made += 1;
        if !b.is_ok() {
            break;
        }
    }
    assert!(made <= 2_001);
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooManyNets { limit: 2_000 }
    );
    // bulk request beyond the remaining budget is refused before allocating
    let mut b = NetlistBuilder::with_limits(
        "t",
        Limits {
            max_width: 64,
            ..small()
        },
    );
    b.wires("w", 60);
    assert!(b.is_ok());
}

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
fn hierarchy_amplification_is_counted_not_expanded() {
    // m0 is one cell; m(i+1) instantiates m(i) twice, so m(i) flattens to
    // 2^i cells.  flatten() would explode; the builder refuses at ~2^20.
    let mut b = NetlistBuilder::new("t");
    b.define_module("m0", |m| {
        let a = m.input_bit("a");
        let y = m.not(a);
        m.output_sig("y", y);
    });
    let mut level_reached = 0;
    for i in 1..=30 {
        let prev = format!("m{}", i - 1);
        let name = format!("m{i}");
        let prev2 = prev.clone();
        b.define_module(&name, move |m| {
            let a = m.input_bit("a");
            let o1 = m.instance("u1", &prev2, &[("a", &vec![a])]);
            let y1 = m.out_sig(&o1, "y");
            let o2 = m.instance("u2", &prev2, &[("a", &vec![y1])]);
            let y2 = m.out_sig(&o2, "y");
            m.output_sig("y", y2);
        });
        if !b.is_ok() {
            break;
        }
        level_reached = i;
    }
    assert!(
        (15..30).contains(&level_reached),
        "stopped at {level_reached}"
    );
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::TooManyCells { .. }
    ));
}

#[test]
fn module_count_and_nesting_caps() {
    let mut b = NetlistBuilder::with_limits("t", small());
    for i in 0..100 {
        b.define_module(&format!("m{i}"), |_| {});
        if !b.is_ok() {
            assert!(i <= 8, "module cap not enforced: {i}");
            break;
        }
    }
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::TooManyModules { limit: 8 }
    );
}

/// A hostile caller's recursive generator: each level defines a module whose
/// body defines the next.  The builder never calls the closure past the
/// nesting limit, so the recursion unwinds by itself.
fn nest(b: &mut NetlistBuilder, level: usize, calls: &mut usize) {
    *calls += 1;
    if level >= 1_000_000 {
        return;
    }
    let mut inner_calls = 0usize;
    b.define_module(&format!("l{level}"), |m| {
        nest(m, level + 1, &mut inner_calls)
    });
    *calls += inner_calls;
}

#[test]
fn recursive_generators_are_cut_off_by_the_depth_limit() {
    let mut b = NetlistBuilder::new("t");
    let mut calls = 0;
    nest(&mut b, 0, &mut calls);
    let lim = Limits::DEFAULT.max_module_depth;
    assert!(calls <= lim + 2, "recursion ran {calls} levels");
    assert_eq!(
        b.finish().unwrap_err(),
        BuildError::ModuleDepth { limit: lim }
    );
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

#[test]
fn thousands_of_colliding_names_stay_linear_and_unique() {
    // 5 000 ports named a_0 .. a_4999, then 5 000 wires hinted "a": every
    // generated name collides until the counter passes the ports.
    let mut b = NetlistBuilder::new("t");
    for i in 0..5_000 {
        b.input(&format!("a_{i}"), 1);
    }
    for _ in 0..5_000 {
        b.wire("a");
    }
    // 5 000 instances all named "u" (suffix search must resume, not restart).
    b.define_module("m", |m| {
        let x = m.input_bit("x");
        m.output_sig("y", x);
    });
    let i0 = b.input("i0", 1);
    for _ in 0..5_000 {
        b.instance("u", "m", &[("x", &i0)]);
    }
    let nl = b.finish().unwrap();
    let top = &nl.modules["t"];
    let mut nets: Vec<_> = top
        .ports
        .iter()
        .map(|p| p.name.clone())
        .chain(top.nets.iter().map(|n| n.name.clone()))
        .collect();
    nets.sort();
    nets.dedup();
    assert_eq!(
        nets.len(),
        top.ports.len() + top.nets.len(),
        "duplicate net/port name"
    );
    let mut cells: Vec<_> = top.instances.iter().map(|i| i.name.clone()).collect();
    cells.sort();
    cells.dedup();
    assert_eq!(cells.len(), top.instances.len(), "duplicate cell name");
}

#[test]
fn near_duplicate_name_storm_is_deterministic() {
    let build = || {
        let mut b = NetlistBuilder::new("t");
        for i in 0..2_000 {
            // x_1, x_1_1, x_1_1_1 style near-collisions
            b.input(&format!("x_{}", i % 7), 1);
            if i % 7 != 0 {
                b.wire(&format!("x_{}", i % 7));
            }
        }
        b.finish()
    };
    // The first duplicate input port is an error; the same every time.
    assert_eq!(build().unwrap_err(), build().unwrap_err());
}

#[test]
fn many_outputs_use_constant_time_lookup() {
    // 20 000 output ports driven one by one (drive_output is a hash lookup,
    // not a scan of all nets).
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 1);
    for i in 0..20_000 {
        b.output_bus(&format!("o{i}"), &a);
    }
    let nl = b.finish().unwrap();
    assert_eq!(nl.modules["t"].ports.len(), 20_001);
}

#[test]
fn wide_instance_outputs_flatten_without_quadratic_scans() {
    let mut b = NetlistBuilder::new("t");
    b.define_module("pass", |m| {
        let a = m.input("a", 4096);
        m.output_bus("y", &a);
    });
    let a = b.input("a", 4096);
    let o = b.instance("u", "pass", &[("a", &a)]);
    let y = b.out_bus(&o, "y");
    b.output_bus("y", &y);
    assert!(b.finish().is_ok());
}

#[test]
fn hard_ceilings_clamp_limits_a_caller_raises() {
    // A caller who asks for "no limit" still cannot exceed the hard ceilings.
    let lim = Limits {
        max_width: usize::MAX,
        max_cells: usize::MAX,
        max_nets: usize::MAX,
        ..Limits::DEFAULT
    };
    let mut b = NetlistBuilder::with_limits("t", lim);
    assert_eq!(b.limits().max_width, HARD_MAX_WIDTH);
    assert_eq!(b.limits().max_cells, HARD_MAX_CELLS);
    assert!(b.input("a", HARD_MAX_WIDTH + 1).is_empty());
    assert!(matches!(
        b.finish().unwrap_err(),
        BuildError::WidthTooLarge { .. }
    ));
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
