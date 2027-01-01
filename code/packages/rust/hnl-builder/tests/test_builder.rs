//! NetlistBuilder unit tests: gates, naming, feedback, finish() renaming,
//! BUF insertion, hierarchy and misuse panics.

use gate_netlist_format::{Direction, Netlist};
use hardware_vm::hnl::HnlSimulator;
use hnl_builder::BuildError;
use hnl_builder::{Bus, NetlistBuilder, Sig};

/// Deterministic JSON: `Netlist` holds HashMaps, whose iteration order is
/// randomised per instance, so go through `serde_json::Value` (sorted keys).
fn canon(nl: &Netlist) -> String {
    serde_json::to_string(&serde_json::to_value(nl).unwrap()).unwrap()
}

fn sample() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let s = b.input("s", 1)[0];
    let m = b.mux_bus(&a, &x, s);
    let e = b.xor_n(&m);
    b.output_bus("m", &m);
    b.output_sig("par", e);
    b.finish().unwrap()
}

#[test]
fn building_twice_gives_identical_json() {
    assert_eq!(canon(&sample()), canon(&sample()));
    // And the names are the documented {hint}_{n} scheme.
    let nl = sample();
    let top = &nl.modules["top"];
    assert!(top.instances.iter().any(|i| i.name == "u_xor2_0"));
}

fn comb1(nl: &Netlist, ins: &[(&str, u64)], out: &str) -> u64 {
    let mut s = HnlSimulator::new(nl).unwrap();
    for &(n, v) in ins {
        s.set_input(n, v).unwrap();
    }
    s.read(out).unwrap()
}

#[test]
fn every_gate_kind_computes_its_function() {
    for (a, c) in [(0u64, 0u64), (0, 1), (1, 0), (1, 1)] {
        let mut b = NetlistBuilder::new("top");
        let x = b.input("a", 1)[0];
        let y = b.input("b", 1)[0];
        let gates: Vec<(&str, Sig)> = vec![
            ("and", b.and(x, y)),
            ("or", b.or(x, y)),
            ("xor", b.xor(x, y)),
            ("nand", b.nand(x, y)),
            ("nor", b.nor(x, y)),
            ("xnor", b.xnor(x, y)),
            ("not", b.not(x)),
            ("buf", b.buf(x)),
        ];
        for (n, g) in &gates {
            b.output_sig(n, *g);
        }
        let nl = b.finish().unwrap();
        assert!(nl.validate().ok());
        let want = [
            ("and", a & c),
            ("or", a | c),
            ("xor", a ^ c),
            ("nand", 1 - (a & c)),
            ("nor", 1 - (a | c)),
            ("xnor", 1 - (a ^ c)),
            ("not", 1 - a),
            ("buf", a),
        ];
        for (n, v) in want {
            assert_eq!(comb1(&nl, &[("a", a), ("b", c)], n), v, "{n}({a},{c})");
        }
    }
}

#[test]
fn nary_gates_all_sizes() {
    for n in 0..=9usize {
        let mut b = NetlistBuilder::new("top");
        let x: Bus = if n > 0 { b.input("x", n) } else { Vec::new() };
        let (a, o, xo, na, no, xn) = (
            b.and_n(&x),
            b.or_n(&x),
            b.xor_n(&x),
            b.nand_n(&x),
            b.nor_n(&x),
            b.xnor_n(&x),
        );
        for (name, s) in [
            ("and", a),
            ("or", o),
            ("xor", xo),
            ("nand", na),
            ("nor", no),
            ("xnor", xn),
        ] {
            b.output_sig(name, s);
        }
        let nl = b.finish().unwrap();
        assert!(nl.validate().ok(), "n={n}: {:?}", nl.validate().errors);
        for v in 0..(1u64 << n) {
            let ones = v.count_ones() as usize;
            let all = ones == n;
            let any = ones > 0;
            let par = ones % 2 == 1;
            let mut s = HnlSimulator::new(&nl).unwrap();
            if n > 0 {
                s.set_input("x", v).unwrap();
            }
            let got = |name: &str| s.read(name).unwrap() == 1;
            assert_eq!(got("and"), all, "and n={n} v={v}");
            assert_eq!(got("or"), any);
            assert_eq!(got("xor"), par);
            // Single-input NAND/NOR/XNOR degrade to NOT(and_n(x)) etc.
            assert_eq!(got("nand"), !all);
            assert_eq!(got("nor"), !any);
            assert_eq!(got("xnor"), !par);
        }
    }
}

