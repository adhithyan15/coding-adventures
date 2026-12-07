//! Tests for `Netlist::flatten` and validator rules R8, R9, R10, R13.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port,
};

// ---------------------------------------------------------------- helpers

fn s(net: &str, bit: u32) -> NetSlice {
    NetSlice::single(net, bit)
}

/// Build an instance from `(pin, net, bit)` triples (all 1-bit).
fn cell(name: &str, ty: &str, pins: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for (p, n, b) in pins {
        i.connections.insert((*p).into(), s(n, *b));
    }
    i
}

fn module(name: &str, ports: &[(&str, Direction, u32)], nets: &[(&str, u32)]) -> Module {
    let mut m = Module::new(name);
    for (n, d, w) in ports {
        m.ports.push(Port::new(*n, d.clone(), *w));
    }
    for (n, w) in nets {
        m.nets.push(Net::new(*n, *w));
    }
    m
}

fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

use Direction::{Inout, Input, Output};

/// `inv2`: o = NOT(NOT(i)) through internal net `t`.
fn inv2() -> Module {
    let mut m = module("inv2", &[("i", Input, 1), ("o", Output, 1)], &[("t", 1)]);
    m.instances
        .push(cell("a", "NOT", &[("A", "i", 0), ("Y", "t", 0)]));
    m.instances
        .push(cell("b", "NOT", &[("A", "t", 0), ("Y", "o", 0)]));
    m
}

fn top_with_inv2() -> Netlist {
    let mut top = module("top", &[("x", Input, 1), ("y", Output, 1)], &[("mid", 1)]);
    top.instances
        .push(cell("u1", "inv2", &[("i", "x", 0), ("o", "mid", 0)]));
    top.instances
        .push(cell("buf", "BUF", &[("A", "mid", 0), ("Y", "y", 0)]));
    netlist("top", vec![top, inv2()])
}

fn errs(nl: &Netlist) -> Vec<String> {
    nl.validate().errors
}

fn has(v: &[String], needle: &str) -> bool {
    v.iter().any(|e| e.contains(needle))
}

// ---------------------------------------------------------------- flatten

#[test]
fn flatten_two_levels_renames_and_rewires() {
    let flat = top_with_inv2().flatten().unwrap();
    assert_eq!(flat.modules.len(), 1);
    let m = &flat.modules["top"];
    let names: Vec<&str> = m.instances.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["u1_a", "u1_b", "buf"]);
    // port i -> x, port o -> mid, internal t -> u1_t
    assert_eq!(m.instances[0].connections["A"], s("x", 0));
    assert_eq!(m.instances[0].connections["Y"], s("u1_t", 0));
    assert_eq!(m.instances[1].connections["A"], s("u1_t", 0));
    assert_eq!(m.instances[1].connections["Y"], s("mid", 0));
    let nets: Vec<&str> = m.nets.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(nets, ["mid", "u1_t"]);
    assert!(flat.validate().ok(), "{:?}", flat.validate());
}

#[test]
fn flatten_three_levels() {
    // top -> wrap (instance "w") -> inv2 (instance "core")
    let mut wrap = module("wrap", &[("p", Input, 1), ("q", Output, 1)], &[("mid", 1)]);
    wrap.instances
        .push(cell("core", "inv2", &[("i", "p", 0), ("o", "mid", 0)]));
    wrap.instances
        .push(cell("buf", "BUF", &[("A", "mid", 0), ("Y", "q", 0)]));
    let mut top = module("top", &[("x", Input, 1), ("y", Output, 1)], &[]);
    top.instances
        .push(cell("w", "wrap", &[("p", "x", 0), ("q", "y", 0)]));
    let nl = netlist("top", vec![top, wrap, inv2()]);
    assert!(nl.validate().ok());

    let flat = nl.flatten().unwrap();
    let m = &flat.modules["top"];
    let names: Vec<&str> = m.instances.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["w_core_a", "w_core_b", "w_buf"]);
    let nets: Vec<&str> = m.nets.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(nets, ["w_mid", "w_core_t"]);
    assert_eq!(m.instances[0].connections["A"], s("x", 0));
    assert_eq!(m.instances[2].connections["Y"], s("y", 0));
    assert!(flat.validate().ok(), "{:?}", flat.validate());
}

