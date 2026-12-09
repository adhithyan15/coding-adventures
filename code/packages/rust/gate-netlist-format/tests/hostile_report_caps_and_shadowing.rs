//! Attacks on the analysis caps and on shadowed (duplicate) declarations:
//! diagnostics are capped, oversized summaries degrade to warnings, and
//! duplicate port/net names never confuse the bit numbering.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, Port, BUILTIN_CELL_TYPES, MAX_WIDTH,
};

fn all_bits(net: &str, w: u32) -> NetSlice {
    NetSlice {
        net: net.into(),
        bits: (0..w).collect(),
    }
}

fn nl_of(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn duplicate_port_and_net_names_with_different_widths() {
    // The second `i`/`o` is shadowed by the first (first declaration wins), so
    // its higher bits have no node at all. Nothing may panic or index out of
    // range, in the module itself or when it is instantiated.
    let mut c = Module::new("c");
    c.ports.push(Port::new("i", Direction::Input, 1));
    c.ports.push(Port::new("o", Direction::Output, 1));
    c.ports.push(Port::new("i", Direction::Input, 4));
    c.ports.push(Port::new("o", Direction::Output, 4));
    c.nets.push(Net::new("n", 1));
    c.nets.push(Net::new("n", 3));
    c.instances.push(
        Instance::new("b", "BUF")
            .connect("A", NetSlice::single("i", 0))
            .connect("Y", NetSlice::single("o", 0)),
    );
    let mut t = Module::new("t");
    t.ports.push(Port::new("x", Direction::Input, 1));
    t.ports.push(Port::new("y", Direction::Output, 1));
    t.instances.push(
        Instance::new("u", "c")
            .connect("i", NetSlice::single("x", 0))
            .connect("o", NetSlice::single("y", 0)),
    );
    let nl = nl_of("t", vec![c, t]);
    let r = nl.validate();
    assert!(r.errors.iter().any(|e| e.contains("duplicate port names")));
    assert!(r.errors.iter().any(|e| e.contains("duplicate net names")));
    let _ = nl.flatten();
}

#[test]
fn flatten_skips_a_child_net_that_shadows_a_port() {
    let mut c = Module::new("c");
    c.ports.push(Port::new("p", Direction::Input, 1));
    c.nets.push(Net::new("p", 1)); // same name as the port
    let mut t = Module::new("t");
    t.ports.push(Port::new("x", Direction::Input, 1));
    t.instances
        .push(Instance::new("u", "c").connect("p", NetSlice::single("x", 0)));
    let nl = nl_of("t", vec![c, t]);
    let flat = nl.flatten().unwrap();
    assert!(flat.modules["t"].nets.is_empty()); // no fresh net for the shadowed one
}

#[test]
fn diagnostics_are_capped_per_rule() {
    // R8: 150 bits each driven twice.
    let w = 150u32;
    let mut m = Module::new("t");
    m.ports.push(Port::new("a", Direction::Input, 1));
    m.ports.push(Port::new("y", Direction::Output, w));
    for b in 0..w {
        for k in 0..2 {
            m.instances.push(
                Instance::new(format!("d{b}_{k}"), "BUF")
                    .connect("A", NetSlice::single("a", 0))
                    .connect("Y", NetSlice::single("y", b)),
            );
        }
    }
    let r = nl_of("t", vec![m]).validate();
    assert!(r
        .errors
        .iter()
        .any(|e| e.starts_with("R8") && e.contains("suppressed")));
    assert!(r.errors.iter().filter(|e| e.starts_with("R8")).count() <= 101);

    // R9: 150 reads of undriven bits.
    let mut m = Module::new("t");
    m.ports.push(Port::new("y", Direction::Output, w));
    m.nets.push(Net::new("floating", w));
    for b in 0..w {
        m.instances.push(
            Instance::new(format!("r{b}"), "BUF")
                .connect("A", NetSlice::single("floating", b))
                .connect("Y", NetSlice::single("y", b)),
        );
    }
    let r = nl_of("t", vec![m]).validate();
    assert!(r
        .errors
        .iter()
        .any(|e| e.starts_with("R9") && e.contains("suppressed")));
    assert!(r.errors.iter().filter(|e| e.starts_with("R9")).count() <= 101);

    // R13: a 200-bit undriven output.
    let mut m = Module::new("t");
    m.ports.push(Port::new("y", Direction::Output, 200));
    let r = nl_of("t", vec![m]).validate();
    assert!(r.ok());
    assert!(r.warnings.iter().any(|w| w.contains("suppressed")));
    assert!(r.warnings.len() <= 101);
}

#[test]
fn a_child_with_millions_of_undriven_outputs_gets_no_summary() {
    // 60 output ports x 4,096 bits, all undriven: more undriven bits than the
    // summary cap allows. The parent is told so, instead of the library
    // building a multi-million-entry set.
    let mut c = Module::new("c");
    c.ports.push(Port::new("i", Direction::Input, 1));
    let mut t = Module::new("t");
    t.ports.push(Port::new("x", Direction::Input, 1));
    let mut inst = Instance::new("u", "c").connect("i", NetSlice::single("x", 0));
    for k in 0..60 {
        c.ports
            .push(Port::new(format!("o{k}"), Direction::Output, MAX_WIDTH));
        t.nets.push(Net::new(format!("w{k}"), MAX_WIDTH));
        inst = inst.connect(format!("o{k}"), all_bits(&format!("w{k}"), MAX_WIDTH));
    }
    t.instances.push(inst);
    let r = nl_of("t", vec![c, t]).validate();
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("no combinational summary")),
        "{:?}",
        r.warnings.iter().take(3).collect::<Vec<_>>()
    );
}

