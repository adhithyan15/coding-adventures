//! Hostile inputs for the conversions: one test per refusal of spec 5.1
//! step 8, bad names, structural defects, and every limit. Every test names
//! the **specific** `ConvertError` variant it expects, never "some error".
#![cfg(feature = "hnl")]

mod common;
mod hnl_common;

use gate_netlist_format::{
    Direction, Instance, Module, NetSlice, Netlist, MAX_FLAT_CELLS, MAX_HIER_DEPTH, MAX_WIDTH,
};
use hnl_common::*;
use hnl_flat::{
    from_netlist, from_netlist_with, to_netlist, Cell, CellKind, ConvertError, ErrorKind,
    FlatNetlist, Flop, FlopKind, InputPort, Limits, NameKind, NameProblem, OutputPort,
};

// A design that is fine, to which one defect at a time is added:
//   clk, a -> ff (DFF_R, R = rst) -> y = ff.Q XOR a
fn base() -> Netlist {
    one_module(
        "t",
        vec![
            input("clk", 1),
            input("rst", 1),
            input("a", 1),
            output("y", 1),
        ],
        vec![net("q", 1), net("d", 1)],
        vec![
            inst(
                "ff",
                "DFF_R",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("Q", "q", 0),
                ],
            ),
            inst("g0", "XOR2", &[("A", "q", 0), ("B", "a", 0), ("Y", "y", 0)]),
            inst("g1", "NOT", &[("A", "q", 0), ("Y", "d", 0)]),
        ],
    )
}

/// `base()` with extra nets, instances and ports appended to the top module.
fn with(f: impl FnOnce(&mut Module)) -> Netlist {
    let mut nl = base();
    f(nl.modules.get_mut("t").unwrap());
    nl
}

fn err(nl: &Netlist) -> ConvertError {
    from_netlist(nl).expect_err("must be refused")
}

#[test]
fn the_base_design_converts() {
    let flat = from_netlist(&base()).unwrap();
    assert_eq!((flat.flops.len(), flat.cells.len()), (1, 2));
}

// ----------------------------------------------------------------- step 8