#[test]
fn flatten_module_instantiated_twice_gets_distinct_names() {
    let mut top = module("top", &[("x", Input, 1), ("y", Output, 1)], &[("m", 1)]);
    top.instances
        .push(cell("u1", "inv2", &[("i", "x", 0), ("o", "m", 0)]));
    top.instances
        .push(cell("u2", "inv2", &[("i", "m", 0), ("o", "y", 0)]));
    let nl = netlist("top", vec![top, inv2()]);
    let flat = nl.flatten().unwrap();
    let m = &flat.modules["top"];
    let names: Vec<&str> = m.instances.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["u1_a", "u1_b", "u2_a", "u2_b"]);
    let nets: Vec<&str> = m.nets.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(nets, ["m", "u1_t", "u2_t"]);
    assert!(flat.validate().ok());
}

#[test]
fn flatten_multibit_ports_and_slices() {
    // swap2: o[0] = d[1], o[1] = d[0]  (a 2-bit bus connection through BUFs)
    let mut swap = module("swap2", &[("d", Input, 2), ("o", Output, 2)], &[]);
    swap.instances
        .push(cell("b0", "BUF", &[("A", "d", 1), ("Y", "o", 0)]));
    swap.instances
        .push(cell("b1", "BUF", &[("A", "d", 0), ("Y", "o", 1)]));
    // top feeds swap2.d from bus[3:2]... as bits [2,3] on a 4-bit bus, and
    // swap2.o to two *different* nets via an intermediate 2-bit net.
    let mut top = module(
        "top",
        &[("bus", Input, 4), ("out", Output, 2)],
        &[("mid", 2)],
    );
    let mut u = Instance::new("u", "swap2");
    // bits[i] is pin bit i: d[0] = bus[3], d[1] = bus[2]
    u.connections.insert(
        "d".into(),
        NetSlice {
            net: "bus".into(),
            bits: vec![3, 2],
        },
    );
    u.connections.insert(
        "o".into(),
        NetSlice {
            net: "mid".into(),
            bits: vec![0, 1],
        },
    );
    top.instances.push(u);
    top.instances
        .push(cell("c0", "BUF", &[("A", "mid", 0), ("Y", "out", 0)]));
    top.instances
        .push(cell("c1", "BUF", &[("A", "mid", 1), ("Y", "out", 1)]));
    let nl = netlist("top", vec![top, swap]);
    assert!(nl.validate().ok(), "{:?}", nl.validate());

    let flat = nl.flatten().unwrap();
    let m = &flat.modules["top"];
    // u_b0: A = d[1] = bus[2], Y = o[0] = mid[0]
    assert_eq!(m.instances[0].name, "u_b0");
    assert_eq!(m.instances[0].connections["A"], s("bus", 2));
    assert_eq!(m.instances[0].connections["Y"], s("mid", 0));
    // u_b1: A = d[0] = bus[3], Y = o[1] = mid[1]
    assert_eq!(m.instances[1].connections["A"], s("bus", 3));
    assert_eq!(m.instances[1].connections["Y"], s("mid", 1));
    assert!(flat.validate().ok());
}

#[test]
fn flatten_unconnected_child_port_gets_a_fresh_net() {
    // `d` is left unconnected: R3 flags it in validate, but flatten still
    // gives its bits a fresh 2-wide net so the netlist stays well formed.
    let mut child = module("pair", &[("d", Input, 2), ("o", Output, 1)], &[]);
    child.instances.push(cell(
        "g",
        "AND2",
        &[("A", "d", 0), ("B", "d", 1), ("Y", "o", 0)],
    ));
    let mut top = module("top", &[("y", Output, 1)], &[]);
    top.instances.push(cell("u", "pair", &[("o", "y", 0)]));
    let nl = netlist("top", vec![top, child]);
    let flat = nl.flatten().unwrap();
    let m = &flat.modules["top"];
    assert!(m.nets.iter().any(|n| n.name == "u_d" && n.width == 2));
    assert_eq!(m.instances[0].connections["A"], s("u_d", 0));
    assert_eq!(m.instances[0].connections["B"], s("u_d", 1));
    // ... and the now-undriven reads are caught by R9.
    assert!(has(&errs(&flat), "R9"));
}