#[test]
fn and_tree_is_balanced_with_wide_cells() {
    let mut b = NetlistBuilder::new("top");
    let x = b.input("x", 16);
    let y = b.and_n(&x);
    b.output_sig("y", y);
    let nl = b.finish().unwrap();
    let st = nl.stats();
    assert_eq!(st.cell_counts["AND4"], 5); // 4 leaves + 1 root
    assert_eq!(st.total_cells, 5);
}

#[test]
fn constants_are_shared() {
    let mut b = NetlistBuilder::new("top");
    let z1 = b.konst(false);
    let z2 = b.konst(false);
    let o1 = b.konst(true);
    assert_eq!(z1, z2);
    assert_ne!(z1, o1);
    let bus = b.konst_bus(0b1010, 4);
    b.output_bus("k", &bus);
    b.output_sig("z", z1);
    let nl = b.finish().unwrap();
    let st = nl.stats();
    assert_eq!(st.cell_counts["CONST_0"], 1);
    assert_eq!(st.cell_counts["CONST_1"], 1);
    assert_eq!(comb1(&nl, &[], "k"), 0b1010);
}

#[test]
fn mux_selects_b_when_s_is_one() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 3);
    let x = b.input("b", 3);
    let s = b.input("s", 1)[0];
    let y = b.mux_bus(&a, &x, s);
    b.output_bus("y", &y);
    let nl = b.finish().unwrap();
    assert_eq!(comb1(&nl, &[("a", 5), ("b", 2), ("s", 0)], "y"), 5);
    assert_eq!(comb1(&nl, &[("a", 5), ("b", 2), ("s", 1)], "y"), 2);
}

#[test]
fn bus_ops() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let (n, an, o, xo) = (
        b.not_bus(&a),
        b.and_bus(&a, &x),
        b.or_bus(&a, &x),
        b.xor_bus(&a, &x),
    );
    b.output_bus("n", &n);
    b.output_bus("an", &an);
    b.output_bus("o", &o);
    b.output_bus("x", &xo);
    let nl = b.finish().unwrap();
    let i = [("a", 0b1100u64), ("b", 0b1010u64)];
    assert_eq!(comb1(&nl, &i, "n"), 0b0011);
    assert_eq!(comb1(&nl, &i, "an"), 0b1000);
    assert_eq!(comb1(&nl, &i, "o"), 0b1110);
    assert_eq!(comb1(&nl, &i, "x"), 0b0110);
}

#[test]
fn feedback_via_preallocated_q() {
    // 4-bit counter in ~10 lines.
    let mut b = NetlistBuilder::new("counter4");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let q = b.wires("q", 4);
    let one = b.konst(true);
    // The incrementer brick lives in `hnl-bricks-comb` (the builder crate cannot
    // depend on it); the same ripple of XOR / AND gates is written out here.
    let mut carry = one;
    let mut d = Vec::new();
    for &bit in &q {
        d.push(b.xor(bit, carry));
        carry = b.and(bit, carry);
    }
    b.dff_r_bus_into(&d, clk, rst, &q);
    b.output_bus("q", &q);
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok());
    let mut s = HnlSimulator::new(&nl).unwrap();
    for i in 1..=20u64 {
        s.tick("clk").unwrap();
        assert_eq!(s.read("q").unwrap(), i % 16);
    }
    s.set_input("rst", 1).unwrap();
    assert_eq!(s.read("q").unwrap(), 0);
}

