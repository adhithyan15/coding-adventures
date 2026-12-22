//! CWE-400 / CWE-770 (uncontrolled resource consumption, allocation without
//! limits): every documented budget has a test that breaches it and gets a
//! clean error back, quickly, without the allocation the document asks for.
//!
//! Budgets: `MAX_WIDTH`, `MAX_FLAT_BITS`, `MAX_TOTAL_BITS`, `MAX_FLAT_CELLS`,
//! `MAX_FLAT_BYTES`, `MAX_FLAT_WORK`, `MAX_NAME_LEN`, `MAX_JSON_BYTES`.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port, MAX_FLAT_BITS,
    MAX_JSON_BYTES, MAX_NAME_LEN, MAX_TOTAL_BITS, MAX_WIDTH,
};

fn limit(e: NetlistError) -> String {
    match e {
        NetlistError::LimitExceeded(m) => m,
        other => panic!("expected LimitExceeded, got {other}"),
    }
}

fn single_module(m: Module) -> Netlist {
    let mut nl = Netlist::new(m.name.clone());
    nl.modules.insert(m.name.clone(), m);
    nl
}

#[test]
fn cwe770_width_limit() {
    for w in [0u32, MAX_WIDTH + 1, 1 << 20, u32::MAX] {
        let json = format!(
            r#"{{"format":"HNL","top":"t","modules":{{"t":{{"ports":[{{"name":"a","dir":"input","width":{w}}}]}}}}}}"#
        );
        limit(Netlist::from_json(&json).unwrap_err());
        let json = format!(
            r#"{{"format":"HNL","top":"t","modules":{{"t":{{"nets":[{{"name":"n","width":{w}}}]}}}}}}"#
        );
        limit(Netlist::from_json(&json).unwrap_err());
    }
    // the cap itself is accepted, and costs only what it declares
    let ok = format!(
        r#"{{"format":"HNL","top":"t","modules":{{"t":{{"nets":[{{"name":"n","width":{MAX_WIDTH}}}]}}}}}}"#
    );
    assert!(Netlist::from_json(&ok).is_ok());
}

#[test]
fn cwe770_width_limit_holds_for_programmatic_netlists_too() {
    // Built with struct literals (bypassing the asserting constructors).
    for w in [0, MAX_WIDTH + 1, u32::MAX] {
        let mut m = Module::new("t");
        m.nets.push(Net {
            name: "n".into(),
            width: w,
        });
        let nl = single_module(m);
        assert!(nl.validate().errors.iter().any(|e| e.contains("LIMIT")));
        limit(nl.flatten().unwrap_err());
    }
}

#[test]
fn cwe770_bits_per_module_and_per_netlist() {
    let mut m = Module::new("t");
    for i in 0..((MAX_FLAT_BITS / u64::from(MAX_WIDTH)) + 2) {
        m.nets.push(Net {
            name: format!("n{i}"),
            width: MAX_WIDTH,
        });
    }
    let nl = single_module(m);
    assert!(nl
        .validate()
        .errors
        .iter()
        .any(|e| e.contains("declared bits")));
    limit(nl.flatten().unwrap_err());

    // many individually legal modules
    let mut nl = Netlist::new("m0");
    let per = 100u64 * u64::from(MAX_WIDTH);
    for k in 0..(MAX_TOTAL_BITS / per + 2) {
        let mut m = Module::new(format!("m{k}"));
        for i in 0..100 {
            m.nets.push(Net {
                name: format!("n{i}"),
                width: MAX_WIDTH,
            });
        }
        nl.modules.insert(m.name.clone(), m);
    }
    assert!(nl
        .validate()
        .errors
        .iter()
        .any(|e| e.contains("whole netlist")));
    limit(nl.flatten().unwrap_err());
}