#[test]
fn flatten_flat_netlist_is_identity() {
    let mut top = module("top", &[("a", Input, 1), ("y", Output, 1)], &[("n", 1)]);
    top.instances
        .push(cell("g1", "NOT", &[("A", "a", 0), ("Y", "n", 0)]));
    top.instances
        .push(cell("g2", "NOT", &[("A", "n", 0), ("Y", "y", 0)]));
    let nl = netlist("top", vec![top]);
    assert_eq!(nl.flatten().unwrap(), nl);
}

#[test]
fn flatten_is_deterministic_and_drops_unused_modules() {
    let nl = top_with_inv2();
    let a = nl.flatten().unwrap();
    let b = nl.flatten().unwrap();
    assert_eq!(a, b);
    assert_eq!(a.to_json().unwrap().len(), b.to_json().unwrap().len());
    // stats after flatten: only primitives
    let st = a.stats();
    assert_eq!(st.total_cells, 3);
    assert_eq!(st.cell_counts["NOT"], 2);
}

#[test]
fn flatten_resolves_name_collisions_deterministically() {
    // instance "a_b" with net "c" and instance "a" with net "b_c" both want
    // the flat net name "a_b_c".
    let mut leaf = module(
        "leaf",
        &[("i", Input, 1), ("o", Output, 1)],
        &[("c", 1), ("b_c", 1)],
    );
    leaf.instances
        .push(cell("g", "BUF", &[("A", "i", 0), ("Y", "c", 0)]));
    leaf.instances
        .push(cell("h", "BUF", &[("A", "c", 0), ("Y", "b_c", 0)]));
    leaf.instances
        .push(cell("k", "BUF", &[("A", "b_c", 0), ("Y", "o", 0)]));
    let mut top = module("top", &[("x", Input, 1), ("y", Output, 1)], &[("m", 1)]);
    top.instances
        .push(cell("a_b", "leaf", &[("i", "x", 0), ("o", "m", 0)]));
    top.instances
        .push(cell("a", "leaf", &[("i", "m", 0), ("o", "y", 0)]));
    let nl = netlist("top", vec![top, leaf]);
    let flat = nl.flatten().unwrap();
    let m = &flat.modules["top"];
    let mut nets: Vec<&str> = m.nets.iter().map(|n| n.name.as_str()).collect();
    let n = nets.len();
    nets.sort();
    nets.dedup();
    assert_eq!(nets.len(), n, "net names must be unique");
    assert!(m.nets.iter().any(|n| n.name == "a_b_c_1"));
    let mut names: Vec<&str> = m.instances.iter().map(|i| i.name.as_str()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 6);
    assert!(flat.validate().ok(), "{:?}", flat.validate());
}

#[test]
fn flatten_passes_inout_ports_through() {
    let mut child = module("pad", &[("io", Inout, 1), ("o", Output, 1)], &[]);
    child
        .instances
        .push(cell("b", "BUF", &[("A", "io", 0), ("Y", "o", 0)]));
    let mut top = module("top", &[("p", Inout, 1), ("y", Output, 1)], &[]);
    top.instances
        .push(cell("u", "pad", &[("io", "p", 0), ("o", "y", 0)]));
    let nl = netlist("top", vec![top, child]);
    let flat = nl.flatten().unwrap();
    assert_eq!(flat.modules["top"].instances[0].connections["A"], s("p", 0));
    assert!(flat.validate().ok(), "{:?}", flat.validate());
}

#[test]
fn flatten_rejects_unknown_top() {
    let nl = Netlist::new("nope");
    let e = nl.flatten().unwrap_err();
    assert!(matches!(e, NetlistError::UnknownTop(_)));
    assert!(e.to_string().contains("nope"));
}

#[test]
fn flatten_rejects_unknown_module() {
    let mut top = module("top", &[("x", Input, 1)], &[]);
    top.instances.push(cell("u", "MYSTERY", &[("i", "x", 0)]));
    let e = netlist("top", vec![top]).flatten().unwrap_err();
    assert!(matches!(e, NetlistError::UnknownModule { .. }));
    assert!(e.to_string().contains("MYSTERY"));
}