#[test]
fn dff_forms() {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let d = b.input("d", 1)[0];
    let q1 = b.dff(d, clk);
    let q2 = b.dff_r(d, clk, rst);
    let q3 = b.wire("fb");
    b.dff_into(d, clk, q3);
    b.output_sig("q1", q1);
    b.output_sig("q2", q2);
    b.output_sig("q3", q3);
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok());
    let mut s = HnlSimulator::new(&nl).unwrap();
    s.set_input("d", 1).unwrap();
    s.tick("clk").unwrap();
    assert_eq!(
        (
            s.read("q1").unwrap(),
            s.read("q2").unwrap(),
            s.read("q3").unwrap()
        ),
        (1, 1, 1)
    );
    s.set_input("rst", 1).unwrap();
    assert_eq!((s.read("q1").unwrap(), s.read("q2").unwrap()), (1, 0));
}

#[test]
fn reg_we_holds_and_loads() {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input("clk", 1)[0];
    let rst = b.input("rst", 1)[0];
    let we = b.input("we", 1)[0];
    let d = b.input("d", 4);
    let q = b.reg_we(&d, we, clk, rst);
    b.output_bus("q", &q);
    let nl = b.finish().unwrap();
    let mut s = HnlSimulator::new(&nl).unwrap();
    s.set_input("d", 9).unwrap();
    s.tick("clk").unwrap();
    assert_eq!(s.read("q").unwrap(), 0);
    s.set_input("we", 1).unwrap();
    s.tick("clk").unwrap();
    assert_eq!(s.read("q").unwrap(), 9);
}

// ---------------------------------------------------------- finish()

fn inst_names(nl: &Netlist, m: &str, ty: &str) -> usize {
    nl.modules[m]
        .instances
        .iter()
        .filter(|i| i.cell_type == ty)
        .count()
}

#[test]
fn finish_renames_driver_wires_without_buf() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 2);
    let y = b.and(a[0], a[1]);
    b.output_sig("y", y);
    let nl = b.finish().unwrap();
    let m = &nl.modules["top"];
    assert_eq!(inst_names(&nl, "top", "BUF"), 0);
    assert!(
        m.nets.is_empty(),
        "renamed wire must not stay declared: {:?}",
        m.nets
    );
    let and = m.instances.iter().find(|i| i.cell_type == "AND2").unwrap();
    assert_eq!(and.connections["Y"].net, "y");
}

#[test]
fn finish_inserts_buf_only_when_needed() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 2);
    let t = b.xor(a[0], a[1]);
    // input -> output, one wire -> two outputs, and an output bit reused.
    b.output_bus("pass", &vec![a[0]]);
    b.output_bus("p", &vec![t]);
    b.output_bus("q", &vec![t]);
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
    assert_eq!(inst_names(&nl, "top", "BUF"), 2); // pass, and one of p/q
    assert_eq!(inst_names(&nl, "top", "XOR2"), 1);
    assert_eq!(comb1(&nl, &[("a", 1)], "pass"), 1);
    assert_eq!(comb1(&nl, &[("a", 1)], "q"), 1);
    assert_eq!(comb1(&nl, &[("a", 3)], "p"), 0);
}

#[test]
fn separate_output_and_drive() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a", 2);
    b.output("y", 2);
    let n = b.not_bus(&a);
    b.drive_output("y", &n);
    let nl = b.finish().unwrap();
    assert_eq!(inst_names(&nl, "top", "BUF"), 0);
    assert_eq!(
        nl.modules["top"]
            .ports
            .iter()
            .filter(|p| p.direction == Direction::Output)
            .count(),
        1
    );
    assert_eq!(comb1(&nl, &[("a", 1)], "y"), 2);
}

// ---------------------------------------------------------- hierarchy

fn inverter_pair(b: &mut NetlistBuilder) {
    b.define_module("inv2", |m| {
        let i = m.input("i", 2);
        let n = m.not_bus(&i);
        m.output_bus("o", &n);
    });
}

