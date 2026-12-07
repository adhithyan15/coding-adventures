//! Regression tests for hostile-input hardening: width caps, flatten budgets
//! and hierarchy depth. Every case here used to panic, exhaust memory, or
//! overflow the stack when fed from untrusted JSON.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port, MAX_HIER_DEPTH,
    MAX_WIDTH,
};

fn json_with_width(w: u64) -> String {
    format!(
        r#"{{"format":"HNL","version":"0.1.0","top":"t","modules":{{"t":{{
            "ports":[{{"name":"a","dir":"input","width":{w}}}],
            "nets":[],"instances":[]}}}}}}"#
    )
}

fn raw_port(name: &str, dir: Direction, width: u32) -> Port {
    // Struct literal: skips the asserting constructor, like serde does.
    Port {
        name: name.into(),
        direction: dir,
        width,
    }
}

fn raw_net(name: &str, width: u32) -> Net {
    Net {
        name: name.into(),
        width,
    }
}

fn buf(name: &str, a: &str, y: &str) -> Instance {
    Instance::new(name, "BUF")
        .connect("A", NetSlice::single(a, 0))
        .connect("Y", NetSlice::single(y, 0))
}

#[test]
fn from_json_rejects_zero_width_port_and_net() {
    let e = Netlist::from_json(&json_with_width(0)).unwrap_err();
    assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
    let j = r#"{"format":"HNL","version":"0.1.0","top":"t","modules":{"t":{
        "ports":[],"nets":[{"name":"n","width":0}],"instances":[]}}}"#;
    assert!(matches!(
        Netlist::from_json(j).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn from_json_rejects_huge_widths() {
    for w in [u64::from(MAX_WIDTH) + 1, 4_294_967_295] {
        let e = Netlist::from_json(&json_with_width(w)).unwrap_err();
        assert!(
            matches!(e, NetlistError::LimitExceeded(_)),
            "width {w}: {e}"
        );
    }
    // the cap itself is fine
    assert!(Netlist::from_json(&json_with_width(u64::from(MAX_WIDTH))).is_ok());
}

#[test]
fn programmatic_zero_and_huge_widths_do_not_panic_or_allocate() {
    // zero width, built without the asserting constructor
    let mut m = Module::new("t");
    m.ports.push(raw_port("a", Direction::Input, 0));
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    assert!(nl.validate().errors.iter().any(|e| e.contains("LIMIT")));
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));

    // 4 billion bits
    let mut m = Module::new("t");
    m.nets.push(raw_net("n", u32::MAX));
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    assert!(!nl.validate().ok());
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn many_wide_nets_exceed_the_per_module_bit_budget() {
    // 200 nets x 65536 bits = 13.1M declared bits, each net individually legal.
    let mut m = Module::new("t");
    for i in 0..200 {
        m.nets.push(raw_net(&format!("n{i}"), MAX_WIDTH));
    }
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    let r = nl.validate();
    assert!(
        r.errors.iter().any(|e| e.contains("declared bits")),
        "{:?}",
        r.errors
    );
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

/// `m0` instantiates `m1` twice, `m1` instantiates `m2` twice, ...
fn exponential(levels: usize, leaf_cells: bool) -> Netlist {
    let mut nl = Netlist::new("m0");
    for i in 0..levels {
        let mut m = Module::new(format!("m{i}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if i + 1 < levels {
            for k in 0..2 {
                m.instances.push(
                    Instance::new(format!("u{k}"), format!("m{}", i + 1))
                        .connect("a", NetSlice::single("a", 0)),
                );
            }
        } else if leaf_cells {
            m.nets.push(Net::new("y", 1));
            m.instances.push(buf("b", "a", "y"));
        }
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn exponential_hierarchy_hits_the_flatten_budget_quickly() {
    for leaf_cells in [true, false] {
        let nl = exponential(60, leaf_cells);
        let e = nl.flatten().unwrap_err();
        assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
    }
}

#[test]
fn exponential_hierarchy_validates_without_blowing_up() {
    // validate() analyses each module once (children first), so this is
    // linear in the number of modules, not exponential.
    let r = exponential(60, true).validate();
    assert!(r.ok(), "{:?}", r.errors);
}

fn chain(depth: usize) -> Netlist {
    let mut nl = Netlist::new("c0");
    for i in 0..depth {
        let mut m = Module::new(format!("c{i}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if i + 1 < depth {
            m.instances.push(
                Instance::new("u", format!("c{}", i + 1)).connect("a", NetSlice::single("a", 0)),
            );
        }
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn hierarchy_depth_is_bounded() {
    // Within the bound: fine.
    assert!(chain(MAX_HIER_DEPTH).flatten().is_ok());
    // Beyond it: an error, not a stack overflow.
    let e = chain(MAX_HIER_DEPTH + 50).flatten().unwrap_err();
    assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
    assert!(e.to_string().contains("deeper"));
}

#[test]
fn very_deep_acyclic_hierarchy_validates_without_recursion() {
    let r = chain(3000).validate();
    assert!(r.ok(), "{:?}", r.errors);
}

#[test]
fn flat_bit_budget_is_enforced() {
    // A child with a 65536-bit internal net, instantiated 200 times:
    // 13M flat bits > MAX_FLAT_BITS, although every module is small.
    let mut child = Module::new("wide");
    child.ports.push(Port::new("a", Direction::Input, 1));
    child.nets.push(Net::new("bus", MAX_WIDTH));
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    for i in 0..200 {
        top.instances
            .push(Instance::new(format!("u{i}"), "wide").connect("a", NetSlice::single("a", 0)));
    }
    let mut nl = Netlist::new("top");
    nl.modules.insert("top".into(), top);
    nl.modules.insert("wide".into(), child);
    let e = nl.flatten().unwrap_err();
    assert!(matches!(e, NetlistError::LimitExceeded(_)) && e.to_string().contains("net bits"));
}

#[test]
fn error_display_mentions_the_limit() {
    let e = NetlistError::LimitExceeded("x".into());
    assert!(e.to_string().contains("resource limit"));
}