#[test]
fn flatten_rejects_recursion() {
    let mut a = module("a", &[("i", Input, 1)], &[]);
    a.instances.push(cell("u", "b", &[("i", "i", 0)]));
    let mut b = module("b", &[("i", Input, 1)], &[]);
    b.instances.push(cell("u", "a", &[("i", "i", 0)]));
    let nl = netlist("a", vec![a, b]);
    let e = nl.flatten().unwrap_err();
    assert!(matches!(e, NetlistError::Recursive(_)));
    assert!(e.to_string().contains("itself"));
    // direct self instantiation
    let mut c = module("c", &[("i", Input, 1)], &[]);
    c.instances.push(cell("u", "c", &[("i", "i", 0)]));
    assert!(matches!(
        netlist("c", vec![c]).flatten().unwrap_err(),
        NetlistError::Recursive(_)
    ));
}

#[test]
fn flatten_rejects_width_mismatch() {
    let mut top = module("top", &[("bus", Input, 2), ("y", Output, 1)], &[("m", 1)]);
    let mut u = Instance::new("u", "inv2");
    u.connections.insert(
        "i".into(),
        NetSlice {
            net: "bus".into(),
            bits: vec![0, 1],
        },
    );
    u.connections.insert("o".into(), s("m", 0));
    top.instances.push(u);
    let e = netlist("top", vec![top, inv2()]).flatten().unwrap_err();
    assert!(matches!(e, NetlistError::WidthMismatch(_)));
    assert!(e.to_string().contains("width"));
}

#[test]
fn flatten_rejects_malformed_connections() {
    // undeclared net
    let mut top = module("top", &[("x", Input, 1)], &[]);
    top.instances.push(cell("g", "NOT", &[("A", "ghost", 0)]));
    let e = netlist("top", vec![top]).flatten().unwrap_err();
    assert!(matches!(e, NetlistError::Malformed(_)));
    // bit out of range
    let mut top = module("top", &[("x", Input, 1)], &[]);
    top.instances.push(cell("g", "NOT", &[("A", "x", 5)]));
    assert!(matches!(
        netlist("top", vec![top]).flatten().unwrap_err(),
        NetlistError::Malformed(_)
    ));
    // pin not on the cell
    let mut top = module("top", &[("x", Input, 1)], &[]);
    top.instances.push(cell("g", "NOT", &[("Z", "x", 0)]));
    let e = netlist("top", vec![top]).flatten().unwrap_err();
    assert!(e.to_string().contains("not declared"));
    // inside a child module too
    let mut bad = module("bad", &[("i", Input, 1)], &[]);
    bad.instances.push(cell("g", "NOT", &[("A", "nope", 0)]));
    let mut top = module("top", &[("x", Input, 1)], &[]);
    top.instances.push(cell("u", "bad", &[("i", "x", 0)]));
    assert!(netlist("top", vec![top, bad]).flatten().is_err());
}

// ---------------------------------------------------------------- R8

#[test]
fn r8_two_cells_driving_one_bit_is_an_error() {
    let mut top = module("top", &[("a", Input, 1), ("y", Output, 1)], &[]);
    top.instances
        .push(cell("g1", "NOT", &[("A", "a", 0), ("Y", "y", 0)]));
    top.instances
        .push(cell("g2", "BUF", &[("A", "a", 0), ("Y", "y", 0)]));
    let e = errs(&netlist("top", vec![top]));
    assert!(
        has(&e, "R8") && has(&e, "y[0]") && has(&e, "g1.Y") && has(&e, "g2.Y"),
        "{e:?}"
    );
}

#[test]
fn r8_driving_an_input_port_is_an_error() {
    let mut top = module("top", &[("a", Input, 1), ("b", Input, 1)], &[]);
    top.instances
        .push(cell("g", "NOT", &[("A", "b", 0), ("Y", "a", 0)]));
    let e = errs(&netlist("top", vec![top]));
    assert!(has(&e, "R8") && has(&e, "input port a"), "{e:?}");
}

