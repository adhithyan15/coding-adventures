//! CWE-674 (uncontrolled recursion): hierarchy depth, module recursion, and
//! JSON nesting depth. No code path may recurse in proportion to input size.
//!
//! * `flatten` recurses once per hierarchy level, but is capped at
//!   `MAX_HIER_DEPTH` (256), checked *before* descending.
//! * `validate` has no recursion over the hierarchy: modules are analysed in
//!   an explicit-stack post-order walk.
//! * JSON nesting: serde_json refuses documents nested deeper than 128 levels
//!   in any value it actually parses (see the CWE-502 tests).

use gate_netlist_format::{
    Direction, Instance, Module, NetSlice, Netlist, NetlistError, Port, MAX_HIER_DEPTH,
};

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
fn cwe674_hierarchy_depth_over_the_limit_is_an_error() {
    assert!(chain(MAX_HIER_DEPTH).flatten().is_ok());
    for d in [MAX_HIER_DEPTH + 1, MAX_HIER_DEPTH + 50, 5_000] {
        match chain(d).flatten().unwrap_err() {
            NetlistError::LimitExceeded(m) => assert!(m.contains("deeper"), "{m}"),
            other => panic!("{other}"),
        }
    }
}

#[test]
fn cwe674_validate_does_not_recurse_on_deep_hierarchies() {
    // Far deeper than any thread stack could handle recursively.
    let r = chain(20_000).validate();
    assert!(r.ok(), "{:?}", r.errors.iter().take(3).collect::<Vec<_>>());
}

#[test]
fn cwe674_module_recursion_is_rejected_not_followed() {
    // self, mutual, and a long cycle with a tail
    let mut a = Module::new("a");
    a.ports.push(Port::new("i", Direction::Input, 1));
    a.instances
        .push(Instance::new("u", "a").connect("i", NetSlice::single("i", 0)));
    let mut nl = Netlist::new("a");
    nl.modules.insert("a".into(), a);
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::Recursive(_)
    ));
    assert!(nl.validate().errors.iter().any(|e| e.contains("R11")));

    let n = 500usize;
    let mut nl = Netlist::new("r0");
    for i in 0..n {
        let mut m = Module::new(format!("r{i}"));
        m.ports.push(Port::new("i", Direction::Input, 1));
        m.instances.push(
            Instance::new("u", format!("r{}", (i + 1) % n)).connect("i", NetSlice::single("i", 0)),
        );
        nl.modules.insert(m.name.clone(), m);
    }
    // OBSERVED: a cycle longer than MAX_HIER_DEPTH trips the depth limit
    // before the recursion check; either way it is a clean error.
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_) | NetlistError::Recursive(_)
    ));
    // validate terminates and reports R11 once per module on the cycle
    assert_eq!(
        nl.validate()
            .errors
            .iter()
            .filter(|e| e.contains("R11"))
            .count(),
        n
    );
}

#[test]
fn cwe674_json_nesting_beyond_the_parser_limit_is_an_error() {
    for depth in [129usize, 10_000, 1_000_000] {
        let open = "[".repeat(depth);
        let close = "]".repeat(depth);
        let text = format!(
            r#"{{"format":"HNL","top":"t","modules":{{"t":{{"instances":[{{"name":"g","type":"BUF","parameters":{{"p":{open}{close}}}}}]}}}}}}"#
        );
        let e = Netlist::from_json(&text).unwrap_err();
        assert!(
            e.to_string().to_lowercase().contains("recursion limit"),
            "{e}"
        );
        // deep *objects* in a parsed position too
        let objs = "{\"k\":".repeat(depth);
        let text = format!(
            r#"{{"format":"HNL","top":"t","modules":{{"t":{{"instances":[{{"name":"g","type":"BUF","parameters":{{"p":{objs}0{}}}}}]}}}}}}"#,
            "}".repeat(depth)
        );
        assert!(Netlist::from_json(&text).is_err());
    }
}

#[test]
fn cwe674_dropping_and_cloning_deep_values_is_safe() {
    // 120 levels is inside serde_json's limit: parse, clone (flatten) and drop
    // must all work without recursion trouble at that depth.
    let open = "[".repeat(120);
    let close = "]".repeat(120);
    let text = format!(
        r#"{{"format":"HNL","top":"t","modules":{{"t":{{"ports":[{{"name":"a","dir":"input","width":1}}],"nets":[{{"name":"y","width":1}}],"instances":[{{"name":"g","type":"BUF","connections":{{"A":{{"net":"a","bits":[0]}},"Y":{{"net":"y","bits":[0]}}}},"parameters":{{"p":{open}{close}}}}}]}}}}}}"#
    );
    let nl = Netlist::from_json(&text).unwrap();
    let flat = nl.flatten().unwrap();
    assert_eq!(flat, nl);
    drop(flat);
    drop(nl);
}
