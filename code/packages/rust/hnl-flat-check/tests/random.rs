//! A seeded, deterministic differential test: random hierarchies, our elaboration against the
//! flattener itself.
//!
//! The hand-written fixtures show the features one at a time.  This test shows that the
//! *second reading* of the specification agrees with the flattener on designs nobody chose:
//! hierarchies of up to five module levels (instance depth four), modules instantiated several times (also from different
//! parents), names drawn from a small pool so that `a_b` + `c` meets `a` + `b_c` and the
//! `_1`, `_2` suffixes are needed, buses wired in reversed bit order, child outputs left
//! unconnected (HNL requires every input of an instance to be connected), outputs passed straight through from a child's port to the parent's port,
//! flip-flops of two kinds, and constants.
//!
//! For every design, three things must hold:
//!
//! 1. the converter accepts it (so the generator is making legal designs);
//! 2. the flat names and the net each primitive pin sits on, as `Netlist::flatten()` spells
//!    them, are exactly the names and wires of our elaboration, leaf for leaf and pin for pin;
//! 3. `check` accepts the converter's flat file.
//!
//! Both sides are exercised by name here on purpose: the sources of the *crate* never call the
//! flattener (`independence.rs`), but a test is where the two readings are held against each
//! other.

mod common;

use common::*;
use gate_netlist_format::{Instance, Module, NetSlice, Netlist};
use hnl_flat::from_netlist;
use hnl_flat_check::{check, elaborate, Class};

/// xorshift64*: small, seedable, and the same on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

/// Names that join into each other: `a`+`b_c` and `a_b`+`c` are both `a_b_c`; the digit-suffixed
/// ones (`a_1`, `a_b_1`, `a_1_1`) collide with the `_1`, `_2` suffixes the allocator hands out.
const POOL: [&str; 11] = [
    "a", "b", "c", "u", "a_b", "b_c", "a_b_c", "g", "a_1", "a_b_1", "a_1_1",
];

/// What the generator did, summed over all designs, to show the test is not vacuous.
#[derive(Default, Debug)]
struct Seen {
    modules_below_top: usize,
    pass_throughs: usize,
    unconnected_ports: usize,
    reversed_buses: usize,
}

struct ModGen<'a> {
    rng: &'a mut Rng,
    seen: &'a mut Seen,
}