#[test]
fn r8_distinct_bits_of_one_bus_are_fine() {
    let mut top = module("top", &[("a", Input, 1), ("y", Output, 2)], &[]);
    top.instances
        .push(cell("g1", "NOT", &[("A", "a", 0), ("Y", "y", 0)]));
    top.instances
        .push(cell("g2", "BUF", &[("A", "a", 0), ("Y", "y", 1)]));
    let r = netlist("top", vec![top]).validate();
    assert!(r.ok(), "{r:?}");
}

#[test]
fn r8_tbuf_bus_is_exempt_but_mixed_is_not() {
    let mut top = module(
        "top",
        &[
            ("a", Input, 1),
            ("b", Input, 1),
            ("e1", Input, 1),
            ("e2", Input, 1),
            ("y", Output, 1),
        ],
        &[],
    );
    top.instances.push(cell(
        "t1",
        "TBUF",
        &[("A", "a", 0), ("OE", "e1", 0), ("Y", "y", 0)],
    ));
    top.instances.push(cell(
        "t2",
        "TBUF",
        &[("A", "b", 0), ("OE", "e2", 0), ("Y", "y", 0)],
    ));
    assert!(netlist("top", vec![top.clone()]).validate().ok());
    top.instances.push(cell(
        "g",
        "AND2",
        &[("A", "a", 0), ("B", "b", 0), ("Y", "y", 0)],
    ));
    assert!(has(&errs(&netlist("top", vec![top])), "R8"));
}

#[test]
fn r8_user_module_output_counts_as_driver() {
    let mut top = module("top", &[("x", Input, 1), ("y", Output, 1)], &[]);
    top.instances
        .push(cell("u", "inv2", &[("i", "x", 0), ("o", "y", 0)]));
    top.instances
        .push(cell("g", "BUF", &[("A", "x", 0), ("Y", "y", 0)]));
    let e = errs(&netlist("top", vec![top, inv2()]));
    assert!(has(&e, "R8") && has(&e, "u.o"), "{e:?}");
}

// ---------------------------------------------------------------- R9 / R13

#[test]
fn r9_undriven_read_is_an_error() {
    let mut top = module("top", &[("y", Output, 1)], &[("floating", 1)]);
    top.instances
        .push(cell("g", "NOT", &[("A", "floating", 0), ("Y", "y", 0)]));
    let e = errs(&netlist("top", vec![top]));
    assert!(
        has(&e, "R9") && has(&e, "floating[0]") && has(&e, "instance g.A"),
        "{e:?}"
    );
}

#[test]
fn r9_const_cells_and_ports_are_drivers() {
    let mut top = module("top", &[("y", Output, 1)], &[("one", 1)]);
    top.instances.push(cell("k", "CONST_1", &[("Y", "one", 0)]));
    top.instances
        .push(cell("g", "NOT", &[("A", "one", 0), ("Y", "y", 0)]));
    assert!(netlist("top", vec![top]).validate().ok());
}

#[test]
fn r9_partially_driven_bus_flags_only_the_missing_bit() {
    let mut top = module("top", &[("a", Input, 1), ("y", Output, 1)], &[("bus", 2)]);
    top.instances
        .push(cell("d", "BUF", &[("A", "a", 0), ("Y", "bus", 0)]));
    top.instances.push(cell(
        "g",
        "AND2",
        &[("A", "bus", 0), ("B", "bus", 1), ("Y", "y", 0)],
    ));
    let e = errs(&netlist("top", vec![top]));
    assert_eq!(e.iter().filter(|m| m.starts_with("R9")).count(), 1, "{e:?}");
    assert!(has(&e, "bus[1]"));
}

#[test]
fn r9_inout_is_treated_as_externally_driven() {
    let mut top = module("top", &[("p", Inout, 1), ("y", Output, 1)], &[]);
    top.instances
        .push(cell("g", "NOT", &[("A", "p", 0), ("Y", "y", 0)]));
    assert!(netlist("top", vec![top]).validate().ok());
}

#[test]
fn r9_unconnected_user_module_input_is_flagged_via_r3_not_double_reported() {
    // instance pin never connected: R3 reports it; R9 has no node to blame.
    let mut top = module("top", &[("y", Output, 1)], &[]);
    top.instances.push(cell("u", "inv2", &[("o", "y", 0)]));
    let e = errs(&netlist("top", vec![top, inv2()]));
    assert!(has(&e, "R3"));
    assert!(!has(&e, "R9"));
}

