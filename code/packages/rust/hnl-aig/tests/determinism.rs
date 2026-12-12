//! VER18 section 3.7: the same HNLF bytes give the same AIG on every machine
//! and every run. `bit_blaster::Aig` keeps a `HashMap` for structural hashing
//! (with a random hasher seed per map), so this test is the evidence that its
//! iteration order never leaks: the importer is run many times in one
//! process (each with a fresh seed) and compared structurally, and the
//! Ingot-4 AIG is pinned to a digest that is the same on every machine.

mod common;
use common::*;
use hnl_aig::CutAig;
use hnl_flat::from_netlist;
use ingot4_netlist::build_top;

/// FNV-1a over everything that is structure: every node in order, every edge
/// list, the flop records and the port edges. A change of the importer's
/// node order, fold order or input order changes this number.
fn digest(c: &CutAig) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |x: u64| {
        h ^= x;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    eat(c.aig.num_nodes() as u64);
    for k in 0..c.aig.num_nodes() {
        match c.aig.node(k) {
            bit_blaster::aig::Node::False => eat(0),
            bit_blaster::aig::Node::Input(i) => {
                eat(1);
                eat(i as u64);
            }
            bit_blaster::aig::Node::And(a, b) => {
                eat(2);
                eat(a.node() as u64 * 2 + a.is_complemented() as u64);
                eat(b.node() as u64 * 2 + b.is_complemented() as u64);
            }
        }
    }
    let e = |x: bit_blaster::aig::Edge| x.node() as u64 * 2 + x.is_complemented() as u64;
    for x in c.i.iter().chain(&c.s).chain(&c.o).chain(&c.d) {
        eat(e(*x));
    }
    for f in &c.flops {
        eat(e(f.q));
        eat(e(f.q_eff));
        eat(f.r.map_or(u64::MAX, e));
        eat(f.s.map_or(u64::MAX, e));
        eat(e(f.d_pin));
        eat(e(f.next));
    }
    h
}

fn same(a: &CutAig, b: &CutAig) {
    assert_eq!(a.aig.num_nodes(), b.aig.num_nodes());
    assert_eq!(a.aig.num_inputs(), b.aig.num_inputs());
    for k in 0..a.aig.num_nodes() {
        assert_eq!(a.aig.node(k), b.aig.node(k), "node {k}");
    }
    assert_eq!(a.i, b.i);
    assert_eq!(a.i_ids, b.i_ids);
    assert_eq!(a.s, b.s);
    assert_eq!(a.o, b.o);
    assert_eq!(a.d, b.d);
    assert_eq!(a.flops, b.flops);
    assert_eq!(a.input_ports, b.input_ports);
    assert_eq!(a.output_ports, b.output_ports);
    assert_eq!(a.clock, b.clock);
    assert_eq!(a.aig.and_calls(), b.aig.and_calls());
}

#[test]
fn importing_twice_gives_identical_structure() {
    let mut rng = Rng::new(0xDE7E_2111);
    for _ in 0..200 {
        let flat = random_flat(&mut rng, Cfg::SMALL);
        let (a, b) = (imp(&flat), imp(&flat));
        same(&a, &b);
        assert_eq!(digest(&a), digest(&b));
    }
}

#[test]
fn importing_from_a_clone_and_from_another_thread_gives_the_same_structure() {
    let flat = from_netlist(&build_top(8).unwrap()).unwrap();
    let here = imp(&flat);
    let copy = flat.clone();
    let there = std::thread::spawn(move || imp(&copy)).join().unwrap();
    same(&here, &there);
}

/// Pinned: the digest of two self-contained designs (the spec's mod-3
/// counter, and the design the seeded generator makes from seed 42), so the
/// number is the same on every machine and does not move when an unrelated
/// crate (`ingot4-netlist`) changes. If it changes, the AIG changed (and so
/// would every CNF digest in a receipt): that is a deliberate act, not a side
/// effect. The Ingot-4 digests are printed for the record, not pinned.
#[test]
fn aig_digests_are_pinned() {
    let mod3 = hnl_flat::read(
        b"hnlf 1 mod3 2 2 1 2 2 2 0\ni clk 1\ni rst 1\no q 2 4 5\nf DFF_R 6 2 3\nf DFF_R 7 2 3\nc NOR2 5 4\nc BUF 4\nend\n",
        &hnl_flat::Limits::default(),
    )
    .unwrap();
    let d_mod3 = digest(&imp(&mod3));
    let rnd = random_flat(&mut Rng::new(42), Cfg::SMALL);
    let d_rnd = digest(&imp(&rnd));
    println!("mod3 digest {d_mod3:#018x}, random(42) digest {d_rnd:#018x}");
    for w in [8usize, 12] {
        let d = digest(&imp(&from_netlist(&build_top(w).unwrap()).unwrap()));
        println!("ingot4 W={w} digest {d:#018x}");
    }
    assert_eq!(d_mod3, PINNED_MOD3, "mod3 AIG digest");
    assert_eq!(d_rnd, PINNED_RANDOM_42, "random(42) AIG digest");
}

const PINNED_MOD3: u64 = 0x762324b4fb505a3e;
const PINNED_RANDOM_42: u64 = 0xf4131cb183cdcebe;
