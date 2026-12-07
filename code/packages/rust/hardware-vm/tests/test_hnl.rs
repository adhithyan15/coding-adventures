//! Integration tests for the HNL simulator (PF-046b acceptance, in Rust).

use gate_netlist_format::{Direction, Instance, Module, Net, NetSlice, Netlist, Port};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64};

// ---------------------------------------------------------------------------
// Netlist-building helpers
// ---------------------------------------------------------------------------

/// `g("u1", "AND2", &[("A", "a", 0), ...])` — an instance with 1-bit pins.
fn g(name: &str, ty: &str, pins: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(p, n, b) in pins {
        i = i.connect(p, NetSlice::single(n, b));
    }
    i
}

fn input(name: &str, w: u32) -> Port {
    Port::new(name, Direction::Input, w)
}

fn output(name: &str, w: u32) -> Port {
    Port::new(name, Direction::Output, w)
}

fn module(name: &str, ports: Vec<Port>, nets: Vec<Net>, instances: Vec<Instance>) -> Module {
    let mut m = Module::new(name);
    m.ports = ports;
    m.nets = nets;
    m.instances = instances;
    m
}

fn netlist(top: Module) -> Netlist {
    let mut nl = Netlist::new(top.name.clone());
    nl.modules.insert(top.name.clone(), top);
    nl
}

/// 4-bit counter: 4 x DFF_R + gate incrementer.  Ports: clk, rst, q[4].
fn counter() -> Netlist {
    let nets = vec![Net::new("d", 4), Net::new("c1", 1), Net::new("c2", 1)];
    let mut ff = Vec::new();
    for i in 0..4 {
        ff.push(g(
            &format!("ff{i}"),
            "DFF_R",
            &[
                ("D", "d", i),
                ("CLK", "clk", 0),
                ("R", "rst", 0),
                ("Q", "q", i),
            ],
        ));
    }
    let mut inst = ff;
    inst.push(g("i0", "NOT", &[("A", "q", 0), ("Y", "d", 0)]));
    inst.push(g(
        "i1",
        "XOR2",
        &[("A", "q", 1), ("B", "q", 0), ("Y", "d", 1)],
    ));
    inst.push(g(
        "a1",
        "AND2",
        &[("A", "q", 1), ("B", "q", 0), ("Y", "c1", 0)],
    ));
    inst.push(g(
        "i2",
        "XOR2",
        &[("A", "q", 2), ("B", "c1", 0), ("Y", "d", 2)],
    ));
    inst.push(g(
        "a2",
        "AND3",
        &[("A", "q", 2), ("B", "q", 1), ("C", "q", 0), ("Y", "c2", 0)],
    ));
    inst.push(g(
        "i3",
        "XOR2",
        &[("A", "q", 3), ("B", "c2", 0), ("Y", "d", 3)],
    ));
    netlist(module(
        "counter",
        vec![input("clk", 1), input("rst", 1), output("q", 4)],
        nets,
        inst,
    ))
}

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

// ---------------------------------------------------------------------------
// 1. Counter
// ---------------------------------------------------------------------------

#[test]
fn counter_counts_wraps_and_resets_async() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    assert_eq!(sim.flop_count(), 4);
    assert_eq!(sim.cell_count(), 4 + 6);
    assert_eq!(sim.read("q").unwrap(), 0);
    for n in 1..=20u64 {
        sim.tick("clk").unwrap();
        assert_eq!(sim.read("q").unwrap(), n % 16, "after {n} clocks");
    }
    // 20 % 16 == 4.  Reset mid-cycle: clock is high, no edge involved.
    sim.set_input("clk", 1).unwrap();
    sim.set_input("rst", 1).unwrap();
    assert_eq!(sim.read("q").unwrap(), 0, "async reset acts immediately");
    sim.set_input("clk", 0).unwrap();
    for _ in 0..3 {
        sim.tick("clk").unwrap();
        assert_eq!(sim.read("q").unwrap(), 0, "held in reset");
    }
    sim.set_input("rst", 0).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!(sim.read("q").unwrap(), 1);
}

// ---------------------------------------------------------------------------
// 2. Shift register race test
// ---------------------------------------------------------------------------

#[test]
fn shift_register_moves_one_stage_per_edge() {
    let top = module(
        "shift",
        vec![
            input("clk", 1),
            input("din", 1),
            output("a", 1),
            output("b", 1),
        ],
        vec![],
        vec![
            // Listed B-first on purpose: order must not matter.
            g(
                "fb",
                "DFF",
                &[("D", "a", 0), ("CLK", "clk", 0), ("Q", "b", 0)],
            ),
            g(
                "fa",
                "DFF",
                &[("D", "din", 0), ("CLK", "clk", 0), ("Q", "a", 0)],
            ),
        ],
    );
    let mut sim = HnlSimulator::new(&netlist(top)).unwrap();
    sim.set_input("din", 1).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (1, 0));
    sim.set_input("din", 0).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (0, 1));
    sim.tick("clk").unwrap();
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (0, 0));
}