#[test]
fn r13_undriven_output_port_is_a_warning_not_an_error() {
    let top = module("top", &[("a", Input, 1), ("y", Output, 2)], &[]);
    let r = netlist("top", vec![top]).validate();
    assert!(r.ok());
    assert_eq!(r.warnings.len(), 2);
    assert!(r.warnings[0].contains("R13") && r.warnings[0].contains("y[0]"));
}

#[test]
fn r13_driven_output_has_no_warning() {
    let r = top_with_inv2().validate();
    assert!(r.ok() && r.warnings.is_empty(), "{r:?}");
}

// ---------------------------------------------------------------- R10

fn ring(n: usize, with_dff: bool) -> Netlist {
    // n NOT gates in a ring over nets r0..r{n-1}; optionally one DFF cut.
    let nets: Vec<String> = (0..n).map(|i| format!("r{i}")).collect();
    let net_refs: Vec<(&str, u32)> = nets.iter().map(|s| (s.as_str(), 1)).collect();
    let mut top = module("top", &[("clk", Input, 1)], &net_refs);
    for i in 0..n {
        let from = &nets[i];
        let to = &nets[(i + 1) % n];
        if with_dff && i == 0 {
            top.instances.push(cell(
                &format!("ff{i}"),
                "DFF",
                &[("D", from, 0), ("CLK", "clk", 0), ("Q", to, 0)],
            ));
        } else {
            top.instances.push(cell(
                &format!("g{i}"),
                "NOT",
                &[("A", from, 0), ("Y", to, 0)],
            ));
        }
    }
    netlist("top", vec![top])
}

#[test]
fn r10_self_loop_is_a_cycle() {
    let mut top = module("top", &[("a", Input, 1)], &[("n", 1)]);
    top.instances.push(cell(
        "x",
        "XOR2",
        &[("A", "n", 0), ("B", "a", 0), ("Y", "n", 0)],
    ));
    let e = errs(&netlist("top", vec![top]));
    assert!(has(&e, "R10") && has(&e, "n[0] -> n[0]"), "{e:?}");
}

#[test]
fn r10_ring_oscillator_is_a_cycle_and_names_a_path() {
    let e = errs(&ring(20, false));
    let r10: Vec<_> = e.iter().filter(|m| m.starts_with("R10")).collect();
    assert_eq!(r10.len(), 1, "exactly one cycle reported: {e:?}");
    assert_eq!(r10[0].matches(" -> ").count(), 20);
}

#[test]
fn r10_ring_broken_by_dff_passes() {
    let r = ring(20, true).validate();
    // Only R9/R10-relevant: the ring must validate cleanly.
    assert!(r.ok(), "{r:?}");
}

#[test]
fn r10_dlatch_and_sequential_feedback_pass() {
    // counter bit: Q -> NOT -> D
    let mut top = module("top", &[("clk", Input, 1), ("q", Output, 1)], &[("d", 1)]);
    top.instances.push(cell(
        "ff",
        "DFF_R",
        &[
            ("D", "d", 0),
            ("CLK", "clk", 0),
            ("R", "clk", 0),
            ("Q", "q", 0),
        ],
    ));
    top.instances
        .push(cell("n", "NOT", &[("A", "q", 0), ("Y", "d", 0)]));
    assert!(netlist("top", vec![top]).validate().ok());
    // latch feedback
    let mut top = module("top", &[("en", Input, 1), ("q", Output, 1)], &[("d", 1)]);
    top.instances.push(cell(
        "l",
        "DLATCH",
        &[("D", "d", 0), ("EN", "en", 0), ("Q", "q", 0)],
    ));
    top.instances
        .push(cell("n", "NOT", &[("A", "q", 0), ("Y", "d", 0)]));
    assert!(netlist("top", vec![top]).validate().ok());
}

#[test]
fn r10_cycle_through_a_combinational_child_module() {
    // top: y = inv2(y)  -> combinational loop crossing the hierarchy
    let mut top = module("top", &[("a", Input, 1)], &[("n", 1)]);
    top.instances
        .push(cell("u", "inv2", &[("i", "n", 0), ("o", "n", 0)]));
    let e = errs(&netlist("top", vec![top, inv2()]));
    assert!(has(&e, "R10"), "{e:?}");
}

