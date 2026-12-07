//! Edge cases the audit and the branch-coverage report pointed at: places
//! where a limit, a cap or a shadowing rule decides between two paths. Each
//! test pins the observed behaviour of one of them.

use gate_netlist_format::{
    Direction, Instance, Module, Net, NetSlice, Netlist, NetlistError, Port, MAX_MESSAGE_CHARS,
    MAX_NAME_LEN,
};

fn netlist(top: &str, mods: Vec<Module>) -> Netlist {
    let mut nl = Netlist::new(top);
    for m in mods {
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

fn not(name: &str, a: NetSlice, y: NetSlice) -> Instance {
    Instance::new(name, "NOT").connect("A", a).connect("Y", y)
}

#[test]
fn a_builtin_name_wins_over_a_user_module_of_the_same_name() {
    // OBSERVED: a user module called "BUF" does not replace the built-in BUF
    // (as everywhere in this crate); instances use the built-in's pins, and
    // the user module's summary is never applied to them.
    let mut user = Module::new("BUF");
    user.ports.push(Port::new("i", Direction::Input, 1));
    user.ports.push(Port::new("o", Direction::Output, 1));
    user.instances
        .push(not("n", NetSlice::single("i", 0), NetSlice::single("o", 0)));
    let mut top = Module::new("top");
    top.ports.push(Port::new("a", Direction::Input, 1));
    top.nets.push(Net::new("y", 1));
    top.instances.push(
        Instance::new("b", "BUF")
            .connect("A", NetSlice::single("a", 0))
            .connect("Y", NetSlice::single("y", 0)),
    );
    let nl = netlist("top", vec![user, top]);
    let r = nl.validate();
    assert!(r.ok(), "{:?}", r.errors);
    assert_eq!(
        nl.flatten().unwrap().modules["top"].instances[0].cell_type,
        "BUF"
    );
}

#[test]
fn a_long_combinational_cycle_is_named_by_its_start_only() {
    // 200 inverters in a ring: the R10 message names the first 64 nodes and
    // the total, instead of 200 labels (a ring may be millions long).
    let n = 200u32;
    let mut top = Module::new("top");
    top.nets.push(Net::new("w", n));
    for k in 0..n {
        top.instances.push(not(
            &format!("g{k}"),
            NetSlice::single("w", k),
            NetSlice::single("w", (k + 1) % n),
        ));
    }
    let r = netlist("top", vec![top]).validate();
    let r10: Vec<&String> = r.errors.iter().filter(|e| e.starts_with("R10")).collect();
    assert_eq!(r10.len(), 1, "{:?}", r.errors);
    assert!(r10[0].contains("(200 nodes)"), "{}", r10[0]);
    assert!(r10[0].matches(" -> ").count() <= 66, "{}", r10[0]);
}

#[test]
fn many_duplicate_input_ports_are_counted_not_listed() {
    // Ten INPUT ports with the same name share one set of bits: ten drivers.
    let mut top = Module::new("top");
    for _ in 0..10 {
        top.ports.push(Port::new("p", Direction::Input, 1));
    }
    top.nets.push(Net::new("y", 1));
    top.instances
        .push(not("g", NetSlice::single("p", 0), NetSlice::single("y", 0)));
    let r = netlist("top", vec![top]).validate();
    let r8 = r.errors.iter().find(|e| e.starts_with("R8")).expect("R8");
    assert!(r8.contains("10 drivers"), "{r8}");
    assert!(r8.contains("+2 more"), "{r8}");
}

#[test]
fn an_inout_pin_counts_as_an_external_driver() {
    // `wrap.o` is connected to an INOUT port of a child: nothing inside drives
    // it, but something outside may, so neither R13 nor R9 fires, and the
    // parent (which sees wrap's summary) does not see an undriven bit either.
    let mut child = Module::new("pad");
    child.ports.push(Port::new("io", Direction::Inout, 1));
    let mut wrap = Module::new("wrap");
    wrap.ports.push(Port::new("o", Direction::Output, 1));
    wrap.instances
        .push(Instance::new("c", "pad").connect("io", NetSlice::single("o", 0)));
    let mut top = Module::new("top");
    top.nets.push(Net::new("n", 1));
    top.nets.push(Net::new("m", 1));
    top.instances
        .push(Instance::new("w", "wrap").connect("o", NetSlice::single("n", 0)));
    top.instances
        .push(not("g", NetSlice::single("n", 0), NetSlice::single("m", 0)));
    let r = netlist("top", vec![child, wrap, top]).validate();
    assert!(r.ok(), "{:?}", r.errors);
    assert!(
        !r.warnings.iter().any(|w| w.starts_with("R13")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn a_child_whose_graph_hit_the_edge_cap_has_no_summary_for_its_parent() {
    // `inner` holds exactly MAX_EDGES (10M) combinational edges from ten
    // fully connected 1000 x 1000 hubs, and then one more cell: that cell's
    // edge is refused (built-in path) and the graph is truncated. `inner` is
    // itself instantiated, so its summary is asked for and is `None`: the
    // parent says so in a warning instead of silently skipping cycles.
    let n = 1000u32;
    let mut hub = Module::new("big");
    hub.ports.push(Port::new("i", Direction::Input, n));
    hub.ports.push(Port::new("o", Direction::Output, n));
    hub.nets.push(Net::new("h", n));
    for k in 0..n {
        let a = if k == 0 {
            NetSlice::single("i", 0)
        } else {
            NetSlice::single("h", k - 1)
        };
        hub.instances.push(
            Instance::new(format!("x{k}"), "XOR2")
                .connect("A", a)
                .connect("B", NetSlice::single("i", (k + 1).min(n - 1)))
                .connect("Y", NetSlice::single("h", k)),
        );
        hub.instances.push(
            Instance::new(format!("f{k}"), "BUF")
                .connect("A", NetSlice::single("h", n - 1))
                .connect("Y", NetSlice::single("o", k)),
        );
    }
    let all = |net: &str| NetSlice {
        net: net.into(),
        bits: (0..n).collect(),
    };
    let mut inner = Module::new("inner");
    inner.ports.push(Port::new("a", Direction::Input, n));
    inner.nets.push(Net::new("extra", 1));
    for k in 0..10 {
        inner.nets.push(Net::new(format!("y{k}"), n));
        inner.instances.push(
            Instance::new(format!("u{k}"), "big")
                .connect("i", all("a"))
                .connect("o", all(&format!("y{k}"))),
        );
    }
    inner.instances.push(not(
        "late",
        NetSlice::single("a", 0),
        NetSlice::single("extra", 0),
    ));
    let mut outer = Module::new("outer");
    outer.ports.push(Port::new("a", Direction::Input, n));
    outer
        .instances
        .push(Instance::new("in", "inner").connect("a", all("a")));
    let r = netlist("outer", vec![hub, inner, outer]).validate();
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("budget exhausted") && w.contains("inner")),
        "{:?}",
        r.warnings
    );
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("no combinational summary") && w.contains("outer")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn net_slice_range_edge_cases() {
    // msb below lsb: an empty slice, not a panic or a huge allocation
    assert!(NetSlice::range("n", 3, 5).bits.is_empty());
    assert_eq!(NetSlice::range("n", 2, 0).bits, vec![2, 1, 0]);
}

#[test]
#[should_panic(expected = "MAX_WIDTH")]
fn net_slice_range_refuses_a_span_beyond_max_width() {
    let _ = NetSlice::range("n", 70_000, 0);
}

#[test]
fn error_text_is_truncated_even_when_the_carried_string_is_huge() {
    let doc = format!(
        r#"{{"format":"{}","top":"t","modules":{{}}}}"#,
        "x".repeat(5000)
    );
    let e = Netlist::from_json(&doc).unwrap_err();
    assert!(matches!(e, NetlistError::BadFormat(_)));
    assert!(
        e.to_string().chars().count() <= MAX_MESSAGE_CHARS + 1,
        "{} chars",
        e.to_string().chars().count()
    );
}

#[test]
fn every_kind_of_overlong_name_is_a_limit_error() {
    let long = "n".repeat(MAX_NAME_LEN + 1);
    let docs = [
        // instance name
        format!(
            r#"{{"top":"t","modules":{{"t":{{"instances":[{{"name":"{long}","type":"CONST_0"}}]}}}}}}"#
        ),
        // cell type (also an unknown type, but the limit comes first)
        format!(
            r#"{{"top":"t","modules":{{"t":{{"instances":[{{"name":"g","type":"{long}"}}]}}}}}}"#
        ),
        // pin name
        format!(
            r#"{{"top":"t","modules":{{"t":{{"nets":[{{"name":"n","width":1}}],"instances":[{{"name":"g","type":"BUF","connections":{{"{long}":{{"net":"n","bits":[0]}}}}}}]}}}}}}"#
        ),
        // connected net name
        format!(
            r#"{{"top":"t","modules":{{"t":{{"nets":[{{"name":"n","width":1}}],"instances":[{{"name":"g","type":"BUF","connections":{{"A":{{"net":"{long}","bits":[0]}}}}}}]}}}}}}"#
        ),
    ];
    for doc in &docs {
        let e = Netlist::from_json(doc).unwrap_err();
        assert!(matches!(e, NetlistError::LimitExceeded(_)), "{e}");
    }
}

#[test]
fn overlong_names_are_limit_errors_for_programmatic_netlists_too() {
    // The same four kinds through validate() and flatten() (cap > 1 and
    // cap == 1 paths of the limit check).
    let long = "n".repeat(MAX_NAME_LEN + 1);
    let mut m = Module::new("t");
    m.nets.push(Net::new("n", 1));
    m.instances.push(
        Instance::new(long.clone(), "BUF").connect(long.clone(), NetSlice::single(long.clone(), 0)),
    );
    m.instances.push(Instance::new("k", long.clone()));
    let nl = netlist("t", vec![m]);
    let r = nl.validate();
    let limits = r.errors.iter().filter(|e| e.starts_with("LIMIT")).count();
    assert!(limits >= 4, "{:?}", r.errors);
    assert!(matches!(
        nl.flatten().unwrap_err(),
        NetlistError::LimitExceeded(_)
    ));
}