#[test]
fn modules_instances_and_flatten() {
    let mut b = NetlistBuilder::new("top");
    inverter_pair(&mut b);
    assert!(b.has_module("inv2"));
    let a = b.input("a", 2);
    let o = b.instance("u_inv", "inv2", &[("i", &a)]);
    b.output_bus("y", &o.get("o").unwrap().clone());
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
    assert_eq!(nl.modules.len(), 2);
    // Wide instance output renames straight onto the output port: no BUFs.
    assert_eq!(inst_names(&nl, "top", "BUF"), 0);
    assert_eq!(comb1(&nl, &[("a", 1)], "y"), 2);
    let flat = nl.flatten().unwrap();
    assert_eq!(flat.modules.len(), 1);
    assert_eq!(flat.stats().total_cells, 2);
}

#[test]
fn nested_definitions_are_visible_to_the_parent() {
    let mut b = NetlistBuilder::new("top");
    b.define_module("outer", |m| {
        inverter_pair(m);
        let i = m.input("i", 2);
        let o = m.instance("u_in", "inv2", &[("i", &i)]);
        m.output_bus("o", &o.get("o").unwrap().clone());
    });
    assert!(b.has_module("inv2") && b.has_module("outer"));
    let a = b.input("a", 2);
    let o = b.instance("u_out", "outer", &[("i", &a)]);
    b.output_bus("y", &o.get("o").unwrap().clone());
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok());
    assert_eq!(comb1(&nl, &[("a", 2)], "y"), 1);
}

#[test]
fn gather_bufs_for_buses_spanning_nets() {
    let mut b = NetlistBuilder::new("top");
    inverter_pair(&mut b);
    let a = b.input("a", 1);
    let c = b.input("c", 1);
    let mixed: Bus = vec![a[0], c[0]];
    let o = b.instance("u_inv", "inv2", &[("i", &mixed)]);
    b.output_bus("y", &o.get("o").unwrap().clone());
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
    assert_eq!(inst_names(&nl, "top", "BUF"), 2);
    assert_eq!(comb1(&nl, &[("a", 1), ("c", 0)], "y"), 2);
}

#[test]
fn instance_output_with_one_bit_and_split_destinations() {
    // A 2-bit instance output feeding two different output ports: cannot be
    // renamed onto one port net, so BUFs are used and it still works.
    let mut b = NetlistBuilder::new("top");
    inverter_pair(&mut b);
    let a = b.input("a", 2);
    let o = b.instance("u_inv", "inv2", &[("i", &a)]);
    let ob = o.get("o").unwrap().clone();
    b.output_sig("lo", ob[0]);
    b.output_sig("hi", ob[1]);
    let nl = b.finish().unwrap();
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
    assert_eq!(inst_names(&nl, "top", "BUF"), 2);
    assert_eq!(comb1(&nl, &[("a", 1)], "lo"), 0);
    assert_eq!(comb1(&nl, &[("a", 1)], "hi"), 1);
}

#[test]
fn name_collisions_are_resolved() {
    let mut b = NetlistBuilder::new("top");
    let a = b.input("a_1", 1)[0]; // would collide with wire hint "a" #1
    let w0 = b.wire("a");
    let w1 = b.wire("a");
    assert_ne!(w0, w1);
    b.buf(a);
    b.define_module("m", |m| {
        let x = m.input("x", 1)[0];
        let y = m.not(x);
        m.output_sig("y", y);
    });
    let o1 = b.instance("u", "m", &[("x", &vec![a])]);
    let o2 = b.instance("u", "m", &[("x", &vec![a])]); // same instance name twice
    b.output_sig("o1", o1.get("y").unwrap()[0]);
    b.output_sig("o2", o2.get("y").unwrap()[0]);
    let nl = b.finish().unwrap();
    let names: Vec<&String> = nl.modules["top"]
        .instances
        .iter()
        .map(|i| &i.name)
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "duplicate cell names");
    assert_eq!(
        nl.modules["top"]
            .nets
            .iter()
            .filter(|n| n.name == "a_1")
            .count(),
        0
    );
}