/// A module whose every input bit reaches every output bit: w x w summary
/// pairs (160 000 for w = 400, just under the per-summary cap).
fn funnel(name: &str, w: u32) -> Module {
    let mut m = Module::new(name);
    m.ports.push(Port::new("i", Direction::Input, w));
    m.ports.push(Port::new("o", Direction::Output, w));
    m.nets.push(Net::new("t", w));
    m.instances.push(
        Instance::new("t0", "BUF")
            .connect("A", NetSlice::single("i", 0))
            .connect("Y", NetSlice::single("t", 0)),
    );
    for j in 1..w {
        m.instances.push(
            Instance::new(format!("or{j}"), "OR2")
                .connect("A", NetSlice::single("t", j - 1))
                .connect("B", NetSlice::single("i", j))
                .connect("Y", NetSlice::single("t", j)),
        );
    }
    for j in 0..w {
        m.instances.push(
            Instance::new(format!("ob{j}"), "BUF")
                .connect("A", NetSlice::single("t", w - 1))
                .connect("Y", NetSlice::single("o", j)),
        );
    }
    m
}

#[test]
fn a_parent_whose_graph_exceeds_the_edge_cap_skips_r10_with_a_warning() {
    // Seven instances of a 160k-pair child contribute 1.12M dependency edges
    // to the parent, over the 1M per-module cap.
    let w = 400u32;
    let mut t = Module::new("t");
    t.ports.push(Port::new("x", Direction::Input, w));
    for k in 0..7 {
        t.nets.push(Net::new(format!("n{k}"), w));
        t.instances.push(
            Instance::new(format!("u{k}"), "f")
                .connect("i", all_bits("x", w))
                .connect("o", all_bits(&format!("n{k}"), w)),
        );
    }
    let nl = nl_of("t", vec![funnel("f", w), t]);
    let r = nl.validate();
    assert!(
        r.warnings
            .iter()
            .any(|w| w.starts_with("R10") && w.contains("cycle check skipped")),
        "{:?}",
        r.warnings.iter().take(3).collect::<Vec<_>>()
    );
    assert!(!r.errors.iter().any(|e| e.starts_with("R10")));
}

#[test]
fn builtin_cell_signature_helpers() {
    let and = &BUILTIN_CELL_TYPES["AND2"];
    assert!(and.has_pin("A") && and.has_pin("Y") && !and.has_pin("Z"));
    assert_eq!(and.width("A"), 1);
}