// ---------------------------------------------------------------------------
// 3. JSON round trip
// ---------------------------------------------------------------------------

#[test]
fn json_round_trip_resimulates_identically() {
    let original = counter();
    let back = Netlist::from_json(&original.to_json().unwrap()).unwrap();
    let mut a = HnlSimulator::new(&original).unwrap();
    let mut b = HnlSimulator::new(&back).unwrap();
    for _ in 0..40 {
        a.tick("clk").unwrap();
        b.tick("clk").unwrap();
        assert_eq!(a.read("q").unwrap(), b.read("q").unwrap());
    }
}

// ---------------------------------------------------------------------------
// 4. Hierarchy: ripple adder from a full-adder module
// ---------------------------------------------------------------------------

fn full_adder_module() -> Module {
    module(
        "fa",
        vec![
            input("a", 1),
            input("b", 1),
            input("cin", 1),
            output("s", 1),
            output("cout", 1),
        ],
        vec![Net::new("x", 1), Net::new("a1", 1), Net::new("a2", 1)],
        vec![
            g("x1", "XOR2", &[("A", "a", 0), ("B", "b", 0), ("Y", "x", 0)]),
            g(
                "x2",
                "XOR2",
                &[("A", "x", 0), ("B", "cin", 0), ("Y", "s", 0)],
            ),
            g(
                "n1",
                "AND2",
                &[("A", "a", 0), ("B", "b", 0), ("Y", "a1", 0)],
            ),
            g(
                "n2",
                "AND2",
                &[("A", "x", 0), ("B", "cin", 0), ("Y", "a2", 0)],
            ),
            g(
                "o1",
                "OR2",
                &[("A", "a1", 0), ("B", "a2", 0), ("Y", "cout", 0)],
            ),
        ],
    )
}

fn adder_ports() -> Vec<Port> {
    vec![
        input("a", 4),
        input("b", 4),
        input("cin", 1),
        output("sum", 4),
        output("cout", 1),
    ]
}

fn hier_adder() -> Netlist {
    let mut insts = Vec::new();
    for i in 0..4u32 {
        let cin = if i == 0 { ("cin", 0) } else { ("c", i - 1) };
        let cout = if i == 3 { ("cout", 0) } else { ("c", i) };
        insts.push(g(
            &format!("fa{i}"),
            "fa",
            &[
                ("a", "a", i),
                ("b", "b", i),
                ("cin", cin.0, cin.1),
                ("s", "sum", i),
                ("cout", cout.0, cout.1),
            ],
        ));
    }
    let mut nl = netlist(module("add4", adder_ports(), vec![Net::new("c", 3)], insts));
    nl.modules.insert("fa".into(), full_adder_module());
    nl
}

fn flat_adder() -> Netlist {
    let mut insts = Vec::new();
    let mut nets = vec![Net::new("c", 3)];
    for i in 0..4u32 {
        let cin = if i == 0 { ("cin", 0) } else { ("c", i - 1) };
        let cout = if i == 3 { ("cout", 0) } else { ("c", i) };
        for n in ["x", "a1", "a2"] {
            nets.push(Net::new(format!("{n}{i}"), 1));
        }
        let (x, a1, a2) = (format!("x{i}"), format!("a1{i}"), format!("a2{i}"));
        insts.push(g("", "XOR2", &[("A", "a", i), ("B", "b", i), ("Y", &x, 0)]));
        insts.push(g(
            "",
            "XOR2",
            &[("A", &x, 0), ("B", cin.0, cin.1), ("Y", "sum", i)],
        ));
        insts.push(g(
            "",
            "AND2",
            &[("A", "a", i), ("B", "b", i), ("Y", &a1, 0)],
        ));
        insts.push(g(
            "",
            "AND2",
            &[("A", &x, 0), ("B", cin.0, cin.1), ("Y", &a2, 0)],
        ));
        insts.push(g(
            "",
            "OR2",
            &[("A", &a1, 0), ("B", &a2, 0), ("Y", cout.0, cout.1)],
        ));
    }
    for (k, inst) in insts.iter_mut().enumerate() {
        inst.name = format!("u{k}");
    }
    netlist(module("add4", adder_ports(), nets, insts))
}

