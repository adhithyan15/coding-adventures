//! CWE-674 (uncontrolled recursion): hierarchy depth, module recursion, and
//! JSON nesting depth. No code path may recurse in proportion to input size.
//!
//! * `flatten` descends with an explicit work stack (heap frames), so its
//!   native stack use is constant; `MAX_HIER_DEPTH` (64) bounds the heap.
//!   A depth cap alone is not a stack bound - the *caller* chooses the thread
//!   stack size - so the tests below run on a 64 KiB stack.
//! * `validate` has no recursion over the hierarchy: modules are analysed in
//!   an explicit-stack post-order walk, and cycle search, SCC and summary
//!   building are iterative.
//! * JSON nesting: an iterative pre-scan refuses documents nested deeper
//!   than `MAX_JSON_DEPTH` (12) before the recursive parser runs (see the
//!   CWE-502 tests); the parser's own depth limit is a second layer.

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
    for d in [MAX_HIER_DEPTH + 1, MAX_HIER_DEPTH + 50, 4_000] {
        match chain(d).flatten().unwrap_err() {
            NetlistError::LimitExceeded(m) => assert!(m.contains("deeper"), "{m}"),
            other => panic!("{other}"),
        }
    }
}

#[test]
fn cwe674_validate_does_not_recurse_on_deep_hierarchies() {
    // A 4,000-module chain (just under `MAX_MODULES`). The 64 KiB-stack test
    // below is the stronger non-recursion check.
    let r = chain(4_000).validate();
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
    // validate terminates and reports R11 for the modules on the cycle, up to
    // the per-rule cap, then one "suppressed" note (the report stays bounded
    // however many modules are on the cycle).
    let r11: Vec<String> = nl
        .validate()
        .errors
        .into_iter()
        .filter(|e| e.contains("R11"))
        .collect();
    assert_eq!(r11.len(), gate_netlist_format::MAX_DIAGNOSTICS_PER_RULE + 1);
    assert!(r11.last().unwrap().contains("suppressed"));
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
            matches!(e, gate_netlist_format::NetlistError::LimitExceeded(_)),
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
fn cwe674_dropping_and_cloning_scalar_parameters_is_safe() {
    // Parameters are scalars now, so no nested value exists to clone or drop
    // recursively. A deeply nested *unknown* field (skipped, never stored) at
    // the deepest accepted level parses, flattens and drops fine.
    let open = "[".repeat(11);
    let close = "]".repeat(11);
    let text = format!(
        r#"{{"format":"HNL","top":"t","junk":{open}{close},"modules":{{"t":{{"ports":[{{"name":"a","dir":"input","width":1}}],"nets":[{{"name":"y","width":1}}],"instances":[{{"name":"g","type":"BUF","connections":{{"A":{{"net":"a","bits":[0]}},"Y":{{"net":"y","bits":[0]}}}},"parameters":{{"p":1,"s":"x"}}}}]}}}}}}"#
    );
    let nl = Netlist::from_json(&text).unwrap();
    let flat = nl.flatten().unwrap();
    assert_eq!(flat, nl);
    drop(flat);
    drop(nl);
}

#[test]
fn cwe674_programmatic_deep_parameter_values_are_refused_before_cloning() {
    // A caller-built (not parsed) value nested 5000 deep: flatten would clone
    // it, validate would walk it. Both refuse it up front, iteratively.
    let mut v = gate_netlist_format::JsonValue::Null;
    for _ in 0..5000 {
        v = gate_netlist_format::JsonValue::Array(vec![v]);
    }
    let mut m = gate_netlist_format::Module::new("t");
    let mut g = gate_netlist_format::Instance::new("g", "CONST_0");
    g.parameters.insert("p".into(), v);
    m.instances.push(g);
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    assert!(matches!(
        nl.flatten().unwrap_err(),
        gate_netlist_format::NetlistError::LimitExceeded(_)
    ));
    assert!(nl.validate().errors.iter().any(|e| e.starts_with("LIMIT")));
}

// ---------------------------------------------------------------------------
// Constant native stack: everything below runs on a 64 KiB thread stack, in a
// debug build (the biggest frames). A stack overflow aborts the whole test
// binary, so these tests cannot pass by accident.
// ---------------------------------------------------------------------------

fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("thread panicked")
}

/// `chain(depth)` with a leaf cell at the bottom so flatten has output.
fn chain_with_leaf(depth: usize) -> Netlist {
    let mut nl = chain(depth);
    let last = nl.modules.get_mut(&format!("c{}", depth - 1)).unwrap();
    last.nets.push(gate_netlist_format::Net::new("y", 1));
    last.instances.push(
        Instance::new("g", "BUF")
            .connect("A", NetSlice::single("a", 0))
            .connect("Y", NetSlice::single("y", 0)),
    );
    nl
}

#[test]
fn cwe674_flatten_and_validate_at_max_depth_on_a_64k_stack() {
    on_small_stack(|| {
        let nl = chain_with_leaf(MAX_HIER_DEPTH);
        let flat = nl.flatten().expect("flatten at MAX_HIER_DEPTH");
        let top = &flat.modules["c0"];
        assert_eq!(top.instances.len(), 1);
        assert!(top.instances[0].name.starts_with("u_u_"));
        let r = nl.validate();
        assert!(r.ok(), "{:?}", r.errors.iter().take(3).collect::<Vec<_>>());
        // parse + serialise on the same small stack
        let text = nl.to_json().unwrap();
        let back = Netlist::from_json(&text).expect("from_json");
        assert_eq!(back.flatten().unwrap(), flat);
    });
}

#[test]
fn cwe674_depth_over_the_limit_is_a_clean_error_on_a_64k_stack() {
    on_small_stack(|| {
        for d in [MAX_HIER_DEPTH + 1, MAX_HIER_DEPTH + 50, 4_000] {
            let nl = chain_with_leaf(d);
            match nl.flatten().unwrap_err() {
                NetlistError::LimitExceeded(m) => assert!(m.contains("deeper"), "{m}"),
                other => panic!("{other}"),
            }
            // validate has no depth limit of its own: it just must not recurse
            let r = nl.validate();
            assert!(r.ok(), "{:?}", r.errors.iter().take(3).collect::<Vec<_>>());
        }
    });
}

#[test]
fn cwe674_module_cycles_and_json_nesting_on_a_64k_stack() {
    on_small_stack(|| {
        // a self-instantiating module: R11 / Recursive, no stack growth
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

        // hostile JSON nesting is refused by the iterative pre-scan
        for depth in [25usize, 1_000, 1_000_000] {
            let text = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
            assert!(Netlist::from_json(&text).is_err());
            let objs = format!("{}0{}", "{\"a\":".repeat(depth), "}".repeat(depth));
            assert!(Netlist::from_json(&objs).is_err());
        }
        // ... and the deepest accepted document parses on the small stack
        let open = "[".repeat(11);
        let close = "]".repeat(11);
        let text = format!(
            r#"{{"format":"HNL","top":"t","junk":{open}{close},"modules":{{"t":{{"instances":[{{"name":"g","type":"CONST_0","parameters":{{"p":1}}}}]}}}}}}"#
        );
        let nl = Netlist::from_json(&text).expect("depth 12 is accepted");
        assert_eq!(nl.flatten().unwrap(), nl);
    });
}