#[test]
fn builder_name_accessor() {
    assert_eq!(NetlistBuilder::new("zzz").name(), "zzz");
}

// ---------------------------------------------------------- misuse
//
// Misuse never panics: the builder records the first error and `finish()`
// returns it.  (More attacks live in tests/hostile_*.rs.)

fn err_of(b: NetlistBuilder) -> BuildError {
    b.finish().unwrap_err()
}

#[test]
fn duplicate_port_is_an_error() {
    let mut b = NetlistBuilder::new("t");
    b.input("a", 1);
    b.input("a", 1);
    assert_eq!(err_of(b), BuildError::DuplicateName("a".into()));
}

#[test]
fn zero_width_port_is_an_error() {
    let mut b = NetlistBuilder::new("t");
    b.input("a", 0);
    assert!(matches!(err_of(b), BuildError::ZeroWidth(_)));
}

#[test]
fn drive_errors() {
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 1);
    b.drive_output("nope", &a);
    assert!(matches!(err_of(b), BuildError::UnknownPort(_)));

    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 1);
    b.output("y", 2);
    b.drive_output("y", &a);
    assert!(matches!(err_of(b), BuildError::WidthMismatch { .. }));

    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 1);
    b.output_bus("y", &a);
    b.drive_output("y", &a);
    assert!(matches!(err_of(b), BuildError::DrivenTwice(_)));
}

#[test]
fn cell_errors() {
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 1)[0];
    b.cell("FROB", &[a]);
    assert!(matches!(err_of(b), BuildError::UnknownCellKind(_)));
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 1)[0];
    b.cell("AND2", &[a]);
    assert!(matches!(err_of(b), BuildError::BadPinCount { .. }));
}

#[test]
fn module_errors() {
    let mut b = NetlistBuilder::new("t");
    inverter_pair(&mut b);
    inverter_pair(&mut b);
    assert!(matches!(err_of(b), BuildError::ModuleExists(_)));

    let mut b = NetlistBuilder::new("t");
    b.define_module("t", |_| {});
    assert!(matches!(err_of(b), BuildError::DuplicateName(_)));

    let mut b = NetlistBuilder::new("t");
    b.instance("u", "nope", &[]);
    assert!(matches!(err_of(b), BuildError::UnknownModule(_)));
}

#[test]
fn instance_errors() {
    let mut b = NetlistBuilder::new("t");
    inverter_pair(&mut b);
    b.instance("u", "inv2", &[]);
    assert!(matches!(err_of(b), BuildError::Unconnected { .. }));

    let mut b = NetlistBuilder::new("t");
    inverter_pair(&mut b);
    let a = b.input("a", 2);
    b.instance("u", "inv2", &[("i", &a), ("zz", &a)]);
    assert!(matches!(err_of(b), BuildError::NoSuchInput { .. }));

    let mut b = NetlistBuilder::new("t");
    inverter_pair(&mut b);
    let a = b.input("a", 3);
    b.instance("u", "inv2", &[("i", &a)]);
    assert!(matches!(err_of(b), BuildError::WidthMismatch { .. }));
}

#[test]
fn instance_output_accessors() {
    let mut b = NetlistBuilder::new("t");
    inverter_pair(&mut b);
    let a = b.input("a", 2);
    let o = b.instance("u", "inv2", &[("i", &a)]);
    assert_eq!(b.out_bus(&o, "o").len(), 2);
    assert!(b.is_ok());
    let _ = b.out_sig(&o, "o"); // 2 bits wide
    assert!(matches!(err_of(b), BuildError::WidthMismatch { .. }));

    let mut b = NetlistBuilder::new("t");
    inverter_pair(&mut b);
    let a = b.input("a", 2);
    let o = b.instance("u", "inv2", &[("i", &a)]);
    assert!(b.out_bus(&o, "zz").is_empty());
    assert!(matches!(err_of(b), BuildError::UnknownPort(_)));
}

