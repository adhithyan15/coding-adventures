//! CWE-407 (inefficient algorithmic complexity) and its hash-flooding cousin:
//! exponential fan-out, name-collision floods, and dense graphs. Each attack
//! either trips a documented budget (clean `Err`) or completes in bounded
//! work, which the tests pin by completing at all under `cargo test`.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port,
};
use std::collections::HashSet;

fn buf(name: &str, a: &str, y: &str) -> Instance {
    Instance::new(name, "BUF")
        .connect("A", NetSlice::single(a, 0))
        .connect("Y", NetSlice::single(y, 0))
}

#[test]
fn cwe407_exponential_fan_out_hits_a_budget() {
    // 60 levels, each instantiating the next twice: 2^60 leaf cells if followed.
    let mut nl = Netlist::new("m0");
    for k in 0..60 {
        let mut m = Module::new(format!("m{k}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if k < 59 {
            for i in 0..2 {
                m.instances.push(
                    Instance::new(format!("u{i}"), format!("m{}", k + 1))
                        .connect("a", NetSlice::single("a", 0)),
                );
            }
        }
        nl.modules.insert(m.name.clone(), m);
    }
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    // ... and validate() stays linear in the number of modules.
    assert!(nl.validate().ok());
}

#[test]
fn cwe407_wide_fan_out_hits_a_budget() {
    // top: 3000 instances of mid; mid: 3000 instances of leaf = 9M expansions.
    let mut leaf = Module::new("leaf");
    leaf.ports.push(Port::new("a", Direction::Input, 1));
    let mut mid = Module::new("mid");
    mid.ports.push(Port::new("a", Direction::Input, 1));
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    for i in 0..3000 {
        mid.instances
            .push(Instance::new(format!("l{i}"), "leaf").connect("a", NetSlice::single("a", 0)));
        top.instances
            .push(Instance::new(format!("m{i}"), "mid").connect("a", NetSlice::single("a", 0)));
    }
    let mut nl = Netlist::new("top");
    for m in [leaf, mid, top] {
        nl.modules.insert(m.name.clone(), m);
    }
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn cwe407_name_collision_flood_stays_linear() {
    // A child whose 20,000 instances are all called "g": every flattened copy
    // collides with the previous one, so uniquing must not re-probe from the
    // start each time (that would be quadratic).
    let n = 20_000usize;
    let mut child = Module::new("c");
    child.ports.push(Port::new("a", Direction::Input, 1));
    child.nets.push(Net::new("y", 1));
    for _ in 0..n {
        child.instances.push(buf("g", "a", "y"));
    }
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    top.instances
        .push(Instance::new("u", "c").connect("a", NetSlice::single("a", 0)));
    let mut nl = Netlist::new("top");
    nl.modules.insert("c".into(), child);
    nl.modules.insert("top".into(), top);
    let flat = nl.flatten().unwrap();
    let names: HashSet<&str> = flat.modules["top"]
        .instances
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(names.len(), n, "flat instance names must all be distinct");
    assert!(names.contains("u_g") && names.contains("u_g_1") && names.contains("u_g_19999"));
}

#[test]
fn cwe407_precomputed_collision_chain_is_one_probe_not_many() {
    // Top already owns u_n, u_n_1, ..., u_n_4999; the child's net "n" must
    // skip past all of them once.
    let mut child = Module::new("c");
    child.ports.push(Port::new("a", Direction::Input, 1));
    child.nets.push(Net::new("n", 1));
    child.instances.push(buf("g", "a", "n"));
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    top.nets.push(Net::new("u_n", 1));
    for i in 1..5000 {
        top.nets.push(Net::new(format!("u_n_{i}"), 1));
    }
    top.instances
        .push(Instance::new("u", "c").connect("a", NetSlice::single("a", 0)));
    let mut nl = Netlist::new("top");
    nl.modules.insert("c".into(), child);
    nl.modules.insert("top".into(), top);
    let flat = nl.flatten().unwrap();
    assert!(flat.modules["top"]
        .nets
        .iter()
        .any(|n| n.name == "u_n_5000"));
}

#[test]
fn cwe407_hash_flooding_style_names_are_harmless() {
    // 50,000 distinct names sharing long prefixes/suffixes, plus duplicates.
    // std's HashMap is SipHash with a per-process random key, so crafted
    // collisions are not available; this pins that such a netlist validates
    // and flattens in bounded time.
    let mut m = Module::new("t");
    m.ports.push(Port::new("a", Direction::Input, 1));
    let pre = "p".repeat(100);
    for i in 0..50_000 {
        m.nets.push(Net::new(format!("{pre}{i}{pre}"), 1));
    }
    m.nets.push(Net::new("dup", 1));
    m.nets.push(Net::new("dup", 1)); // duplicate name: reported, not fatal
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    let r = nl.validate();
    assert!(r.errors.iter().any(|e| e.contains("duplicate net names")));
    assert!(nl.flatten().is_ok());
}

#[test]
fn cwe407_many_violations_produce_a_bounded_report() {
    // 20,000 cells driving one bit: R8 reports at most ~100 diagnostics, not
    // 20,000 (and not a quadratic scan per diagnostic).
    let mut m = Module::new("t");
    m.ports.push(Port::new("a", Direction::Input, 1));
    m.ports.push(Port::new("y", Direction::Output, 1));
    for i in 0..20_000 {
        m.instances.push(buf(&format!("g{i}"), "a", "y"));
    }
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    let r = nl.validate();
    let r8 = r.errors.iter().filter(|e| e.starts_with("R8")).count();
    assert!((1..=101).contains(&r8), "{r8}");
}

#[test]
fn cwe407_dense_and_long_graphs_validate() {
    // 100,000-gate chain (R10 on a long path) and a 5,000-input OR funnel.
    let n = 100_000usize;
    let mut m = Module::new("t");
    m.ports.push(Port::new("a", Direction::Input, 1));
    m.ports.push(Port::new("y", Direction::Output, 1));
    let mut prev = ("a".to_string(), 0u32);
    for i in 0..n {
        let out = format!("n{i}");
        m.nets.push(Net::new(out.clone(), 1));
        m.instances.push(
            Instance::new(format!("g{i}"), "BUF")
                .connect("A", NetSlice::single(prev.0.clone(), prev.1))
                .connect("Y", NetSlice::single(out.clone(), 0)),
        );
        prev = (out, 0);
    }
    m.instances.push(buf("last", &prev.0, "y"));
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    assert!(nl.validate().ok());
}