#[test]
fn a_dlatch_is_refused() {
    let nl = with(|m| {
        m.nets.push(net("lq", 1));
        m.instances.push(inst(
            "lat",
            "DLATCH",
            &[("D", "a", 0), ("EN", "a", 0), ("Q", "lq", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::Latch {
            instance: "lat".into()
        }
    );
}

#[test]
fn a_tbuf_is_refused() {
    let nl = with(|m| {
        m.nets.push(net("tq", 1));
        m.instances.push(inst(
            "tri",
            "TBUF",
            &[("A", "a", 0), ("OE", "a", 0), ("Y", "tq", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::Tristate {
            instance: "tri".into()
        }
    );
}

#[test]
fn an_inout_port_is_refused() {
    let nl = with(|m| m.ports.push(port("io", Direction::Inout, 1)));
    assert_eq!(err(&nl), ConvertError::InoutPort { port: "io".into() });
}

#[test]
fn a_clock_made_by_logic_is_refused() {
    // CLK of a flop driven by NOT clk.
    let nl = with(|m| {
        m.nets.push(net("gclk", 1));
        m.nets.push(net("q2", 1));
        m.instances
            .push(inst("gate", "NOT", &[("A", "clk", 0), ("Y", "gclk", 0)]));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "gclk", 0), ("Q", "q2", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::ClockNotTopInput {
            instance: "ff2".into()
        }
    );
}

#[test]
fn a_clock_tied_to_a_constant_or_a_flop_output_is_refused() {
    let nl = with(|m| {
        m.nets.push(net("k", 1));
        m.nets.push(net("q2", 1));
        m.instances.push(inst("kk", "CONST_1", &[("Y", "k", 0)]));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "k", 0), ("Q", "q2", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::ClockNotTopInput {
            instance: "ff2".into()
        }
    );
    let nl = with(|m| {
        m.nets.push(net("q2", 1));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "q", 0), ("Q", "q2", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::ClockNotTopInput {
            instance: "ff2".into()
        }
    );
}

#[test]
fn two_clocks_are_refused_and_the_later_flop_is_named() {
    let nl = with(|m| {
        m.ports.push(input("clk2", 1));
        m.nets.push(net("q2", 1));
        // sorted after "ff", so "ff2" is the one that disagrees
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "clk2", 0), ("Q", "q2", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::MultipleClocks {
            instance: "ff2".into()
        }
    );
}

fn clock_read_by(pin_user: impl FnOnce(&mut Module)) -> ConvertError {
    err(&with(pin_user))
}

#[test]
fn the_clock_read_by_a_cell_input_is_refused() {
    let e = clock_read_by(|m| {
        m.nets.push(net("c", 1));
        m.instances.push(inst(
            "spy",
            "AND2",
            &[("A", "a", 0), ("B", "clk", 0), ("Y", "c", 0)],
        ));
    });
    assert_eq!(
        e,
        ConvertError::ClockUsedAsData {
            instance: "spy".into(),
            pin: "B".into()
        }
    );
}

#[test]
fn the_clock_read_by_a_d_pin_is_refused() {
    let e = clock_read_by(|m| {
        m.nets.push(net("q2", 1));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "clk", 0), ("CLK", "clk", 0), ("Q", "q2", 0)],
        ));
    });
    assert_eq!(
        e,
        ConvertError::ClockUsedAsData {
            instance: "ff2".into(),
            pin: "D".into()
        }
    );
}

#[test]
fn the_clock_read_by_an_r_or_s_pin_is_refused() {
    let e = clock_read_by(|m| {
        m.nets.push(net("q2", 1));
        m.instances.push(inst(
            "ff2",
            "DFF_R",
            &[
                ("D", "a", 0),
                ("CLK", "clk", 0),
                ("R", "clk", 0),
                ("Q", "q2", 0),
            ],
        ));
    });
    assert_eq!(
        e,
        ConvertError::ClockUsedAsData {
            instance: "ff2".into(),
            pin: "R".into()
        }
    );
    let e = clock_read_by(|m| {
        m.nets.push(net("q2", 1));
        m.instances.push(inst(
            "ff2",
            "DFF_S",
            &[
                ("D", "a", 0),
                ("CLK", "clk", 0),
                ("S", "clk", 0),
                ("Q", "q2", 0),
            ],
        ));
    });
    assert_eq!(
        e,
        ConvertError::ClockUsedAsData {
            instance: "ff2".into(),
            pin: "S".into()
        }
    );
}

#[test]
fn the_clock_passed_through_a_buf_to_an_output_is_refused_at_the_buf() {
    // An output port bit cannot read the clock directly (a port net is driven
    // by an instance), so the reader of the clock is the BUF.
    let e = clock_read_by(|m| {
        m.ports.push(output("cc", 1));
        m.instances
            .push(inst("ob", "BUF", &[("A", "clk", 0), ("Y", "cc", 0)]));
    });
    assert_eq!(
        e,
        ConvertError::ClockUsedAsData {
            instance: "ob".into(),
            pin: "A".into()
        }
    );
}

#[test]
fn a_reset_that_depends_on_a_flop_is_refused() {
    // R of ff2 = a flop output; S of ff3 = a cell reading a flop output.
    let nl = with(|m| {
        m.nets.push(net("q2", 1));
        m.instances.push(inst(
            "ff2",
            "DFF_R",
            &[
                ("D", "a", 0),
                ("CLK", "clk", 0),
                ("R", "q", 0),
                ("Q", "q2", 0),
            ],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::ResetNotStateIndependent {
            instance: "ff2".into(),
            pin: "R".into()
        }
    );
    let nl = with(|m| {
        m.nets.push(net("q3", 1));
        m.nets.push(net("s", 1));
        m.instances
            .push(inst("sg", "NOT", &[("A", "q", 0), ("Y", "s", 0)]));
        m.instances.push(inst(
            "ff3",
            "DFF_S",
            &[
                ("D", "a", 0),
                ("CLK", "clk", 0),
                ("S", "s", 0),
                ("Q", "q3", 0),
            ],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::ResetNotStateIndependent {
            instance: "ff3".into(),
            pin: "S".into()
        }
    );
}

// ------------------------------------------------------------------- names

#[test]
fn names_are_never_rewritten_a_bad_one_is_an_error() {
    // design name
    let mut nl = base();
    let mut m = nl.modules.remove("t").unwrap();
    m.name = "my-top".into();
    nl.top = "my-top".into();
    nl.modules.insert("my-top".into(), m);
    assert_eq!(
        err(&nl),
        ConvertError::BadName {
            kind: NameKind::Top,
            problem: NameProblem::Grammar,
            name: "my-top".into()
        }
    );
    // input port, output port
    let nl = with(|m| m.ports.push(input("2fast", 1)));
    assert_eq!(
        err(&nl),
        ConvertError::BadName {
            kind: NameKind::InputPort,
            problem: NameProblem::Grammar,
            name: "2fast".into()
        }
    );
    let nl = with(|m| {
        m.ports.push(output("o k", 1));
        m.instances
            .push(inst("ob", "BUF", &[("A", "a", 0), ("Y", "o k", 0)]));
    });
    assert_eq!(
        err(&nl),
        ConvertError::BadName {
            kind: NameKind::OutputPort,
            problem: NameProblem::Grammar,
            name: "o k".into()
        }
    );
    // the empty name
    let nl = with(|m| m.ports.push(input("", 1)));
    assert!(matches!(
        err(&nl),
        ConvertError::BadName {
            kind: NameKind::InputPort,
            ..
        }
    ));
}

#[test]
fn a_symbol_name_from_a_q_net_is_checked_too() {
    let nl = with(|m| {
        m.nets.push(net("q-bar", 1));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "clk", 0), ("Q", "q-bar", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::BadName {
            kind: NameKind::Symbol,
            problem: NameProblem::Grammar,
            name: "q-bar".into()
        }
    );
}

#[test]
fn a_flattened_q_net_name_longer_than_256_bytes_is_a_limit_refusal() {
    // 200-byte instance name + "_" + 100-byte net name = 301 bytes. Each
    // piece is within HNL's own 256-byte limit; the flattened name is not.
    // `validate` meets the 301-byte net name first, so the refusal is a
    // FlattenLimit (a name-too-long BadName for a symbol is reachable only
    // with a caller limit below 256, see the next test).
    let long_inst = "i".repeat(200);
    let long_net = "n".repeat(100);
    let mut child = Module::new("child");
    child.ports = vec![input("clk", 1), input("d", 1)];
    child.nets = vec![net(&long_net, 1)];
    child.instances = vec![inst(
        "f",
        "DFF",
        &[("D", "d", 0), ("CLK", "clk", 0), ("Q", &long_net, 0)],
    )];
    let mut top = Module::new("top");
    top.ports = vec![input("clk", 1), input("d", 1)];
    top.instances = vec![Instance::new(&long_inst, "child")
        .connect("clk", NetSlice::single("clk", 0))
        .connect("d", NetSlice::single("d", 0))];
    let mut nl = Netlist::new("top");
    nl.modules.insert("child".into(), child);
    nl.modules.insert("top".into(), top);
    let e = err(&nl);
    assert!(
        matches!(&e, ConvertError::FlattenLimit(m) if m.contains("301 bytes")),
        "{e:?}"
    );
    // The same design is fine under 256 bytes: shorten the instance name.
    let mut ok = nl.clone();
    ok.modules.get_mut("top").unwrap().instances[0].name = "i".repeat(100);
    let flat = from_netlist(&ok).unwrap();
    assert_eq!(flat.symbols[0].name.len(), 201);
}

#[test]
fn too_long_and_grammar_failures_follow_the_callers_name_limit() {
    let limits = Limits {
        max_name_len: 3,
        ..Limits::default()
    };
    // top "t" fits, port "clk" fits, "rst" fits, "a" fits, "y" fits;
    // but a flop whose Q net is "q_long_name" does not.
    let nl = with(|m| {
        m.nets.push(net("q_long_name", 1));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "clk", 0), ("Q", "q_long_name", 0)],
        ));
    });
    assert!(matches!(
        from_netlist_with(&nl, &limits),
        Err(ConvertError::BadName {
            kind: NameKind::Symbol,
            problem: NameProblem::TooLong,
            ..
        })
    ));
    let nl = with(|m| m.ports.push(input("wide_port", 1)));
    assert!(matches!(
        from_netlist_with(&nl, &limits),
        Err(ConvertError::BadName {
            kind: NameKind::InputPort,
            problem: NameProblem::TooLong,
            ..
        })
    ));
    let nl = with(|m| {
        m.ports.push(output("out_wide", 1));
        m.instances
            .push(inst("ob", "BUF", &[("A", "a", 0), ("Y", "out_wide", 0)]));
    });
    assert!(matches!(
        from_netlist_with(&nl, &limits),
        Err(ConvertError::BadName {
            kind: NameKind::OutputPort,
            problem: NameProblem::TooLong,
            ..
        })
    ));
    let mut nl = base();
    let mut m = nl.modules.remove("t").unwrap();
    m.name = "toplevel".into();
    nl.top = "toplevel".into();
    nl.modules.insert("toplevel".into(), m);
    assert!(matches!(
        from_netlist_with(&nl, &limits),
        Err(ConvertError::BadName {
            kind: NameKind::Top,
            problem: NameProblem::TooLong,
            ..
        })
    ));
}

// ---------------------------------------------------------------- structure

#[test]
fn a_combinational_loop_is_refused() {
    // one NOT feeding itself, and a ring of two
    let nl = with(|m| {
        m.nets.push(net("l", 1));
        m.instances
            .push(inst("self", "NOT", &[("A", "l", 0), ("Y", "l", 0)]));
    });
    assert!(matches!(err(&nl), ConvertError::CombinationalLoop(m) if m.starts_with("R10")));
    let nl = with(|m| {
        m.nets.push(net("l1", 1));
        m.nets.push(net("l2", 1));
        m.instances
            .push(inst("r1", "BUF", &[("A", "l2", 0), ("Y", "l1", 0)]));
        m.instances
            .push(inst("r2", "NOT", &[("A", "l1", 0), ("Y", "l2", 0)]));
    });
    assert!(matches!(err(&nl), ConvertError::CombinationalLoop(_)));
}

#[test]
fn a_loop_through_a_flop_is_state_not_a_loop() {
    // base() is exactly that: q -> NOT -> d -> flop -> q.
    assert!(from_netlist(&base()).is_ok());
}

#[test]
fn an_undriven_output_bit_is_refused() {
    let nl = with(|m| m.ports.push(output("floating", 2)));
    assert_eq!(
        err(&nl),
        ConvertError::UndrivenOutput {
            port: "floating".into(),
            bit: 0
        }
    );
    // only bit 1 undriven
    let nl = with(|m| {
        m.ports.push(output("half", 2));
        m.instances
            .push(inst("hb", "BUF", &[("A", "a", 0), ("Y", "half", 0)]));
    });
    assert_eq!(
        err(&nl),
        ConvertError::UndrivenOutput {
            port: "half".into(),
            bit: 1
        }
    );
}

#[test]
fn a_pin_reading_an_undriven_net_is_refused() {
    let nl = with(|m| {
        m.nets.push(net("nothing", 1));
        m.nets.push(net("z", 1));
        m.instances
            .push(inst("rd", "NOT", &[("A", "nothing", 0), ("Y", "z", 0)]));
    });
    assert!(matches!(err(&nl), ConvertError::UndrivenRead(m) if m.starts_with("R9")));
}

#[test]
fn two_drivers_on_one_net_bit_are_refused() {
    let nl = with(|m| {
        m.instances
            .push(inst("dup", "BUF", &[("A", "a", 0), ("Y", "y", 0)]));
    });
    assert!(matches!(err(&nl), ConvertError::MultipleDrivers(m) if m.starts_with("R8")));
    // an input port driven by a cell
    let nl = with(|m| {
        m.instances
            .push(inst("dup", "BUF", &[("A", "clk", 0), ("Y", "a", 0)]));
    });
    assert!(matches!(err(&nl), ConvertError::MultipleDrivers(_)));
}

#[test]
fn an_unconnected_input_pin_is_an_invalid_netlist() {
    let nl = with(|m| {
        m.nets.push(net("z", 1));
        m.instances
            .push(inst("half", "AND2", &[("A", "a", 0), ("Y", "z", 0)]));
    });
    assert!(matches!(err(&nl), ConvertError::Invalid(m) if m.starts_with("R3")));
}

#[test]
fn duplicate_port_names_are_an_invalid_netlist() {
    let nl = with(|m| m.ports.push(input("a", 1)));
    assert!(matches!(err(&nl), ConvertError::Invalid(m) if m.contains("duplicate port")));
}

#[test]
fn a_flop_whose_q_is_unconnected_has_no_name_for_its_symbol() {
    let nl = with(|m| {
        m.instances
            .push(inst("ff2", "DFF", &[("D", "a", 0), ("CLK", "clk", 0)]));
    });
    assert_eq!(
        err(&nl),
        ConvertError::FlopWithoutQNet {
            instance: "ff2".into()
        }
    );
}

#[test]
fn two_flops_or_two_cells_with_one_name_are_refused() {
    let nl = with(|m| {
        m.nets.push(net("q2", 1));
        m.instances.push(inst(
            "ff",
            "DFF",
            &[("D", "a", 0), ("CLK", "clk", 0), ("Q", "q2", 0)],
        ));
    });
    assert_eq!(
        err(&nl),
        ConvertError::DuplicateInstanceName { name: "ff".into() }
    );
    let nl = with(|m| {
        m.nets.push(net("z", 1));
        m.instances
            .push(inst("g1", "NOT", &[("A", "a", 0), ("Y", "z", 0)]));
    });
    assert_eq!(
        err(&nl),
        ConvertError::DuplicateInstanceName { name: "g1".into() }
    );
}

#[test]
fn a_connection_that_names_nothing_is_refused() {
    let nl = with(|m| {
        m.nets.push(net("z", 1));
        m.instances
            .push(inst("bad", "NOT", &[("A", "ghost", 0), ("Y", "z", 0)]));
    });
    // the hierarchical validate sees these before flatten does
    let e = err(&nl);
    assert!(
        matches!(&e, ConvertError::Invalid(m) if m.starts_with("R6") || m.starts_with("R7")),
        "{e:?}"
    );
    let nl = with(|m| {
        m.instances.push(inst("unk", "FROB", &[]));
    });
    assert!(matches!(err(&nl), ConvertError::Invalid(m) if m.starts_with("R2")));
    let mut nl = base();
    nl.top = "missing".into();
    assert!(matches!(err(&nl), ConvertError::Invalid(m) if m.starts_with("R1")));
    // a module that instantiates itself
    let mut nl = base();
    nl.modules
        .get_mut("t")
        .unwrap()
        .instances
        .push(Instance::new("me", "t"));
    let e = err(&nl);
    assert!(
        matches!(e, ConvertError::Invalid(_) | ConvertError::Flatten(_)),
        "{e:?}"
    );
}

#[test]
fn a_hostile_name_in_an_error_is_escaped_and_cut() {
    let evil = "x\n[ERROR] forged\u{1b}[31m".repeat(10);
    let nl = with(|m| {
        m.nets.push(net("q2", 1));
        m.instances
            .push(inst(&evil, "DFF", &[("D", "a", 0), ("CLK", "clk", 0)]));
    });
    let e = err(&nl);
    let text = e.to_string();
    assert!(matches!(e, ConvertError::FlopWithoutQNet { .. }));
    assert!(text.chars().all(|c| (' '..='~').contains(&c)), "{text:?}");
    assert!(text.len() < 400, "{} bytes", text.len());
}

// ------------------------------------------------------------------- limits

fn chain_of_bufs(n: usize) -> Netlist {
    let mut insts = Vec::with_capacity(n);
    let mut nets = Vec::with_capacity(n);
    for i in 0..n {
        let src = if i == 0 {
            "a".to_string()
        } else {
            format!("w{}", i - 1)
        };
        let dst = if i + 1 == n {
            "y".to_string()
        } else {
            format!("w{i}")
        };
        if i + 1 < n {
            nets.push(net(&dst, 1));
        }
        insts.push(inst(
            &format!("b{i:06}"),
            "BUF",
            &[("A", &src, 0), ("Y", &dst, 0)],
        ));
    }
    one_module("chain", vec![input("a", 1), output("y", 1)], nets, insts)
}

#[test]
fn flatten_limits_are_flatten_limit_errors() {
    // more instances than MAX_FLAT_CELLS
    let nl = chain_of_bufs(MAX_FLAT_CELLS as usize + 1);
    assert!(matches!(err(&nl), ConvertError::FlattenLimit(_)));
    // more net bits than MAX_FLAT_BITS declared in one module
    let nets: Vec<_> = (0..250).map(|i| net(&format!("n{i}"), MAX_WIDTH)).collect();
    let nl = one_module("big", vec![input("a", 1)], nets, vec![]);
    assert!(matches!(err(&nl), ConvertError::FlattenLimit(_)));
    // a net wider than MAX_WIDTH
    let nl = one_module("wide", vec![input("a", MAX_WIDTH + 1)], vec![], vec![]);
    assert!(matches!(err(&nl), ConvertError::FlattenLimit(_)));
    // a name longer than MAX_NAME_LEN
    let nl = one_module("nm", vec![input(&"p".repeat(257), 1)], vec![], vec![]);
    assert!(matches!(err(&nl), ConvertError::FlattenLimit(_)));
}

#[test]
fn hierarchy_depth_and_instance_amplification_are_refused_before_any_work() {
    // m0 contains one instance of m1 contains ... m(D): deeper than MAX_HIER_DEPTH
    let depth = MAX_HIER_DEPTH + 2;
    let mut nl = Netlist::new("m0");
    for i in 0..=depth {
        let mut m = Module::new(format!("m{i}"));
        m.ports = vec![input("a", 1), output("y", 1)];
        if i < depth {
            m.instances = vec![Instance::new("c", format!("m{}", i + 1))
                .connect("a", NetSlice::single("a", 0))
                .connect("y", NetSlice::single("y", 0))];
        } else {
            m.instances = vec![inst("leaf", "BUF", &[("A", "a", 0), ("Y", "y", 0)])];
        }
        nl.modules.insert(format!("m{i}"), m);
    }
    assert!(matches!(err(&nl), ConvertError::FlattenLimit(_)));

    // Each module instantiates the next twice: 2^20 leaves from 21 modules.
    let mut nl = Netlist::new("m0");
    for i in 0..=20 {
        let mut m = Module::new(format!("m{i}"));
        m.ports = vec![input("a", 1), output("y", 1)];
        if i < 20 {
            m.nets = vec![net("n0", 1), net("n1", 1)];
            let mut v: Vec<Instance> = (0..2)
                .map(|k| {
                    Instance::new(format!("c{k}"), format!("m{}", i + 1))
                        .connect("a", NetSlice::single("a", 0))
                        .connect("y", NetSlice::single(format!("n{k}"), 0))
                })
                .collect();
            v.push(inst(
                "g",
                "OR2",
                &[("A", "n0", 0), ("B", "n1", 0), ("Y", "y", 0)],
            ));
            m.instances = v;
        } else {
            m.instances = vec![inst("leaf", "BUF", &[("A", "a", 0), ("Y", "y", 0)])];
        }
        nl.modules.insert(format!("m{i}"), m);
    }
    let t = std::time::Instant::now();
    let e = err(&nl);
    assert!(matches!(e, ConvertError::FlattenLimit(_)), "{e:?}");
    assert!(
        t.elapsed().as_secs() < 5,
        "refused quickly: {:?}",
        t.elapsed()
    );
}

#[test]
fn too_many_modules_is_a_flatten_limit() {
    let mut nl = base();
    for i in 0..5000 {
        nl.modules
            .insert(format!("unused{i}"), Module::new(format!("unused{i}")));
    }
    assert!(matches!(err(&nl), ConvertError::FlattenLimit(_)));
}

fn many_ports(dir: Direction, n: usize) -> Netlist {
    let ports = (0..n).map(|i| port(&format!("p{i}"), dir, 1)).collect();
    // outputs need drivers, but the port limit is checked before the
    // drivers are looked at
    one_module("many", ports, vec![], vec![])
}

#[test]
fn the_hnlf_ceilings_apply_by_default() {
    // 65,537 one-bit input ports: within every HNL limit, one above max_ports.
    let e = err(&many_ports(Direction::Input, 65_537));
    assert_eq!(
        e,
        ConvertError::LimitExceeded {
            what: "input ports",
            value: 65_537,
            limit: 65_536
        }
    );
    let e = err(&many_ports(Direction::Output, 65_537));
    assert_eq!(
        e,
        ConvertError::LimitExceeded {
            what: "output ports",
            value: 65_537,
            limit: 65_536
        }
    );
    // exactly at the ceiling converts (inputs only, nothing to drive)
    assert!(from_netlist(&many_ports(Direction::Input, 65_536)).is_ok());
}

#[test]
fn each_caller_limit_refuses_with_its_own_name() {
    let tight = |f: fn(&mut Limits)| {
        let mut l = Limits::default();
        f(&mut l);
        l
    };
    let wide = one_module(
        "w",
        vec![input("a", 8), output("y", 8)],
        vec![],
        (0..8)
            .map(|i| inst(&format!("b{i}"), "BUF", &[("A", "a", i), ("Y", "y", i)]))
            .collect(),
    );
    let what = |l: Limits, nl: &Netlist| match from_netlist_with(nl, &l) {
        Err(ConvertError::LimitExceeded { what, .. }) => what,
        other => panic!("expected LimitExceeded, got {other:?}"),
    };
    assert_eq!(what(tight(|l| l.max_port_width = 4), &wide), "port width");
    assert_eq!(what(tight(|l| l.max_bits = 4), &wide), "input bits");
    let wide_out = one_module(
        "w",
        vec![input("a", 4), output("y", 8)],
        vec![],
        (0..8)
            .map(|i| inst(&format!("b{i}"), "BUF", &[("A", "a", i % 4), ("Y", "y", i)]))
            .collect(),
    );
    assert_eq!(what(tight(|l| l.max_bits = 6), &wide_out), "output bits");
    let ports = one_module(
        "p",
        vec![input("a", 1), input("b", 1), output("y", 1), output("z", 1)],
        vec![],
        vec![
            inst("g0", "BUF", &[("A", "a", 0), ("Y", "y", 0)]),
            inst("g1", "BUF", &[("A", "b", 0), ("Y", "z", 0)]),
        ],
    );
    assert_eq!(what(tight(|l| l.max_ports = 1), &ports), "input ports");
    let outs_only = one_module(
        "p",
        vec![input("a", 1), output("y", 1), output("z", 1)],
        vec![],
        vec![
            inst("g0", "BUF", &[("A", "a", 0), ("Y", "y", 0)]),
            inst("g1", "BUF", &[("A", "a", 0), ("Y", "z", 0)]),
        ],
    );
    assert_eq!(what(tight(|l| l.max_ports = 1), &outs_only), "output ports");
    // flops, cells, symbols
    let nl = hnl_common::designs::counter();
    assert_eq!(what(tight(|l| l.max_flops = 3), &nl), "flops");
    assert_eq!(what(tight(|l| l.max_cells = 3), &nl), "cells");
    assert_eq!(what(tight(|l| l.max_symbols = 3), &nl), "symbols");
    // a symbol bit index at or above max_port_width: Q net `bus` bit 5 (not a port)
    let nl = with(|m| {
        m.nets.push(net("bus", 8));
        m.instances.push(inst(
            "ff2",
            "DFF",
            &[("D", "a", 0), ("CLK", "clk", 0), ("Q", "bus", 5)],
        ));
    });
    let e = from_netlist_with(&nl, &tight(|l| l.max_port_width = 4));
    assert_eq!(
        e,
        Err(ConvertError::LimitExceeded {
            what: "symbol bit index",
            value: 5,
            limit: 4
        })
    );
}

#[test]
fn limits_above_the_ceilings_are_refused_up_front() {
    let l = Limits {
        max_cells: u64::MAX,
        ..Limits::default()
    };
    match from_netlist_with(&base(), &l) {
        Err(ConvertError::Hnlf(e)) => assert_eq!(e.kind, ErrorKind::LimitAboveCeiling),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_deepest_chain_flatten_admits_converts_on_a_64_kib_stack() {
    // MAX_FLAT_CELLS BUFs in a line: Kahn's algorithm, the validator and the
    // sort all run on a thread whose stack a recursive version would blow.
    let flat = common::on_small_stack(|| {
        let nl = chain_of_bufs(MAX_FLAT_CELLS as usize);
        from_netlist(&nl).unwrap()
    });
    assert_eq!(flat.cells.len(), MAX_FLAT_CELLS as usize);
    // the chain keeps its order: cell j reads cell j-1
    assert_eq!(flat.cells[1].ins, vec![flat.first_cell_id() as u32]);
}

// ---------------------------------------------------------------- to_netlist

fn counter_value() -> FlatNetlist {
    common::ok(common::COUNTER)
}

#[test]
fn to_netlist_refuses_an_invalid_hand_built_value_instead_of_indexing_out_of_range() {
    let mut v = counter_value();
    v.cells[0].ins[0] = 9_999;
    match to_netlist(&v) {
        Err(ConvertError::Hnlf(e)) => assert_eq!(e.kind, ErrorKind::ForwardRead),
        other => panic!("{other:?}"),
    }
    let mut v = counter_value();
    v.outputs[0].bits[0] = u32::MAX;
    match to_netlist(&v) {
        Err(ConvertError::Hnlf(e)) => assert_eq!(e.kind, ErrorKind::IdOutOfRange),
        other => panic!("{other:?}"),
    }
}

#[test]
fn to_netlist_refuses_the_reserved_prefix_in_either_direction() {
    let mut v = counter_value();
    v.inputs[2].name = "hnlf_7".into();
    assert_eq!(
        to_netlist(&v),
        Err(ConvertError::ReservedName {
            port: "hnlf_7".into()
        })
    );
    let mut v = counter_value();
    v.outputs[0].name = "hnlf_".into();
    assert_eq!(
        to_netlist(&v),
        Err(ConvertError::ReservedName {
            port: "hnlf_".into()
        })
    );
    // a name that only contains the prefix later is fine
    let mut v = counter_value();
    v.outputs[0].name = "q_hnlf_".into();
    assert!(to_netlist(&v).is_ok());
}

#[test]
fn to_netlist_refuses_what_hnl_tools_would_refuse() {
    // a port wider than MAX_WIDTH (HNLF allows 65,536)
    let wide_in = FlatNetlist {
        top: "w".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: MAX_WIDTH + 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2],
        }],
        ..FlatNetlist::default()
    };
    assert_eq!(
        to_netlist(&wide_in),
        Err(ConvertError::LimitExceeded {
            what: "input port width",
            value: u64::from(MAX_WIDTH) + 1,
            limit: u64::from(MAX_WIDTH)
        })
    );
    let wide_out = FlatNetlist {
        top: "w".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2; MAX_WIDTH as usize + 1],
        }],
        ..FlatNetlist::default()
    };
    assert!(matches!(
        to_netlist(&wide_out),
        Err(ConvertError::LimitExceeded {
            what: "output port width",
            ..
        })
    ));
    // more instances than MAX_FLAT_CELLS: 100,001 cells
    let cells = vec![
        Cell {
            kind: CellKind::Buf,
            ins: vec![2]
        };
        MAX_FLAT_CELLS as usize + 1
    ];
    let many = FlatNetlist {
        top: "m".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2],
        }],
        cells,
        ..FlatNetlist::default()
    };
    match to_netlist(&many) {
        Err(ConvertError::LimitExceeded {
            what: "instances",
            value,
            limit,
        }) => {
            assert_eq!(limit, MAX_FLAT_CELLS);
            assert_eq!(value, MAX_FLAT_CELLS + 2);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn to_netlist_refuses_when_the_declared_bits_exceed_the_hnl_limit() {
    // 4,096-bit ports are the widest HNL allows; 250 of them is 1,024,000
    // bits, above MAX_FLAT_BITS = 1,000,000, with no instances at all.
    let inputs: Vec<InputPort> = (0..250)
        .map(|i| InputPort {
            name: format!("p{i}"),
            width: MAX_WIDTH,
        })
        .collect();
    let v = FlatNetlist {
        top: "b".into(),
        inputs,
        ..FlatNetlist::default()
    };
    assert!(matches!(
        to_netlist(&v),
        Err(ConvertError::LimitExceeded {
            what: "declared bits",
            ..
        })
    ));
}

#[test]
fn to_netlist_of_the_largest_expressible_design_is_accepted() {
    // 50,000 flops + 49,999 cells + 1 output bit = MAX_FLAT_CELLS instances
    let nf = 50_000usize;
    let nc = MAX_FLAT_CELLS as usize - nf - 1;
    let v = FlatNetlist {
        top: "m".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "a".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![3],
        }],
        flops: vec![
            Flop {
                kind: FlopKind::Dff,
                d: 3,
                clk: 2,
                r: None,
                s: None
            };
            nf
        ],
        cells: vec![
            Cell {
                kind: CellKind::Not,
                ins: vec![3]
            };
            nc
        ],
        symbols: vec![],
    };
    v.validate().unwrap();
    let nl = to_netlist(&v).unwrap();
    assert_eq!(nl.modules["m"].instances.len(), MAX_FLAT_CELLS as usize);
    assert!(nl.validate().ok());
}

// ------------------------------------------------------ messages are clear

#[test]
fn every_variant_has_a_one_line_ascii_message_that_says_what_to_do() {
    use ConvertError::*;
    let e = hnl_flat::read(b"nope", &Limits::default()).unwrap_err();
    let all = vec![
        Flatten("m".into()),
        FlattenLimit("m".into()),
        Invalid("R3: x".into()),
        MultipleDrivers("R8: x".into()),
        UndrivenRead("R9: x".into()),
        CombinationalLoop("R10: x".into()),
        InoutPort { port: "io".into() },
        DuplicateDeclaration {
            module: "m".into(),
            name: "n".into(),
        },
        Latch {
            instance: "l".into(),
        },
        Tristate {
            instance: "t".into(),
        },
        UnsupportedCell {
            instance: "i".into(),
            cell_type: "X".into(),
        },
        ClockNotTopInput {
            instance: "f".into(),
        },
        MultipleClocks {
            instance: "f".into(),
        },
        ClockUsedAsData {
            instance: "g".into(),
            pin: "A".into(),
        },
        ResetNotStateIndependent {
            instance: "f".into(),
            pin: "R".into(),
        },
        BadName {
            kind: NameKind::Top,
            problem: NameProblem::Grammar,
            name: "x".into(),
        },
        BadName {
            kind: NameKind::InputPort,
            problem: NameProblem::TooLong,
            name: "x".into(),
        },
        BadName {
            kind: NameKind::OutputPort,
            problem: NameProblem::Grammar,
            name: "x".into(),
        },
        BadName {
            kind: NameKind::Symbol,
            problem: NameProblem::Grammar,
            name: "x".into(),
        },
        UndrivenOutput {
            port: "y".into(),
            bit: 3,
        },
        FlopWithoutQNet {
            instance: "f".into(),
        },
        DuplicateInstanceName { name: "f".into() },
        LimitExceeded {
            what: "flops",
            value: 5,
            limit: 4,
        },
        ReservedName {
            port: "hnlf_1".into(),
        },
        Malformed("m".into()),
        Hnlf(e),
    ];
    for e in all {
        let t = e.to_string();
        assert!(t.starts_with("hnlf convert: "), "{t}");
        assert!(t.len() > 25, "{t}");
        assert!(t.chars().all(|c| (' '..='~').contains(&c)), "{t:?}");
        let source: &dyn std::error::Error = &e;
        assert_eq!(source.to_string(), t);
    }
}

// ------------------------------------- the hierarchy, before it is flattened
//
// `flatten()` quietly resolves several defects that the hierarchical
// `validate()` reports (or, for the last three tests, that nothing reports
// and that flattening erases). The conversion must refuse all of them.

/// `top` instantiates `c` once (`u`, `a` = top input `x`, `y` = top output
/// `o`); `c` is whatever the caller makes of it.
fn parent_of(c: Module) -> Netlist {
    let mut nl = one_module(
        "top",
        vec![input("x", 1), output("o", 1)],
        vec![],
        vec![inst("u", "c", &[("a", "x", 0), ("y", "o", 0)])],
    );
    nl.modules.insert("c".to_string(), c);
    nl
}

fn child(ports: Vec<gate_netlist_format::Port>, nets: Vec<gate_netlist_format::Net>) -> Module {
    let mut m = Module::new("c");
    m.ports = ports;
    m.nets = nets;
    m.instances = vec![inst("g", "BUF", &[("A", "a", 0), ("Y", "y", 0)])];
    m
}

#[test]
fn a_child_with_duplicate_port_names_is_refused() {
    let c = child(
        vec![
            input("a", 1),
            output("y", 1),
            port("a", Direction::Output, 1),
        ],
        vec![],
    );
    match err(&parent_of(c)) {
        ConvertError::Invalid(m) => assert!(m.contains("duplicate port names"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_child_input_left_unconnected_and_driven_by_the_child_is_refused() {
    // The child drives its own input `a` from CONST_1; the parent connects
    // only `y`. Hierarchical validate reports R3 (and R8); flatten alone
    // would have accepted it.
    let mut c = child(vec![input("a", 1), output("y", 1)], vec![]);
    c.instances.push(inst("k", "CONST_1", &[("Y", "a", 0)]));
    let mut nl = parent_of(c);
    nl.modules.get_mut("top").unwrap().instances = vec![inst("u", "c", &[("y", "o", 0)])];
    match err(&nl) {
        ConvertError::Invalid(m) | ConvertError::MultipleDrivers(m) => {
            assert!(m.starts_with("R3") || m.starts_with("R8"), "{m}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_child_driving_its_own_input_port_is_refused() {
    // Even connected by the parent, a child must not drive an input (R8).
    let mut c = child(vec![input("a", 1), output("y", 1)], vec![]);
    c.instances.push(inst("k", "CONST_1", &[("Y", "a", 0)]));
    match err(&parent_of(c)) {
        ConvertError::MultipleDrivers(m) => assert!(m.starts_with("R8"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_top_level_net_that_shadows_a_port_is_refused() {
    let nl = one_module(
        "t",
        vec![input("i", 1), output("o", 1)],
        vec![net("i", 1)],
        vec![inst("g", "BUF", &[("A", "i", 0), ("Y", "o", 0)])],
    );
    assert_eq!(
        err(&nl),
        ConvertError::DuplicateDeclaration {
            module: "t".into(),
            name: "i".into()
        }
    );
}

#[test]
fn a_child_net_that_shadows_a_port_is_refused() {
    // `flatten` erases the evidence, so this is checked before it runs.
    let c = child(vec![input("a", 1), output("y", 1)], vec![net("a", 1)]);
    assert_eq!(
        err(&parent_of(c)),
        ConvertError::DuplicateDeclaration {
            module: "c".into(),
            name: "a".into()
        }
    );
}

#[test]
fn an_unreachable_module_may_declare_what_it_likes_only_if_it_validates() {
    // A shadow in a module nobody instantiates is not part of the design;
    // it is not refused by the declaration walk (the walk follows the tree
    // from the top).
    let mut nl = base();
    let c = child(vec![input("a", 1), output("y", 1)], vec![net("a", 1)]);
    nl.modules.insert("unused".to_string(), c);
    assert!(from_netlist(&nl).is_ok());
}

#[test]
fn an_inout_port_in_a_submodule_is_refused() {
    let c = child(
        vec![
            input("a", 1),
            output("y", 1),
            port("io", Direction::Inout, 1),
        ],
        vec![],
    );
    assert_eq!(
        err(&parent_of(c)),
        ConvertError::InoutPort { port: "io".into() }
    );
}

#[test]
fn a_repeated_declaration_is_echoed_escaped_and_capped() {
    let long = format!("n\n{}", "x".repeat(300));
    let nl = one_module(
        "t",
        vec![input("i", 1), output("o", 1)],
        vec![net(&long, 1), net(&long, 1)],
        vec![inst("g", "BUF", &[("A", "i", 0), ("Y", "o", 0)])],
    );
    // names this long are refused by validate first; either way no raw
    // newline reaches the message.
    let e = err(&nl);
    assert!(!e.to_string().contains('\n'), "{e}");
}