impl ModGen<'_> {
    /// A name from the pool that the module has not used yet (names are only unique per module).
    fn fresh(&mut self, used: &mut Vec<String>) -> String {
        for _ in 0..6 {
            let n = POOL[self.rng.below(POOL.len())].to_string();
            if !used.contains(&n) {
                used.push(n.clone());
                return n;
            }
        }
        let n = format!("z{}", used.len());
        used.push(n.clone());
        n
    }

    /// One module `name`: the same interface everywhere (`clk rst i0 i1[2] spare` in,
    /// `o0 o1[2]` out), instances of modules above `first_child`.
    fn module(&mut self, name: &str, children: &[String]) -> Module {
        let mut m = Module::new(name);
        for &(n, d, w) in &[
            ("clk", IN, 1),
            ("rst", IN, 1),
            ("i0", IN, 1),
            ("i1", IN, 2),
            ("spare", IN, 1),
            ("o0", OUT, 1),
            ("o1", OUT, 2),
        ] {
            m.ports.push(gate_netlist_format::Port::new(n, d, w));
        }
        // Wires a gate may read: (net, bit).
        let mut avail: Vec<(String, u32)> =
            vec![("i0".into(), 0), ("i1".into(), 0), ("i1".into(), 1)];
        let mut inst_names: Vec<String> = Vec::new();
        let mut net_names: Vec<String> = Vec::new();
        let (mut o0_done, mut o1_done) = (false, false);
        // The chain: the first child, twice, then a few more steps.
        let mut plan: Vec<u8> = vec![b'S'; children.len().min(1) * 2];
        for _ in 0..(2 + self.rng.below(6)) {
            plan.push(b"GGGFCS"[self.rng.below(6)]);
        }
        for step in plan {
            match step {
                b'G' | b'C' | b'F' => {
                    let iname = self.fresh(&mut inst_names);
                    let nname = self.fresh(&mut net_names);
                    m.nets.push(gate_netlist_format::Net::new(&nname, 1));
                    let pick =
                        |s: &mut Self, v: &Vec<(String, u32)>| v[s.rng.below(v.len())].clone();
                    let i = if step == b'C' {
                        inst(&iname, "CONST_1", &[("Y", &nname, 0)])
                    } else if step == b'F' {
                        let (dn, db) = pick(self, &avail);
                        if self.rng.chance(1, 2) {
                            inst(
                                &iname,
                                "DFF",
                                &[("D", &dn, db), ("CLK", "clk", 0), ("Q", &nname, 0)],
                            )
                        } else {
                            inst(
                                &iname,
                                "DFF_R",
                                &[
                                    ("D", &dn, db),
                                    ("CLK", "clk", 0),
                                    ("R", "rst", 0),
                                    ("Q", &nname, 0),
                                ],
                            )
                        }
                    } else {
                        let kind = self.rng.below(4);
                        let (a, b, c) =
                            (pick(self, &avail), pick(self, &avail), pick(self, &avail));
                        match kind {
                            0 => inst(&iname, "NOT", &[("A", &a.0, a.1), ("Y", &nname, 0)]),
                            1 => inst(
                                &iname,
                                "AND2",
                                &[("A", &a.0, a.1), ("B", &b.0, b.1), ("Y", &nname, 0)],
                            ),
                            2 => inst(
                                &iname,
                                "XOR2",
                                &[("A", &a.0, a.1), ("B", &b.0, b.1), ("Y", &nname, 0)],
                            ),
                            _ => inst(
                                &iname,
                                "MUX2",
                                &[
                                    ("A", &a.0, a.1),
                                    ("B", &b.0, b.1),
                                    ("S", &c.0, c.1),
                                    ("Y", &nname, 0),
                                ],
                            ),
                        }
                    };
                    m.instances.push(i);
                    avail.push((nname, 0));
                }
                _ => {
                    if children.is_empty() {
                        continue;
                    }
                    let iname = self.fresh(&mut inst_names);
                    let child = &children[if self.rng.chance(2, 3) {
                        0
                    } else {
                        self.rng.below(children.len())
                    }];
                    let mut conns: Vec<(&str, NetSlice)> = vec![
                        ("clk", NetSlice::single("clk", 0)),
                        ("rst", NetSlice::single("rst", 0)),
                    ];
                    let a = avail[self.rng.below(avail.len())].clone();
                    conns.push(("i0", NetSlice::single(&a.0, a.1)));
                    // The 2-bit input: the module's own bus, in either bit order.
                    let bits = if self.rng.chance(1, 2) {
                        vec![0, 1]
                    } else {
                        self.seen.reversed_buses += 1;
                        vec![1, 0]
                    };
                    conns.push((
                        "i1",
                        NetSlice {
                            net: "i1".into(),
                            bits,
                        },
                    ));
                    // Every input of a module instance must be connected (rule R3).
                    conns.push(("spare", NetSlice::single("spare", 0)));
                    // Outputs: straight onto this module's own output ports (a pass-through),
                    // onto fresh nets, or not connected at all.
                    if !o0_done && self.rng.chance(1, 3) {
                        conns.push(("o0", NetSlice::single("o0", 0)));
                        o0_done = true;
                        self.seen.pass_throughs += 1;
                    } else if self.rng.chance(2, 3) {
                        let n = self.fresh(&mut net_names);
                        m.nets.push(gate_netlist_format::Net::new(&n, 1));
                        conns.push(("o0", NetSlice::single(&n, 0)));
                        avail.push((n, 0));
                    } else {
                        self.seen.unconnected_ports += 1;
                    }
                    if !o1_done && self.rng.chance(1, 3) {
                        conns.push((
                            "o1",
                            NetSlice {
                                net: "o1".into(),
                                bits: vec![0, 1],
                            },
                        ));
                        o1_done = true;
                        self.seen.pass_throughs += 1;
                    } else if self.rng.chance(1, 2) {
                        let n = self.fresh(&mut net_names);
                        m.nets.push(gate_netlist_format::Net::new(&n, 2));
                        conns.push((
                            "o1",
                            NetSlice {
                                net: n.clone(),
                                bits: vec![0, 1],
                            },
                        ));
                        avail.push((n.clone(), 0));
                        avail.push((n, 1));
                    } else {
                        self.seen.unconnected_ports += 1;
                    }
                    let mut i = Instance::new(&iname, child);
                    for (p, s) in conns {
                        i = i.connect(p, s);
                    }
                    m.instances.push(i);
                }
            }
        }
        // Drive whatever output bits nothing drives yet, from something available.
        let tie = |m: &mut Module, port: &str, bit: u32, rng: &mut Rng, names: &mut Vec<String>| {
            let (n, b) = avail[rng.below(avail.len())].clone();
            let iname = {
                let mut k = names.len();
                loop {
                    let c = format!("t{k}");
                    if !names.contains(&c) {
                        names.push(c.clone());
                        break c;
                    }
                    k += 1;
                }
            };
            m.instances
                .push(inst(&iname, "BUF", &[("A", &n, b), ("Y", port, bit)]));
        };
        if !o0_done {
            tie(&mut m, "o0", 0, self.rng, &mut inst_names);
        }
        if !o1_done {
            tie(&mut m, "o1", 0, self.rng, &mut inst_names);
            tie(&mut m, "o1", 1, self.rng, &mut inst_names);
        }
        m
    }
}