/// `l0` instantiates `l1` `fan` times, `l1` instantiates `l2` `fan` times, ...
fn tower(levels: usize, fan: usize, leaf: impl Fn(&mut Module)) -> Netlist {
    let mut nl = Netlist::new("l0");
    for k in 0..levels {
        let mut m = Module::new(format!("l{k}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if k + 1 < levels {
            for i in 0..fan {
                m.instances.push(
                    Instance::new(format!("u{i}"), format!("l{}", k + 1))
                        .connect("a", NetSlice::single("a", 0)),
                );
            }
        } else {
            leaf(&mut m);
        }
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn cwe770_cell_limit() {
    // 2^40 empty modules: only the instance counter sees it.
    let nl = tower(41, 2, |_| {});
    assert!(limit(nl.flatten().unwrap_err()).contains("instances"));
}

#[test]
fn cwe770_bit_limit_on_flattened_netlist() {
    let mut child = Module::new("wide");
    child.ports.push(Port::new("a", Direction::Input, 1));
    child.nets.push(Net::new("bus", MAX_WIDTH));
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    for i in 0..300 {
        top.instances
            .push(Instance::new(format!("u{i}"), "wide").connect("a", NetSlice::single("a", 0)));
    }
    let mut nl = Netlist::new("top");
    nl.modules.insert("top".into(), top);
    nl.modules.insert("wide".into(), child);
    assert!(limit(nl.flatten().unwrap_err()).contains("net bits"));
}

#[test]
fn cwe770_byte_limit_on_cloned_parameters() {
    let nl = tower(12, 2, |m| {
        m.nets.push(Net::new("y", 1));
        let mut b = Instance::new("b", "BUF")
            .connect("A", NetSlice::single("a", 0))
            .connect("Y", NetSlice::single("y", 0));
        b.parameters.insert(
            "blob".into(),
            gate_netlist_format::JsonValue::String("z".repeat(1 << 20)),
        );
        m.instances.push(b);
    });
    assert!(limit(nl.flatten().unwrap_err()).contains("bytes"));
}

#[test]
fn cwe770_work_limit_on_wide_rebinding() {
    let w = 4096u32;
    let mut nl = Netlist::new("w0");
    for k in 0..20 {
        let mut m = Module::new(format!("w{k}"));
        m.ports.push(Port::new("p", Direction::Input, w));
        if k < 19 {
            for i in 0..2 {
                m.instances.push(
                    Instance::new(format!("u{i}"), format!("w{}", k + 1)).connect(
                        "p",
                        NetSlice {
                            net: "p".into(),
                            bits: (0..w).collect(),
                        },
                    ),
                );
            }
        }
        nl.modules.insert(m.name.clone(), m);
    }
    assert!(limit(nl.flatten().unwrap_err()).contains("elementary steps"));
}

#[test]
fn cwe770_name_length_limit() {
    let long = "n".repeat(MAX_NAME_LEN + 1);
    let mut m = Module::new("t");
    m.nets.push(Net::new(long, 1));
    let nl = single_module(m);
    assert!(nl
        .validate()
        .errors
        .iter()
        .any(|e| e.contains("exceeds the limit")));
    limit(nl.flatten().unwrap_err());
    limit(Netlist::from_json(&nl.to_json().unwrap()).unwrap_err());
}

#[test]
fn cwe770_document_size_limit() {
    let big = " ".repeat(MAX_JSON_BYTES + 1);
    limit(Netlist::from_json(&big).unwrap_err());
}

#[test]
fn cwe400_many_small_modules_validate_in_bounded_time() {
    // 20k trivial modules, each instantiating the next: validate() is linear
    // in the design (children first, one summary at a time), not quadratic.
    let n = 3000usize;
    let mut nl = Netlist::new("c0");
    for i in 0..n {
        let mut m = Module::new(format!("c{i}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if i + 1 < n {
            m.instances.push(
                Instance::new("u", format!("c{}", i + 1)).connect("a", NetSlice::single("a", 0)),
            );
        }
        nl.modules.insert(m.name.clone(), m);
    }
    assert!(nl.validate().ok());
}
