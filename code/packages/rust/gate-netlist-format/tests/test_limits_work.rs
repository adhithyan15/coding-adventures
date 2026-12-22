//! Round-2 hostile-input regressions: super-linear work, name/parameter
//! memory amplification, and whole-design analysis budgets.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port, MAX_JSON_BYTES,
    MAX_NAME_LEN, MAX_TOTAL_BITS, MAX_WIDTH,
};

fn all_bits(net: &str, w: u32) -> NetSlice {
    NetSlice {
        net: net.into(),
        bits: (0..w).collect(),
    }
}

#[test]
fn wide_port_chain_hits_the_work_budget() {
    // Level k instantiates level k+1 twice with p -> p, 4096 bits wide. Few
    // instances, but every copy re-binds 4096 bits: only a work counter sees it.
    let (w, depth) = (4096u32, 20usize);
    let mut nl = Netlist::new("w0");
    for k in 0..depth {
        let mut m = Module::new(format!("w{k}"));
        m.ports.push(Port::new("p", Direction::Input, w));
        if k + 1 < depth {
            for i in 0..2 {
                m.instances.push(
                    Instance::new(format!("u{i}"), format!("w{}", k + 1))
                        .connect("p", all_bits("p", w)),
                );
            }
        }
        nl.modules.insert(m.name.clone(), m);
    }
    let e = nl.flatten().unwrap_err();
    assert!(
        matches!(&e, NetlistError::LimitExceeded(m) if m.contains("elementary steps")),
        "{e}"
    );
}

#[test]
fn overlong_names_are_rejected_everywhere() {
    let long = "x".repeat(MAX_NAME_LEN + 1);
    let mut m = Module::new("t");
    m.ports.push(Port::new(long.clone(), Direction::Input, 1));
    m.nets.push(Net::new(long.clone(), 1));
    m.instances.push(
        Instance::new(long.clone(), long.clone()).connect(long.clone(), NetSlice::single(&long, 0)),
    );
    let mut nl = Netlist::new("t");
    nl.modules.insert("t".into(), m);
    nl.modules.insert(long.clone(), Module::new(long.clone()));
    let r = nl.validate();
    assert!(r.errors.iter().any(|e| e.contains("exceeds the limit")));
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    let json = nl.to_json().unwrap();
    assert!(matches!(
        Netlist::from_json(&json).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
    // multi-byte module name: the message truncation must not panic
    let name = "é".repeat(MAX_NAME_LEN);
    let mut nl = Netlist::new(name.clone());
    nl.modules.insert(name.clone(), Module::new(name));
    assert!(!nl.validate().ok());
}

#[test]
fn cloned_parameters_are_charged_against_the_byte_budget() {
    // 2^10 copies of a leaf carrying a 1 MB parameter would be 1 GB.
    let depth = 11usize;
    let mut nl = Netlist::new("p0");
    for k in 0..depth {
        let mut m = Module::new(format!("p{k}"));
        m.ports.push(Port::new("a", Direction::Input, 1));
        if k + 1 < depth {
            for i in 0..2 {
                m.instances.push(
                    Instance::new(format!("u{i}"), format!("p{}", k + 1))
                        .connect("a", NetSlice::single("a", 0)),
                );
            }
        } else {
            m.nets.push(Net::new("y", 1));
            let mut b = Instance::new("b", "BUF")
                .connect("A", NetSlice::single("a", 0))
                .connect("Y", NetSlice::single("y", 0));
            b.parameters.insert(
                "blob".into(),
                coding_adventures_bounded_json::json!({"deep": ["z".repeat(1 << 20)]}),
            );
            m.instances.push(b);
        }
        nl.modules.insert(m.name.clone(), m);
    }
    let e = nl.flatten().unwrap_err();
    assert!(
        matches!(&e, NetlistError::LimitExceeded(m) if m.contains("bytes")),
        "{e}"
    );
}

#[test]
fn oversized_json_is_refused_before_parsing() {
    let big = " ".repeat(MAX_JSON_BYTES + 1);
    assert!(matches!(
        Netlist::from_json(&big).unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}

#[test]
fn too_many_declared_bits_across_modules_is_refused() {
    let mut nl = Netlist::new("m0");
    let per_module = 100u64 * u64::from(MAX_WIDTH); // legal for one module
    for k in 0..(MAX_TOTAL_BITS / per_module + 2) {
        let mut m = Module::new(format!("m{k}"));
        for i in 0..100 {
            m.nets.push(Net {
                name: format!("n{i}"),
                width: MAX_WIDTH,
            });
        }
        nl.modules.insert(m.name.clone(), m);
    }
    let r = nl.validate();
    assert!(r.errors.iter().any(|e| e.contains("whole netlist")));
}

#[test]
fn summary_budget_is_global_and_degrades_to_a_warning() {
    // Ten modules, each funnelling 1024 inputs into 1024 outputs: every input
    // reaches every output, i.e. 1M summary pairs per module. The whole-design
    // cap (4M) runs out part-way down the chain; validate must finish, say so,
    // and not invent errors.
    let w = 1024u32;
    let depth = 10usize;
    let mut nl = Netlist::new("f0");
    for k in 0..depth {
        let mut m = Module::new(format!("f{k}"));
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
        if k + 1 < depth {
            m.nets.push(Net::new("n", w));
            m.instances.push(
                Instance::new("u", format!("f{}", k + 1))
                    .connect("i", all_bits("i", w))
                    .connect("o", all_bits("n", w)),
            );
        }
        nl.modules.insert(m.name.clone(), m);
    }
    let r = nl.validate();
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("no combinational summary")),
        "{:?}",
        r.warnings.iter().take(3).collect::<Vec<_>>()
    );
    assert!(
        !r.errors.iter().any(|e| e.starts_with("R10")),
        "{:?}",
        r.errors
    );
}