#[test]
fn r10_child_with_registered_output_does_not_make_a_cycle() {
    // reg: o = DFF(i).  top feeds o back to i through a NOT: legal.
    let mut reg = module(
        "reg",
        &[("i", Input, 1), ("clk", Input, 1), ("o", Output, 1)],
        &[],
    );
    reg.instances.push(cell(
        "ff",
        "DFF",
        &[("D", "i", 0), ("CLK", "clk", 0), ("Q", "o", 0)],
    ));
    let mut top = module("top", &[("clk", Input, 1)], &[("p", 1), ("q", 1)]);
    top.instances.push(cell(
        "u",
        "reg",
        &[("i", "p", 0), ("clk", "clk", 0), ("o", "q", 0)],
    ));
    top.instances
        .push(cell("n", "NOT", &[("A", "q", 0), ("Y", "p", 0)]));
    let nl = netlist("top", vec![top, reg]);
    assert!(nl.validate().ok(), "{:?}", nl.validate());
    assert!(nl.flatten().unwrap().validate().ok());
}

#[test]
fn r10_hierarchical_cycle_survives_flatten() {
    let mut top = module("top", &[("a", Input, 1)], &[("n", 1)]);
    top.instances
        .push(cell("u", "inv2", &[("i", "n", 0), ("o", "n", 0)]));
    let flat = netlist("top", vec![top, inv2()]).flatten().unwrap();
    assert!(has(&errs(&flat), "R10"));
}

#[test]
fn r10_deep_chain_does_not_overflow_the_stack() {
    // 5_000 BUFs in a line: an iterative algorithm handles it.
    let n = 5_000usize;
    let nets: Vec<String> = (0..=n).map(|i| format!("w{i}")).collect();
    let mut top = module("top", &[("a", Input, 1), ("y", Output, 1)], &[]);
    for nm in &nets {
        top.nets.push(Net::new(nm.as_str(), 1));
    }
    top.instances
        .push(cell("in", "BUF", &[("A", "a", 0), ("Y", "w0", 0)]));
    for i in 0..n {
        top.instances.push(cell(
            &format!("b{i}"),
            "BUF",
            &[("A", &nets[i], 0), ("Y", &nets[i + 1], 0)],
        ));
    }
    top.instances
        .push(cell("out", "BUF", &[("A", &nets[n], 0), ("Y", "y", 0)]));
    assert!(netlist("top", vec![top]).validate().ok());
}

#[test]
fn rules_ignore_broken_connections_gracefully() {
    // Unknown net, bad bit, wrong width, unknown cell: other rules report;
    // the connectivity rules must simply not panic.
    let mut top = module(
        "top",
        &[("a", Input, 1), ("y", Output, 1)],
        &[("dup", 1), ("dup", 1)],
    );
    top.instances
        .push(cell("g1", "NOT", &[("A", "ghost", 0), ("Y", "y", 0)]));
    top.instances
        .push(cell("g2", "NOT", &[("A", "a", 9), ("Y", "dup", 0)]));
    top.instances.push(cell("g3", "WAT", &[("A", "a", 0)]));
    let mut wide = Instance::new("g4", "NOT");
    wide.connections.insert(
        "A".into(),
        NetSlice {
            net: "a".into(),
            bits: vec![0, 0],
        },
    );
    top.instances.push(wide);
    let e = errs(&netlist("top", vec![top]));
    assert!(has(&e, "R6") && has(&e, "R7") && has(&e, "R2") && has(&e, "R5"));
}

#[test]
fn recursion_does_not_hang_r10() {
    let mut a = module("a", &[("i", Input, 1)], &[]);
    a.instances.push(cell("u", "a", &[("i", "i", 0)]));
    let e = errs(&netlist("a", vec![a]));
    assert!(has(&e, "R11"));
}

#[test]
fn json_round_trip_then_flatten() {
    let nl = top_with_inv2();
    let back = Netlist::from_json(&nl.to_json().unwrap()).unwrap();
    assert_eq!(back.flatten().unwrap().modules["top"].instances.len(), 3);
}