#[test]
fn hierarchical_adder_matches_flat_and_arithmetic() {
    let mut h = HnlSimulator::new(&hier_adder()).unwrap();
    let mut f = HnlSimulator::new(&flat_adder()).unwrap();
    assert_eq!(h.cell_count(), 20);
    for a in 0..16u64 {
        for b in 0..16u64 {
            for cin in 0..2u64 {
                for s in [&mut h, &mut f] {
                    s.set_input("a", a).unwrap();
                    s.set_input("b", b).unwrap();
                    s.set_input("cin", cin).unwrap();
                }
                let want = a + b + cin;
                for s in [&h, &f] {
                    assert_eq!(s.read("sum").unwrap(), want & 15);
                    assert_eq!(s.read("cout").unwrap(), want >> 4);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 5. Truth tables
// ---------------------------------------------------------------------------

fn cell_model(ty: &str, v: &[bool]) -> bool {
    let all = v.iter().all(|&x| x);
    let any = v.iter().any(|&x| x);
    let par = v.iter().fold(false, |a, &x| a ^ x);
    match ty {
        "BUF" => v[0],
        "NOT" => !v[0],
        "MUX2" => {
            if v[2] {
                v[1]
            } else {
                v[0]
            }
        }
        "CONST_0" => false,
        "CONST_1" => true,
        t if t.starts_with("AND") => all,
        t if t.starts_with("OR") => any,
        t if t.starts_with("NAND") => !all,
        t if t.starts_with("NOR") => !any,
        t if t.starts_with("XOR") => par,
        t if t.starts_with("XNOR") => !par,
        _ => unreachable!(),
    }
}

#[test]
fn every_builtin_cell_truth_table() {
    let cells: Vec<(&str, usize)> = vec![
        ("BUF", 1),
        ("NOT", 1),
        ("AND2", 2),
        ("AND3", 3),
        ("AND4", 4),
        ("OR2", 2),
        ("OR3", 3),
        ("OR4", 4),
        ("NAND2", 2),
        ("NAND3", 3),
        ("NAND4", 4),
        ("NOR2", 2),
        ("NOR3", 3),
        ("NOR4", 4),
        ("XOR2", 2),
        ("XOR3", 3),
        ("XNOR2", 2),
        ("XNOR3", 3),
        ("MUX2", 3),
        ("CONST_0", 0),
        ("CONST_1", 0),
    ];
    for (ty, n) in cells {
        let pins: Vec<&str> = if ty == "MUX2" {
            vec!["A", "B", "S"]
        } else {
            ["A", "B", "C", "D"][..n].to_vec()
        };
        let mut ports: Vec<Port> = pins.iter().map(|p| input(&format!("i{p}"), 1)).collect();
        ports.push(output("y", 1));
        let mut conns: Vec<(&str, String, u32)> =
            pins.iter().map(|p| (*p, format!("i{p}"), 0)).collect();
        conns.push(("Y", "y".to_string(), 0));
        let refs: Vec<(&str, &str, u32)> =
            conns.iter().map(|(p, n, b)| (*p, n.as_str(), *b)).collect();
        let mut sim = HnlSimulator::new(&netlist(module(
            "c",
            ports,
            vec![],
            vec![g("u", ty, &refs)],
        )))
        .unwrap();
        for combo in 0..(1u32 << n) {
            let v: Vec<bool> = (0..n).map(|i| (combo >> i) & 1 == 1).collect();
            for (i, p) in pins.iter().enumerate() {
                sim.set_input(&format!("i{p}"), v[i] as u64).unwrap();
            }
            assert_eq!(
                sim.read("y").unwrap() == 1,
                cell_model(ty, &v),
                "{ty} {combo:#b}"
            );
        }
    }
}

#[test]
fn flop_priority_table() {
    for ty in ["DFF", "DFF_R", "DFF_S", "DFF_RS"] {
        let has_r = ty.ends_with("_R") || ty.ends_with("_RS");
        let has_s = ty.ends_with("_S") || ty.ends_with("_RS");
        let mut ports = vec![input("clk", 1), input("d", 1), output("q", 1)];
        let mut pins = vec![("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 0)];
        if has_r {
            ports.push(input("r", 1));
            pins.push(("R", "r", 0));
        }
        if has_s {
            ports.push(input("s", 1));
            pins.push(("S", "s", 0));
        }
        let nl = netlist(module("f", ports, vec![], vec![g("u", ty, &pins)]));
        for q0 in 0..2u64 {
            for d in 0..2u64 {
                for r in 0..2u64 {
                    for s in 0..2u64 {
                        if (r == 1 && !has_r) || (s == 1 && !has_s) {
                            continue;
                        }
                        let mut sim = HnlSimulator::new(&nl).unwrap();
                        // Load q0 through the data path (S/R are 0).
                        sim.set_input("d", q0).unwrap();
                        sim.tick("clk").unwrap();
                        assert_eq!(sim.read("q").unwrap(), q0);
                        // Level-sensitive part: no edge.
                        sim.set_input("d", d).unwrap();
                        if has_r {
                            sim.set_input("r", r).unwrap();
                        }
                        if has_s {
                            sim.set_input("s", s).unwrap();
                        }
                        let level = if r == 1 {
                            0
                        } else if s == 1 {
                            1
                        } else {
                            q0
                        };
                        assert_eq!(
                            sim.read("q").unwrap(),
                            level,
                            "{ty} level q0={q0} r={r} s={s}"
                        );
                        // Rising edge.
                        sim.tick("clk").unwrap();
                        let edge = if r == 1 {
                            0
                        } else if s == 1 {
                            1
                        } else {
                            d
                        };
                        assert_eq!(sim.read("q").unwrap(), edge, "{ty} edge d={d} r={r} s={s}");
                    }
                }
            }
        }
    }
}

#[test]
fn power_up_state_is_settled() {
    // NOT(0) = 1, CONST_1, and async set already visible at power-up.
    let top = module(
        "p",
        vec![
            input("clk", 1),
            input("sset", 1),
            output("n", 1),
            output("one", 1),
            output("q", 1),
        ],
        vec![],
        vec![
            g("a", "NOT", &[("A", "sset", 0), ("Y", "n", 0)]),
            g("b", "CONST_1", &[("Y", "one", 0)]),
            g(
                "c",
                "DFF_S",
                &[
                    ("D", "sset", 0),
                    ("CLK", "clk", 0),
                    ("S", "n", 0),
                    ("Q", "q", 0),
                ],
            ),
        ],
    );
    let sim = HnlSimulator::new(&netlist(top)).unwrap();
    assert_eq!(sim.read("n").unwrap(), 1);
    assert_eq!(sim.read("one").unwrap(), 1);
    assert_eq!(sim.read("q").unwrap(), 1);
}

#[test]
fn two_clock_domains_are_independent() {
    let top = module(
        "two",
        vec![
            input("c1", 1),
            input("c2", 1),
            input("d", 1),
            output("q1", 1),
            output("q2", 1),
        ],
        vec![],
        vec![
            g(
                "f1",
                "DFF",
                &[("D", "d", 0), ("CLK", "c1", 0), ("Q", "q1", 0)],
            ),
            g(
                "f2",
                "DFF",
                &[("D", "d", 0), ("CLK", "c2", 0), ("Q", "q2", 0)],
            ),
        ],
    );
    let mut sim = HnlSimulator::new(&netlist(top)).unwrap();
    sim.set_input("d", 1).unwrap();
    sim.tick("c1").unwrap();
    assert_eq!((sim.read("q1").unwrap(), sim.read("q2").unwrap()), (1, 0));
    sim.tick("c2").unwrap();
    assert_eq!((sim.read("q1").unwrap(), sim.read("q2").unwrap()), (1, 1));
}

// ---------------------------------------------------------------------------
// 6. 64-way mode == 64 scalar runs
// ---------------------------------------------------------------------------

/// Random but acyclic netlist: inputs clk, in0..3, rst, st; 8 flops of mixed
/// kinds; 40 random gates over everything defined so far.
fn random_netlist(seed: u64) -> (Netlist, Vec<String>) {
    let mut st = seed;
    let types: [(&str, usize); 8] = [
        ("NOT", 1),
        ("AND3", 3),
        ("NOR2", 2),
        ("XOR3", 3),
        ("XNOR2", 2),
        ("NAND4", 4),
        ("OR2", 2),
        ("MUX2", 3),
    ];
    // (net, bit) sources available as gate inputs.
    let mut srcs: Vec<(String, u32)> = vec![];
    for i in 0..4 {
        srcs.push(("inp".into(), i));
    }
    let mut insts = vec![];
    let mut nets = vec![Net::new("w", 40), Net::new("qq", 8)];
    for i in 0..8 {
        srcs.push(("qq".into(), i));
    }
    for k in 0..40u32 {
        let (ty, n) = types[(xorshift(&mut st) % 8) as usize];
        let pin_names: &[&str] = if ty == "MUX2" {
            &["A", "B", "S"]
        } else {
            &["A", "B", "C", "D"]
        };
        let mut conn: Vec<(&str, String, u32)> = vec![];
        for p in pin_names.iter().take(n) {
            let (net, bit) = srcs[(xorshift(&mut st) % srcs.len() as u64) as usize].clone();
            conn.push((p, net, bit));
        }
        conn.push(("Y", "w".into(), k));
        let refs: Vec<(&str, &str, u32)> =
            conn.iter().map(|(p, n, b)| (*p, n.as_str(), *b)).collect();
        insts.push(g(&format!("g{k}"), ty, &refs));
        srcs.push(("w".into(), k));
    }
    let flop_types = ["DFF", "DFF_R", "DFF_S", "DFF_RS"];
    for i in 0..8u32 {
        let ty = flop_types[(xorshift(&mut st) % 4) as usize];
        let (dn, db) = srcs[(xorshift(&mut st) % srcs.len() as u64) as usize].clone();
        let mut pins = vec![("D", dn.as_str(), db), ("CLK", "clk", 0), ("Q", "qq", i)];
        if ty.ends_with("_R") || ty.ends_with("_RS") {
            pins.push(("R", "inp", 4));
        }
        if ty.ends_with("_S") || ty.ends_with("_RS") {
            pins.push(("S", "inp", 5));
        }
        insts.push(g(&format!("f{i}"), ty, &pins));
    }
    nets.push(Net::new("unused", 1));
    let top = module("rnd", vec![input("clk", 1), input("inp", 6)], nets, insts);
    (netlist(top), vec!["w".into(), "qq".into()])
}

#[test]
fn lanes64_equal_64_scalar_runs() {
    for seed in [0x1234_5678_9abc_def1u64, 0xdead_beef_cafe_f00d, 42] {
        let (nl, watch) = random_netlist(seed);
        let mut wide = HnlSimulator64::new(&nl).unwrap();
        let mut scalars: Vec<HnlSimulator> =
            (0..64).map(|_| HnlSimulator::new(&nl).unwrap()).collect();
        let mut st = seed | 1;
        for cycle in 0..60 {
            // Per-lane random 6-bit input value; R/S are active ~1/4 of the time.
            let lanes: Vec<u64> = (0..6)
                .map(|bit| {
                    let w = xorshift(&mut st);
                    if bit >= 4 {
                        w & xorshift(&mut st)
                    } else {
                        w
                    }
                })
                .collect();
            wide.set_input_lanes("inp", &lanes).unwrap();
            for (k, s) in scalars.iter_mut().enumerate() {
                let v: u64 = (0..6).map(|b| ((lanes[b] >> k) & 1) << b).sum();
                s.set_input("inp", v).unwrap();
            }
            wide.tick("clk").unwrap();
            for s in scalars.iter_mut() {
                s.tick("clk").unwrap();
            }
            for name in &watch {
                for (k, s) in scalars.iter().enumerate() {
                    assert_eq!(
                        wide.read_lane(name, k).unwrap(),
                        s.read(name).unwrap(),
                        "seed {seed:#x} cycle {cycle} lane {k} net {name}"
                    );
                }
            }
        }
    }
}

#[test]
fn lane_accessors() {
    let mut sim = HnlSimulator64::new(&counter()).unwrap();
    sim.set_input("rst", 0).unwrap();
    sim.tick("clk").unwrap();
    let lanes = sim.read_lanes("q").unwrap();
    assert_eq!(lanes, vec![!0, 0, 0, 0]);
    assert!(matches!(sim.read_lane("q", 64), Err(HnlError::BadLane(_))));
    // Reset only lane 3.
    sim.set_input_lanes("rst", &[1 << 3]).unwrap();
    assert_eq!(sim.read_lane("q", 3).unwrap(), 0);
    assert_eq!(sim.read_lane("q", 4).unwrap(), 1);
}

// ---------------------------------------------------------------------------
// State access
// ---------------------------------------------------------------------------

#[test]
fn state_round_trip_and_forced_reset() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    assert_eq!(sim.flop_names(), vec!["ff0", "ff1", "ff2", "ff3"]);
    for _ in 0..6 {
        sim.tick("clk").unwrap();
    }
    let st = sim.state();
    assert_eq!(st, vec![false, true, true, false]); // 6 = 0b0110
    let mut other = HnlSimulator::new(&counter()).unwrap();
    other.load_state(&st).unwrap();
    assert_eq!(other.read("q").unwrap(), 6);
    assert_eq!(other.state(), st);
    other.tick("clk").unwrap();
    assert_eq!(other.read("q").unwrap(), 7);
    // Named load keeps the other flops.
    other.load_state_named(&[("ff3", true)]).unwrap();
    assert_eq!(other.read("q").unwrap(), 15);
    assert!(matches!(
        other.load_state_named(&[("zz", true)]),
        Err(HnlError::UnknownSignal(_))
    ));
    assert!(matches!(
        other.load_state(&[true]),
        Err(HnlError::BadLane(_))
    ));
    // R = 1: loading ones yields 0 (reset beats the loaded value).
    other.set_input("rst", 1).unwrap();
    other.load_state(&[true; 4]).unwrap();
    assert_eq!(other.state(), vec![false; 4]);
    assert_eq!(other.read("q").unwrap(), 0);
}

#[test]
fn state_set_beats_load_and_reset_beats_set() {
    let top = module(
        "rs",
        vec![
            input("clk", 1),
            input("d", 1),
            input("r", 1),
            input("s", 1),
            output("q", 1),
        ],
        vec![],
        vec![g(
            "f",
            "DFF_RS",
            &[
                ("D", "d", 0),
                ("CLK", "clk", 0),
                ("R", "r", 0),
                ("S", "s", 0),
                ("Q", "q", 0),
            ],
        )],
    );
    let nl = netlist(top);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("s", 1).unwrap();
    sim.load_state(&[false]).unwrap();
    assert_eq!(sim.state(), vec![true]);
    sim.set_input("r", 1).unwrap();
    sim.load_state(&[true]).unwrap();
    assert_eq!(sim.state(), vec![false]);
}

#[test]
fn lanes64_state_access() {
    let mut sim = HnlSimulator64::new(&counter()).unwrap();
    // Lane k holds count (k % 16).
    let st: Vec<u64> = (0..4)
        .map(|bit| (0..64u64).fold(0, |w, k| w | (((k % 16) >> bit) & 1) << k))
        .collect();
    // Reset asserted in lanes 0..8 only.
    sim.set_input_lanes("rst", &[0xff]).unwrap();
    sim.load_state(&st).unwrap();
    let eff = sim.state();
    for k in 0..64usize {
        let want = if k < 8 { 0 } else { (k % 16) as u64 };
        assert_eq!(sim.read_lane("q", k).unwrap(), want, "lane {k}");
        let got: u64 = (0..4).map(|b| ((eff[b] >> k) & 1) << b).sum();
        assert_eq!(got, want);
    }
}

// ---------------------------------------------------------------------------
// 7. Errors
// ---------------------------------------------------------------------------

#[test]
fn derived_clock_is_rejected() {
    for gated in [true, false] {
        let top = module(
            "dc",
            vec![
                input("clk", 1),
                input("en", 1),
                input("d", 1),
                output("q", 1),
            ],
            vec![Net::new("gclk", 1)],
            vec![
                if gated {
                    g(
                        "g",
                        "AND2",
                        &[("A", "clk", 0), ("B", "en", 0), ("Y", "gclk", 0)],
                    )
                } else {
                    g("g", "NOT", &[("A", "clk", 0), ("Y", "gclk", 0)])
                },
                g(
                    "f",
                    "DFF",
                    &[("D", "d", 0), ("CLK", "gclk", 0), ("Q", "q", 0)],
                ),
            ],
        );
        let e = HnlSimulator::new(&netlist(top)).unwrap_err();
        assert!(matches!(e, HnlError::DerivedClock { .. }), "{e}");
    }
}

#[test]
fn flop_clocked_by_flop_output_is_rejected() {
    let top = module(
        "dc",
        vec![input("clk", 1), output("q", 1), output("q2", 1)],
        vec![Net::new("nq", 1)],
        vec![
            g("inv", "NOT", &[("A", "q", 0), ("Y", "nq", 0)]),
            g(
                "f1",
                "DFF",
                &[("D", "nq", 0), ("CLK", "clk", 0), ("Q", "q", 0)],
            ),
            g(
                "f2",
                "DFF",
                &[("D", "nq", 0), ("CLK", "q", 0), ("Q", "q2", 0)],
            ),
        ],
    );
    assert!(matches!(
        HnlSimulator::new(&netlist(top)).unwrap_err(),
        HnlError::DerivedClock { .. }
    ));
}

#[test]
fn combinational_loop_and_multiple_drivers_rejected_by_validate() {
    let looped = module(
        "loop",
        vec![output("y", 1)],
        vec![],
        vec![g("n", "NOT", &[("A", "y", 0), ("Y", "y", 0)])],
    );
    let e = HnlSimulator::new(&netlist(looped)).unwrap_err();
    assert!(matches!(e, HnlError::Invalid(_)), "{e}");
    assert!(e.to_string().contains("failed validation"));

    let two = module(
        "two",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![
            g("n1", "NOT", &[("A", "a", 0), ("Y", "y", 0)]),
            g("n2", "BUF", &[("A", "a", 0), ("Y", "y", 0)]),
        ],
    );
    assert!(matches!(
        HnlSimulator::new(&netlist(two)).unwrap_err(),
        HnlError::Invalid(_)
    ));
}

#[test]
fn unsupported_cells_and_ports_rejected() {
    let latch = module(
        "l",
        vec![input("d", 1), input("en", 1), output("q", 1)],
        vec![],
        vec![g(
            "u",
            "DLATCH",
            &[("D", "d", 0), ("EN", "en", 0), ("Q", "q", 0)],
        )],
    );
    let e = HnlSimulator::new(&netlist(latch)).unwrap_err();
    assert!(matches!(e, HnlError::Unsupported(_)), "{e}");
    assert!(e.to_string().contains("DLATCH"));

    let tbuf = module(
        "t",
        vec![input("a", 1), input("oe", 1), output("y", 1)],
        vec![],
        vec![g(
            "u",
            "TBUF",
            &[("A", "a", 0), ("OE", "oe", 0), ("Y", "y", 0)],
        )],
    );
    assert!(matches!(
        HnlSimulator::new(&netlist(tbuf)).unwrap_err(),
        HnlError::Unsupported(_)
    ));

    let io = module(
        "io",
        vec![
            input("a", 1),
            Port::new("p", Direction::Inout, 1),
            output("y", 1),
        ],
        vec![],
        vec![g("u", "BUF", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    let e = HnlSimulator::new(&netlist(io)).unwrap_err();
    assert!(
        matches!(e, HnlError::Unsupported(_) | HnlError::Invalid(_)),
        "INOUT must be rejected: {e}"
    );
}

#[test]
fn flatten_errors_are_surfaced() {
    let top = module(
        "top",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![g("u", "nope", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    let e = HnlSimulator::new(&netlist(top)).unwrap_err();
    assert!(matches!(e, HnlError::Netlist(_)), "{e}");
    assert!(e.to_string().contains("flatten failed"));
}

#[test]
fn port_and_value_errors() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    assert!(matches!(
        sim.set_input("nope", 0),
        Err(HnlError::UnknownSignal(_))
    ));
    assert!(matches!(sim.read("nope"), Err(HnlError::UnknownSignal(_))));
    // Internal net: readable, but not a port.
    assert_eq!(sim.read("c1").unwrap(), 0);
    assert!(matches!(
        sim.set_input("c1", 0),
        Err(HnlError::UnknownPort(_))
    ));
    // Output port is not drivable.
    assert!(matches!(
        sim.set_input("q", 0),
        Err(HnlError::NotAnInput(_))
    ));
    // Overflow.
    assert!(matches!(
        sim.set_input("rst", 2),
        Err(HnlError::ValueOverflow { .. })
    ));
    // tick needs a 1-bit input.
    assert!(matches!(sim.tick("q"), Err(HnlError::BadClock(_))));
    assert!(matches!(sim.tick("nope"), Err(HnlError::UnknownSignal(_))));
    // Wrong lane-vector length.
    let mut wide = HnlSimulator64::new(&counter()).unwrap();
    assert!(matches!(
        wide.set_input_lanes("rst", &[0, 0]),
        Err(HnlError::BadLane(_))
    ));
    let e = sim.set_input("rst", 2).unwrap_err();
    assert!(e.to_string().contains("does not fit"));
}

#[test]
fn wide_ports_cannot_be_u64() {
    let top = module(
        "w",
        vec![input("a", 70), output("y", 70)],
        vec![],
        (0..70)
            .map(|i| g(&format!("b{i}"), "BUF", &[("A", "a", i), ("Y", "y", i)]))
            .collect(),
    );
    let mut sim = HnlSimulator::new(&netlist(top)).unwrap();
    assert!(matches!(
        sim.set_input("a", 0),
        Err(HnlError::WidthTooLarge { .. })
    ));
    assert!(matches!(sim.read("y"), Err(HnlError::WidthTooLarge { .. })));
    let mut ones = vec![false; 70];
    ones[69] = true;
    sim.set_input_lanes("a", &ones).unwrap();
    assert!(sim.read_lanes("y").unwrap()[69]);
}

#[test]
fn full_width_64_bit_port() {
    let top = module(
        "w",
        vec![input("a", 64), output("y", 64)],
        vec![],
        (0..64)
            .map(|i| g(&format!("b{i}"), "BUF", &[("A", "a", i), ("Y", "y", i)]))
            .collect(),
    );
    let mut sim = HnlSimulator::new(&netlist(top)).unwrap();
    sim.set_input("a", u64::MAX).unwrap();
    assert_eq!(sim.read("y").unwrap(), u64::MAX);
}

#[test]
fn state_dependent_async_feedback_is_rejected_at_construction() {
    // R = Q, S = NOT Q: the old oscillator.  Controls must not depend on
    // flop state (HNLF s1.4), so the design is refused up front.
    let top = module(
        "osc",
        vec![input("clk", 1), input("d", 1), output("q", 1)],
        vec![Net::new("nq", 1)],
        vec![
            g("n", "NOT", &[("A", "q", 0), ("Y", "nq", 0)]),
            g(
                "f",
                "DFF_RS",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("R", "q", 0),
                    ("S", "nq", 0),
                    ("Q", "q", 0),
                ],
            ),
        ],
    );
    let e = HnlSimulator::new(&netlist(top)).unwrap_err();
    assert!(matches!(e, HnlError::Unsupported(_)), "{e}");
    assert!(e.to_string().contains("depends on flop state"));
}

#[test]
fn error_display_strings() {
    let samples = [
        HnlError::CombinationalLoop,
        HnlError::Poisoned,
        HnlError::LimitExceeded("x".into()),
        HnlError::NotAnInput("x".into()),
        HnlError::UnknownPort("x".into()),
        HnlError::WidthTooLarge {
            name: "x".into(),
            width: 70,
        },
        HnlError::BadClock("x".into()),
        HnlError::BadLane("x".into()),
        HnlError::DerivedClock {
            instance: "f".into(),
        },
    ];
    for e in samples {
        assert!(!e.to_string().is_empty());
    }
}

// ---------------------------------------------------------------------------
// 8. Benchmark (run with `cargo test --release -- --ignored --nocapture`)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "release-mode benchmark; BUILD runs it with --release -- --ignored"]
fn benchmark_1000_cells_10000_cycles() {
    // 250 stages x (DFF + XOR2 + AND2 + NOT) = 1,000 cells.
    let n = 250u32;
    let mut insts = vec![];
    for i in 0..n {
        let p1 = (i + n - 1) % n;
        let p2 = (i + n - 2) % n;
        let p3 = (i + n - 3) % n;
        insts.push(g(
            &format!("n{i}"),
            "NOT",
            &[("A", "q", p1), ("Y", "nq", i)],
        ));
        insts.push(g(
            &format!("a{i}"),
            "AND2",
            &[("A", "q", p2), ("B", "q", p3), ("Y", "t", i)],
        ));
        insts.push(g(
            &format!("x{i}"),
            "XOR2",
            &[("A", "nq", i), ("B", "t", i), ("Y", "d", i)],
        ));
        insts.push(g(
            &format!("f{i}"),
            "DFF",
            &[("D", "d", i), ("CLK", "clk", 0), ("Q", "q", i)],
        ));
    }
    let top = module(
        "bench",
        vec![input("clk", 1), output("q", n)],
        vec![Net::new("nq", n), Net::new("t", n), Net::new("d", n)],
        insts,
    );
    let nl = netlist(top);
    let mut sim = HnlSimulator::new(&nl).unwrap();
    assert_eq!(sim.cell_count(), 1000);
    let t = std::time::Instant::now();
    for _ in 0..10_000 {
        sim.tick("clk").unwrap();
    }
    let dt = t.elapsed();
    println!(
        "scalar: 1000 cells x 10000 cycles in {:?} ({:.0} cycles/s)",
        dt,
        10_000.0 / dt.as_secs_f64()
    );
    let mut wide = HnlSimulator64::new(&nl).unwrap();
    let t = std::time::Instant::now();
    for _ in 0..10_000 {
        wide.tick("clk").unwrap();
    }
    let dt = t.elapsed();
    println!(
        "64-lane: 1000 cells x 10000 cycles in {:?} ({:.0} lane-cycles/s)",
        dt,
        640_000.0 / dt.as_secs_f64()
    );
    // Behavioural checks (so the run is a test, not just a stopwatch): the
    // cost is exactly three updates per tick, each costing one pass over the
    // 750 logic cells plus one visit to each of the 250 flops...
    let w0 = sim.work();
    sim.tick("clk").unwrap();
    assert_eq!(sim.work() - w0, 3 * (750 + 250));
    wide.tick("clk").unwrap();
    // ...and every lane of the 64-lane run equals the scalar run (same
    // stimulus: only a clock).
    let scalar = sim.state();
    for (lane_words, &bit) in wide.state().iter().zip(&scalar) {
        assert!(*lane_words == 0 || *lane_words == !0, "lanes diverged");
        assert_eq!(*lane_words == !0, bit);
    }
}