#[test]
fn bus_op_width_mismatch_is_an_error() {
    let mut b = NetlistBuilder::new("t");
    let a = b.input("a", 2);
    let c = b.input("c", 3);
    assert!(b.and_bus(&a, &c).is_empty());
    assert!(matches!(err_of(b), BuildError::WidthMismatch { .. }));
}

#[test]
fn first_error_wins_and_builder_goes_inert() {
    let mut b = NetlistBuilder::new("t");
    b.input("bad name", 1);
    b.input("a", 0);
    assert!(!b.is_ok());
    assert!(matches!(b.error(), Some(BuildError::InvalidName(_))));
    // Inert: nothing allocates, placeholders come back.
    assert!(b.wires("w", 5).is_empty());
    assert_eq!(b.konst(true), b.placeholder());
    assert!(matches!(err_of(b), BuildError::InvalidName(_)));
}

#[test]
fn every_error_variant_displays_something_useful() {
    use hnl_builder::Limits;
    let all = vec![
        BuildError::InvalidName("n".into()),
        BuildError::DuplicateName("n".into()),
        BuildError::ZeroWidth("w".into()),
        BuildError::WidthTooLarge {
            what: "w".into(),
            width: 9,
            max: 8,
        },
        BuildError::WidthMismatch {
            what: "w".into(),
            expected: 1,
            got: 2,
        },
        BuildError::UnknownPort("p".into()),
        BuildError::UnknownModule("m".into()),
        BuildError::UnknownCellKind("k".into()),
        BuildError::BadPinCount {
            kind: "k".into(),
            expected: 1,
            got: 2,
        },
        BuildError::Unconnected {
            instance: "i".into(),
            port: "p".into(),
        },
        BuildError::NoSuchInput {
            instance: "i".into(),
            port: "p".into(),
        },
        BuildError::DrivenTwice("o".into()),
        BuildError::ModuleExists("m".into()),
        BuildError::TooManyCells { limit: 1 },
        BuildError::TooManyNets { limit: 1 },
        BuildError::TooManyModules { limit: 1 },
        BuildError::ModuleDepth { limit: 1 },
        BuildError::Overflow("x"),
        BuildError::ForeignSignal,
        BuildError::BadParameter("p".into()),
    ];
    let mut seen = std::collections::HashSet::new();
    for e in &all {
        let text = e.to_string();
        assert!(!text.is_empty());
        assert!(seen.insert(text), "two variants share a message: {e:?}");
    }
    assert_eq!(Limits::default(), Limits::DEFAULT);
}

#[test]
fn errors_display() {
    let e = BuildError::TooManyCells { limit: 3 };
    assert!(e.to_string().contains('3'));
    let _: &dyn std::error::Error = &e;
}

#[test]
fn foreign_signals_are_rejected() {
    let mut other = NetlistBuilder::new("o");
    let big = other.input("x", 50);
    let mut b = NetlistBuilder::new("t");
    b.input("a", 1);
    let s = big[40];
    b.not(s);
    assert_eq!(err_of(b), BuildError::ForeignSignal);
}

#[test]
fn child_error_propagates() {
    let mut b = NetlistBuilder::new("t");
    b.define_module("c", |m| {
        m.input("a", 0);
    });
    assert!(matches!(err_of(b), BuildError::ZeroWidth(_)));
}

#[test]
fn a_defined_module_can_be_read_back_from_here_and_from_a_child() {
    let mut b = NetlistBuilder::new("top");
    assert!(b.module("inv").is_none());
    b.define_module("inv", |m| {
        let a = m.input_bit("a");
        let y = m.not(a);
        m.output_sig("y", y);
    });
    let body = b.module("inv").expect("just defined").clone();
    assert_eq!(body.name, "inv");
    assert_eq!(body.ports.len(), 2);
    assert_eq!(body.instances.len(), 1);
    b.define_module("outer", |m| {
        assert_eq!(m.module("inv"), Some(&body));
    });
    assert!(b.module("nothing").is_none());
}