fn design(seed: u64, seen: &mut Seen) -> Netlist {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let levels = 3 + rng.below(3);
    let names: Vec<String> = (0..levels).map(|i| format!("m{i}")).collect();
    let mut nl = Netlist::new("m0");
    for i in 0..levels {
        // Children are the modules below this one, the next one first.
        let children: Vec<String> = names[i + 1..].to_vec();
        let mut g = ModGen {
            rng: &mut rng,
            seen,
        };
        let m = g.module(&names[i], &children);
        if i > 0 {
            seen.modules_below_top += 1;
        }
        nl.modules.insert(m.name.clone(), m);
    }
    nl
}

#[test]
fn our_elaboration_agrees_with_flatten_on_random_hierarchies() {
    let mut seen = Seen::default();
    let (mut deepest, mut renamed, mut suffixed_nets, mut leaves, mut checked) = (0, 0, 0, 0, 0);
    for seed in 1..=400u64 {
        let nl = design(seed, &mut seen);
        let flat_hnl = nl
            .flatten()
            .unwrap_or_else(|e| panic!("seed {seed}: flatten refused the design: {e}"));
        let flat_top = &flat_hnl.modules[&flat_hnl.top];
        let e = elaborate(&nl).unwrap_or_else(|e| panic!("seed {seed}: elaborate: {e}"));
        assert_eq!(
            e.leaves.len(),
            flat_top.instances.len(),
            "seed {seed}: number of primitives"
        );
        for (leaf, fi) in e.leaves.iter().zip(&flat_top.instances) {
            assert_eq!(leaf.name, fi.name, "seed {seed}: flat instance name");
            let naive = if leaf.path.is_empty() {
                leaf.local.clone()
            } else {
                format!("{}_{}", leaf.path.join("_"), leaf.local)
            };
            if naive != leaf.name {
                renamed += 1;
            }
            deepest = deepest.max(leaf.path.len());
            let mut pins: Vec<(&str, usize)> = leaf.pins.iter().map(|&(p, w)| (p, w)).collect();
            let out_pin = if matches!(leaf.class, Class::Flop(_)) {
                "Q"
            } else {
                "Y"
            };
            if let Some(w) = leaf.out {
                pins.push((out_pin, w));
            }
            assert_eq!(
                pins.len(),
                fi.connections.len(),
                "seed {seed}: pins of {}",
                leaf.name
            );
            for (pin, w) in pins {
                let c = &fi.connections[pin];
                assert_eq!(c.bits.len(), 1);
                assert_eq!(
                    (e.wires[w].0.as_str(), e.wires[w].1),
                    (c.net.as_str(), c.bits[0]),
                    "seed {seed}: pin {pin} of {}",
                    leaf.name
                );
            }
            leaves += 1;
        }
        for (name, _) in &e.wires {
            let tail = name.rsplit('_').next().unwrap_or("");
            if name.contains('_') && !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
                suffixed_nets += 1;
            }
        }
        let flat = from_netlist(&nl).unwrap_or_else(|e| panic!("seed {seed}: converter: {e}"));
        check(&nl, &flat).unwrap_or_else(|r| panic!("seed {seed}: {r}"));
        checked += 1;
    }
    // The generator really did what the header says.
    assert_eq!(checked, 400);
    assert!(deepest >= 4, "depth reached: {deepest}");
    assert!(
        renamed >= 330,
        "leaves that needed a clash suffix: {renamed}"
    );
    assert!(
        suffixed_nets >= 8_500,
        "nets that needed a clash suffix: {suffixed_nets}"
    );
    assert!(leaves >= 34_000, "primitives compared: {leaves}");
    assert!(seen.pass_throughs >= 750, "{seen:?}");
    assert!(seen.unconnected_ports >= 1_050, "{seen:?}");
    assert!(seen.reversed_buses >= 800, "{seen:?}");
    assert!(seen.modules_below_top >= 590, "{seen:?}");
}
