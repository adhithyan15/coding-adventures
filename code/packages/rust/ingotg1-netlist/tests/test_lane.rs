//! G1-04, obligation **P3** (as far as a simulation can go): the `ig1_lane` netlist equals the
//! ISA model's `lane_step` on **every** step it is shown, and its sabotaged twins do not.
//!
//! ## The harness
//!
//! ```text
//!   ir(byte) done t[3:0] x y f lane_id clk rst        <- free inputs, like the lane's own ports
//!        |      |   |
//!        |      |   +--> start = (t == 0) , dload = (t == 15)      (what the lead glue will make)
//!        |      +------> done_gate --> go                          (G1-02)
//!        +-------------> ig1_decoder(go) --> control lines          (G1-05)
//!                                  |
//!                                  +--> ig1_lane  (inline, or the module instance)  --> moff c d
//! ```
//!
//! The lane is **not** fed state through its ports. Its 45 flip-flops are *loaded* into the
//! bit-parallel simulator (`load_state`: 64 independent random full states per call), the
//! inputs are applied, one clock edge is run, and the 45 flip-flops are read back. The
//! flip-flop to state-bit mapping comes from the flattened flop names (`r2_q_5` is bit 5 of
//! `r2`, `moff_0`, `c_q_3`, and the display register `q_3`); it is asserted to be a bijection
//! onto the 45 state bits, so a wrong mapping cannot pass quietly.
//!
//! The expectation is the ISA model: each simulator lane picks one of the model's four lanes
//! `k`, gets `X = 4g + k` and `lane_id = k`, and `step_cases` (i.e. `lane_step`, with the real
//! `done_step`-free `done` input) gives the state that lane must reach.
//!
//! ## What is run
//!
//! * **random**: 1,700 calls x 64 = 108,800 vectors, fixed seed, full random state (all
//!   registers, `moff`, `c`, `d`, all four lanes), a random byte, `done`, `t` (slot 0 and 15
//!   over-represented), `y`, `f`, `g` and `k`;
//! * **directed, per byte**: all 256 bytes x six `(done, t)` combinations (both values of `go`,
//!   slot 0, slot 15) x both mask states x three operand sets;
//! * **directed, per opcode**: all 256 bytes x all 12 x 12 pairs of edge values for the two
//!   source registers (0, 1, 2, 0x0F, 0x55, 0x7F, 0x80, 0x81, 0xAA, 0xF0, 0xFE, 0xFF).
//!
//! The test asserts that every `(byte, go, mask)` triple, 256 x 2 x 2 = 1024, was run.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_comb::equals_const;
use hnl_builder::{Limits, NetlistBuilder};
use ingotg1_isa::concrete::step_cases;
use ingotg1_isa::opcodes::{END_BYTE, LANES, MNOT_BYTE, MSET_BYTE};
use ingotg1_isa::state::{ArrayScalar, Clock, LaneScalar};
use ingotg1_netlist::{
    alu_op, decode, done_gate, lane, lane_id_const, lane_module, AluFault, LaneCfg, LaneCtl,
    LaneFault, LaneInputs, MaskFault,
};
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;
use std::time::Instant;

const W: usize = 8;
const CFG: LaneCfg = LaneCfg::G1;

// ---------------------------------------------------------------------------------------
// The netlist under test
// ---------------------------------------------------------------------------------------

fn lane_top(fault: Option<LaneFault>, as_module: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let ir = b.input("ir", 8);
    let done = b.input_bit("done");
    let t = b.input("t", 4);
    let x = b.input("x", W);
    let y = b.input("y", W);
    let f = b.input("f", W);
    let lane_id = b.input("lane_id", W);
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let start = equals_const(&mut b, &t, 0);
    let dload = equals_const(&mut b, &t, 15);
    let g = done_gate(&mut b, done, start, None);
    let dec = decode(&mut b, &ir, g.go);
    if as_module {
        assert!(fault.is_none(), "the module form has no fault hook");
        let name = lane_module(&mut b, &CFG);
        let one = |s| vec![s];
        let o = b.instance(
            "u_lane",
            &name,
            &[
                ("ir", &ir),
                ("rd", &dec.rd),
                ("h_unary", &one(dec.h_unary)),
                ("h_ldi", &one(dec.h_ldi)),
                ("h_rds", &one(dec.h_rds)),
                ("we", &one(dec.we)),
                ("out", &one(dec.out)),
                ("cmp", &one(dec.cmp)),
                ("mset", &one(dec.mset)),
                ("mnot", &one(dec.mnot)),
                ("nstart", &one(g.nstart)),
                ("go", &one(g.go)),
                ("dload", &one(dload)),
                ("x", &x),
                ("y", &y),
                ("f", &f),
                ("lane_id", &lane_id),
                ("clk", &one(clk)),
                ("rst", &one(rst)),
            ],
        );
        let m = b.out_sig(&o, "moff");
        b.output_sig("moff", m);
        let c = b.out_bus(&o, "c");
        b.output_bus("c", &c);
        let d = b.out_bus(&o, "d");
        b.output_bus("d", &d);
    } else {
        let inputs = LaneInputs {
            ir: ir.clone(),
            ctl: LaneCtl::from_decoded(&dec),
            gate: g,
            dload,
            x,
            y,
            f,
            lane_id,
            clk,
            rst,
        };
        let o = lane(&mut b, &CFG, &inputs, fault);
        b.output_sig("moff", o.moff);
        b.output_bus("c", &o.c);
        b.output_bus("d", &o.d);
    }
    b.finish().expect("build")
}

// ---------------------------------------------------------------------------------------
// Which flip-flop is which state bit
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Slot {
    R(usize, usize),
    Moff,
    C(usize),
    D(usize),
}

fn slot_of(flop: &str) -> Option<Slot> {
    // the flattened name is `<prefix>u_<net>_<bit>`; the net is what matters
    let tail = flop.rfind("u_").map_or(flop, |i| &flop[i + 2..]);
    let num = |s: &str| s.parse::<usize>().ok();
    if let Some(rest) = tail.strip_prefix('r') {
        let (k, j) = rest.split_once("_q_")?;
        return Some(Slot::R(num(k)?, num(j)?));
    }
    if let Some(j) = tail.strip_prefix("moff_") {
        return (num(j)? == 0).then_some(Slot::Moff);
    }
    if let Some(j) = tail.strip_prefix("c_q_") {
        return Some(Slot::C(num(j)?));
    }
    tail.strip_prefix("q_").and_then(num).map(Slot::D)
}

fn slot_value(s: &LaneScalar, slot: Slot) -> bool {
    match slot {
        Slot::R(k, j) => (s.r[k] >> j) & 1 == 1,
        Slot::Moff => s.moff,
        Slot::C(j) => (s.c >> j) & 1 == 1,
        Slot::D(j) => (s.d >> j) & 1 == 1,
    }
}

fn set_slot(s: &mut LaneScalar, slot: Slot) {
    match slot {
        Slot::R(k, j) => s.r[k] |= 1 << j,
        Slot::Moff => s.moff = true,
        Slot::C(j) => s.c |= 1 << j,
        Slot::D(j) => s.d |= 1 << j,
    }
}

// ---------------------------------------------------------------------------------------
// Vectors
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Vec1 {
    s: ArrayScalar,
    ck: Clock,
    /// which of the model's lanes this vector exercises
    k: usize,
}

struct Batch {
    v: Vec<Vec1>,
    /// the state the ISA model says lane `k` reaches
    want: Vec<LaneScalar>,
}

const EDGES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x0F, 0x55, 0x7F, 0x80, 0x81, 0xAA, 0xF0, 0xFE, 0xFF,
];

fn random_lane(rng: &mut Rng) -> LaneScalar {
    let mut l = LaneScalar::default();
    for r in l.r.iter_mut() {
        *r = if rng.below(4) == 0 {
            EDGES[rng.below(12) as usize]
        } else {
            rng.next() as u8
        };
    }
    // make register equality (CMPEQ) and ordering ties likely
    if rng.below(4) == 0 {
        let (i, j) = (rng.below(4) as usize, rng.below(4) as usize);
        l.r[j] = l.r[i];
    }
    l.moff = rng.below(3) == 0;
    l.c = (rng.next() & 63) as u8;
    l.d = (rng.next() & 63) as u8;
    l
}

fn random_vec(rng: &mut Rng) -> Vec1 {
    let byte = match rng.below(10) {
        0 => END_BYTE,
        1 => MSET_BYTE,
        2 => MNOT_BYTE,
        3 => 0x60 | (rng.next() as u8 & 0x1F),
        _ => rng.next() as u8,
    };
    let t = match rng.below(5) {
        0 => 0,
        1 => 15,
        _ => rng.below(16) as u8,
    };
    let mut s = ArrayScalar::default();
    for l in s.lanes.iter_mut() {
        *l = random_lane(rng);
    }
    s.done = rng.below(3) == 0;
    Vec1 {
        s,
        ck: Clock {
            byte,
            t,
            g: rng.below(64) as u8,
            y: rng.next() as u8,
            f: rng.next() as u8,
        },
        k: rng.below(LANES as u64) as usize,
    }
}

/// A vector with the lane's four registers set explicitly (other state random).
fn directed(rng: &mut Rng, byte: u8, done: bool, t: u8, moff: bool, regs: [u8; 4]) -> Vec1 {
    let mut v = random_vec(rng);
    v.ck.byte = byte;
    v.ck.t = t;
    v.s.done = done;
    v.s.lanes[v.k].r = regs;
    v.s.lanes[v.k].moff = moff;
    v
}

fn into_batches(vecs: Vec<Vec1>) -> Vec<Batch> {
    vecs.chunks(64)
        .map(|chunk| {
            let cases: Vec<(ArrayScalar, Clock)> = chunk.iter().map(|v| (v.s, v.ck)).collect();
            let after = step_cases(&cases).expect("model");
            let want = chunk
                .iter()
                .zip(&after)
                .map(|(v, a)| a.lanes[v.k])
                .collect();
            Batch {
                v: chunk.to_vec(),
                want,
            }
        })
        .collect()
}

const CTLS: [(bool, u8); 6] = [
    (false, 5),
    (true, 5),
    (true, 0),
    (false, 0),
    (false, 15),
    (true, 15),
];

struct Vectors {
    random: Vec<Batch>,
    directed: Vec<Batch>,
}

fn vectors() -> &'static Vectors {
    static V: OnceLock<Vectors> = OnceLock::new();
    V.get_or_init(|| {
        let mut rng = Rng::new(0x1D07_6104);
        let random: Vec<Vec1> = (0..1700 * 64).map(|_| random_vec(&mut rng)).collect();
        let mut dir: Vec<Vec1> = Vec::new();
        // per byte: both go values, slot 0, slot 15, both mask states, three operand sets
        for byte in 0..=255u8 {
            for &(done, t) in &CTLS {
                for moff in [false, true] {
                    for set in 0..3 {
                        let regs = match set {
                            0 => [rng.next() as u8; 4],
                            1 => [0x00, 0xFF, 0x80, 0x7F],
                            _ => [
                                rng.next() as u8,
                                rng.next() as u8,
                                rng.next() as u8,
                                rng.next() as u8,
                            ],
                        };
                        dir.push(directed(&mut rng, byte, done, t, moff, regs));
                    }
                }
            }
        }
        // per opcode: every pair of edge values in the registers the byte reads
        for byte in 0..=255u8 {
            for &a in &EDGES {
                for &b in &EDGES {
                    let mut v = directed(&mut rng, byte, false, 5, false, [a, b, a, b]);
                    // registers named by the byte: rd (bits 3:2, or 5:4 for LDI) gets a, rs gets b
                    let rd = if byte & 0xC0 == 0x80 {
                        (byte >> 4) & 3
                    } else {
                        (byte >> 2) & 3
                    };
                    let rs = byte & 3;
                    let mut r = [rng.next() as u8; 4];
                    r[usize::from(rd)] = a;
                    r[usize::from(rs)] = b;
                    v.s.lanes[v.k].r = r;
                    dir.push(v);
                }
            }
        }
        Vectors {
            random: into_batches(random),
            directed: into_batches(dir),
        }
    })
}

// ---------------------------------------------------------------------------------------
// The check
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Mismatch {
    field: &'static str,
    byte: u8,
    t: u8,
}

#[derive(Default)]
struct Report {
    vectors: usize,
    mismatches: Vec<Mismatch>,
}

fn words(f: impl Fn(usize) -> u64, bits: usize, n: usize) -> Vec<u64> {
    (0..bits)
        .map(|j| (0..n).fold(0u64, |acc, l| acc | (((f(l) >> j) & 1) << l)))
        .collect()
}

/// One simulator input port: name, width, and its value in simulator lane `l`.
type PortFn<'a> = (&'a str, usize, Box<dyn Fn(usize) -> u64 + 'a>);

/// Run every batch through `nl`. With `stop_at_first`, the first difference is an
/// `Err("mismatch: ...")`; otherwise all differences are collected.
fn run(nl: &Netlist, sets: &[&[Batch]], stop_at_first: bool) -> Result<Report, String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let slots: Vec<Slot> = sim
        .flop_names()
        .iter()
        .map(|n| slot_of(n).ok_or_else(|| format!("unmapped flop {n}")))
        .collect::<Result<_, _>>()?;
    let distinct: HashSet<Slot> = slots.iter().copied().collect();
    if slots.len() != 4 * W + 1 + 6 + 6 || distinct.len() != slots.len() {
        return Err(format!(
            "flop mapping is not a bijection onto the 45 state bits: {} flops, {} distinct",
            slots.len(),
            distinct.len()
        ));
    }
    let mut report = Report::default();
    for batch in sets.iter().flat_map(|s| s.iter()) {
        let n = batch.v.len();
        let lane_of = |l: usize| &batch.v[l].s.lanes[batch.v[l].k];
        let ports: [PortFn; 8] = [
            ("ir", 8, Box::new(|l| u64::from(batch.v[l].ck.byte))),
            ("done", 1, Box::new(|l| u64::from(batch.v[l].s.done))),
            ("t", 4, Box::new(|l| u64::from(batch.v[l].ck.t))),
            (
                "x",
                W,
                Box::new(|l| (4 * u64::from(batch.v[l].ck.g) + batch.v[l].k as u64) & 0xFF),
            ),
            ("y", W, Box::new(|l| u64::from(batch.v[l].ck.y))),
            ("f", W, Box::new(|l| u64::from(batch.v[l].ck.f))),
            ("lane_id", W, Box::new(|l| batch.v[l].k as u64)),
            ("rst", 1, Box::new(|_| 0)),
        ];
        for (name, bits, f) in &ports {
            sim.set_input_lanes(name, &words(f, *bits, n))
                .map_err(|e| format!("set {name}: {e:?}"))?;
        }
        let state: Vec<u64> = slots
            .iter()
            .map(|&s| {
                (0..n).fold(0u64, |acc, l| {
                    acc | (u64::from(slot_value(lane_of(l), s)) << l)
                })
            })
            .collect();
        sim.load_state(&state).map_err(|e| format!("load: {e:?}"))?;
        sim.tick("clk").map_err(|e| format!("tick: {e:?}"))?;
        let after = sim.state();
        for l in 0..n {
            let mut got = LaneScalar::default();
            for (&s, w) in slots.iter().zip(&after) {
                if (w >> l) & 1 == 1 {
                    set_slot(&mut got, s);
                }
            }
            let want = &batch.want[l];
            let v = &batch.v[l];
            report.vectors += 1;
            let mut diffs: BTreeSet<&'static str> = BTreeSet::new();
            for (k, name) in ["r0", "r1", "r2", "r3"].iter().enumerate() {
                if got.r[k] != want.r[k] {
                    diffs.insert(name);
                }
            }
            if got.moff != want.moff {
                diffs.insert("moff");
            }
            if got.c != want.c {
                diffs.insert("c");
            }
            if got.d != want.d {
                diffs.insert("d");
            }
            for field in diffs {
                let m = Mismatch {
                    field,
                    byte: v.ck.byte,
                    t: v.ck.t,
                };
                if stop_at_first {
                    return Err(format!(
                        "mismatch: field {field} byte {:#04x} t {} done {} k {}",
                        m.byte, m.t, v.s.done, v.k
                    ));
                }
                report.mismatches.push(m);
            }
        }
    }
    Ok(report)
}

fn run_all(nl: &Netlist, stop: bool) -> Result<Report, String> {
    let v = vectors();
    run(nl, &[&v.directed, &v.random], stop)
}

fn check_ok(nl: &Netlist) -> Result<usize, String> {
    run_all(nl, true).map(|r| r.vectors)
}

fn fields(r: &Report) -> BTreeSet<&'static str> {
    r.mismatches.iter().map(|m| m.field).collect()
}

fn bytes(r: &Report) -> BTreeSet<u8> {
    r.mismatches.iter().map(|m| m.byte).collect()
}

// ---------------------------------------------------------------------------------------
// P3
// ---------------------------------------------------------------------------------------

#[test]
fn the_vector_set_covers_the_stated_space() {
    let v = vectors();
    let random: usize = v.random.iter().map(|b| b.v.len()).sum();
    let directed: usize = v.directed.iter().map(|b| b.v.len()).sum();
    assert_eq!(random, 108_800);
    assert!(random >= 100_000);
    assert_eq!(directed, 256 * 6 * 2 * 3 + 256 * 144);
    // every (byte, go, mask) was run: 256 x 2 x 2
    let mut seen: HashSet<(u8, bool, bool)> = HashSet::new();
    for b in v.directed.iter().chain(&v.random) {
        for x in &b.v {
            let go = !(x.s.done && x.ck.t != 0);
            seen.insert((x.ck.byte, go, x.s.lanes[x.k].moff));
        }
    }
    assert_eq!(seen.len(), 256 * 2 * 2, "every byte x go x mask state");
    // and the directed set alone already has them all, so the claim does not rest on luck
    let mut seen_d: HashSet<(u8, bool, bool)> = HashSet::new();
    for b in &v.directed {
        for x in &b.v {
            let go = !(x.s.done && x.ck.t != 0);
            seen_d.insert((x.ck.byte, go, x.s.lanes[x.k].moff));
        }
    }
    assert_eq!(seen_d.len(), 1024);
    // all four model lanes, slot 0 and 15 and both done values were exercised
    let ks: HashSet<usize> = v
        .random
        .iter()
        .flat_map(|b| b.v.iter().map(|x| x.k))
        .collect();
    assert_eq!(ks.len(), 4);
}

#[test]
fn p3_the_lane_equals_the_isa_lane_step_inline() {
    let nl = lane_top(None, false);
    assert_valid(&nl);
    let started = Instant::now();
    let r = run_all(&nl, false).expect("run");
    eprintln!(
        "P3 lane step: {} vectors in {:?}",
        r.vectors,
        started.elapsed()
    );
    assert!(
        r.mismatches.is_empty(),
        "first mismatches: {:?}",
        &r.mismatches[..r.mismatches.len().min(5)]
    );
    assert_eq!(r.vectors, 108_800 + 256 * 6 * 2 * 3 + 256 * 144);
}

#[test]
fn p3_the_module_form_equals_the_isa_lane_step() {
    let nl = lane_top(None, true);
    assert_valid(&nl);
    let r = run_all(&nl, false).expect("run");
    assert!(
        r.mismatches.is_empty(),
        "{:?}",
        &r.mismatches[..r.mismatches.len().min(5)]
    );
    assert_eq!(r.vectors, 108_800 + 256 * 6 * 2 * 3 + 256 * 144);
}

#[test]
fn the_lane_number_is_a_free_input_and_a_constant_helper_ties_it() {
    // free input: the module has a `lane_id` port and the harness above drove it per vector.
    // helper: with lane_id tied to k, `RDS r0,LANE` (0xD3) writes k, for k in 0..4.
    for k in 0..4usize {
        let mut b = NetlistBuilder::new("top");
        let ir = b.input("ir", 8);
        let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
        let x = b.input("x", W);
        let y = b.input("y", W);
        let f = b.input("f", W);
        let start = b.input_bit("start");
        let dload = b.input_bit("dload");
        let done = b.input_bit("done");
        let g = done_gate(&mut b, done, start, None);
        let dec = decode(&mut b, &ir, g.go);
        let lid = lane_id_const(&mut b, &CFG, k);
        let o = lane(
            &mut b,
            &CFG,
            &LaneInputs {
                ir: ir.clone(),
                ctl: LaneCtl::from_decoded(&dec),
                gate: g,
                dload,
                x,
                y,
                f,
                lane_id: lid,
                clk,
                rst,
            },
            None,
        );
        b.output_bus("c", &o.c);
        let nl = b.finish().expect("build");
        let mut sim = HnlSimulator64::new(&nl).unwrap();
        // RDS r0,LANE then OUT r0 (0xE0): c = k
        for byte in [0xD3u64, 0xE0] {
            sim.set_input("ir", byte).unwrap();
            sim.set_input("start", 1).unwrap();
            sim.tick("clk").unwrap();
        }
        assert_eq!(sim.read_lane("c", 0).unwrap(), k as u64, "lane {k}");
    }
    let mut b = NetlistBuilder::new("t");
    assert!(lane_id_const(&mut b, &CFG, 4).is_empty());
    assert!(b.finish().is_err(), "lane 4 of 4 is out of range");
}

// ---------------------------------------------------------------------------------------
// Sabotage controls: each must fail, for the stated reason
// ---------------------------------------------------------------------------------------

fn sabotaged(f: LaneFault) -> Report {
    let nl = lane_top(Some(f), false);
    assert_valid(&nl);
    let r = run_all(&nl, false).expect("run");
    assert!(!r.mismatches.is_empty(), "{f:?} must be caught");
    r
}

fn subset(of: &BTreeSet<u8>, allowed: impl Fn(u8) -> bool, what: &str) {
    let bad: Vec<_> = of.iter().filter(|&&b| !allowed(b)).collect();
    assert!(bad.is_empty(), "{what}: unexpected bytes {bad:02x?}");
}

#[test]
fn sabotage_out_wired_to_the_wrong_register_field() {
    // spec P3's control: OUT reads rd (bits 3:2) instead of rs (bits 1:0)
    let r = sabotaged(LaneFault::OutReadsRd);
    // the colour register and (through its D input) the display register are wrong; no
    // register and not the mask
    assert_eq!(fields(&r), BTreeSet::from(["c", "d"]));
    // and only on OUT bytes 0xE0..=0xE3 (0xE0 has rd = rs = 0, so it cannot differ)
    subset(&bytes(&r), |b| (0xE1..=0xE3).contains(&b), "OutReadsRd");
    assert!(r.mismatches.iter().any(|m| m.field == "c"));
    // d differs only at slot 15
    assert!(r
        .mismatches
        .iter()
        .filter(|m| m.field == "d")
        .all(|m| m.t == 15));
}

#[test]
fn sabotage_display_loads_the_old_colour() {
    let r = sabotaged(LaneFault::DisplayLoadsOldC);
    assert_eq!(fields(&r), BTreeSet::from(["d"]));
    assert!(
        r.mismatches.iter().all(|m| m.t == 15),
        "only the slot-15 load differs"
    );
    subset(
        &bytes(&r),
        |b| (0xE0..=0xE3).contains(&b),
        "DisplayLoadsOldC",
    );
}

#[test]
fn sabotage_rds_swaps_x_and_y() {
    let r = sabotaged(LaneFault::RdsSwapsXy);
    assert_eq!(fields(&r), BTreeSet::from(["r0", "r1", "r2", "r3"]));
    // RDS rd,X (sel 0) and RDS rd,Y (sel 1): 0xD0 | dd << 2 | {0, 1}
    subset(&bytes(&r), |b| b & 0xF0 == 0xD0 && b & 3 < 2, "RdsSwapsXy");
}

#[test]
fn sabotage_inverted_compare_kind() {
    let r = sabotaged(LaneFault::CondInverted);
    assert_eq!(fields(&r), BTreeSet::from(["moff"]));
    subset(&bytes(&r), |b| (0x60..=0x7F).contains(&b), "CondInverted");
}

#[test]
fn sabotage_alu_faults_through_the_lane() {
    let r = sabotaged(LaneFault::Alu(AluFault::AddCarryIn));
    assert_eq!(fields(&r), BTreeSet::from(["r0", "r1", "r2", "r3"]));
    subset(&bytes(&r), |b| (0x10..=0x1F).contains(&b), "AddCarryIn");

    let r = sabotaged(LaneFault::Alu(AluFault::SwapShifts));
    assert_eq!(fields(&r), BTreeSet::from(["r0", "r1", "r2", "r3"]));
    subset(
        &bytes(&r),
        |b| b & 0xF3 == 0xC0 || b & 0xF3 == 0xC1,
        "SwapShifts",
    );

    let r = sabotaged(LaneFault::Alu(AluFault::SignedLt));
    assert_eq!(fields(&r), BTreeSet::from(["moff"]));
    subset(&bytes(&r), |b| (0x70..=0x7F).contains(&b), "SignedLt");
}

#[test]
fn sabotage_mask_faults_through_the_lane() {
    // the faults the lane's own mask logic can show
    let r = sabotaged(LaneFault::Mask(MaskFault::ReplaceNotAnd));
    assert_eq!(fields(&r), BTreeSet::from(["moff"]));
    subset(&bytes(&r), |b| (0x60..=0x7F).contains(&b), "ReplaceNotAnd");

    let r = sabotaged(LaneFault::Mask(MaskFault::MnotReadsRawM));
    assert_eq!(fields(&r), BTreeSet::from(["moff"]));
    subset(&bytes(&r), |b| b == MNOT_BYTE, "MnotReadsRawM");

    let r = sabotaged(LaneFault::Mask(MaskFault::ForcingMissing));
    assert!(fields(&r).contains("moff"));

    let r = sabotaged(LaneFault::Mask(MaskFault::WriteIgnoresMask));
    // a masked-off lane still writes registers or the colour
    assert!(fields(&r).iter().any(|f| f.starts_with('r') || *f == "c"));
    assert!(!fields(&r).contains("moff"));
}

#[test]
fn two_mask_faults_are_equivalent_inside_the_composition() {
    // `MaskIgnoresFreeze` and `WriteIgnoresFreeze` are observable on the standalone unit
    // (tests/test_mask.rs) but not here: the decoder already gates `we`, `out`, `cmp`, `mset`
    // and `mnot` by `go`, so the second `go` in the mask unit is redundant. The check passes
    // on both, which is the documented equivalence, not a hole.
    for f in [MaskFault::MaskIgnoresFreeze, MaskFault::WriteIgnoresFreeze] {
        let nl = lane_top(Some(LaneFault::Mask(f)), false);
        assert_eq!(
            check_ok(&nl),
            Ok(108_800 + 256 * 6 * 2 * 3 + 256 * 144),
            "{f:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// Mutation sweep over every cell of the harness (decoder, done gate, lane)
// ---------------------------------------------------------------------------------------

#[test]
fn single_cell_mutation_sweep_over_the_lane_and_its_front() {
    let nl = lane_top(None, false);
    let dead = dead_cells(&nl);
    let started = Instant::now();
    let (total, alive) = survivors(&nl, &check_ok);
    eprintln!(
        "lane mutants: {total} total, {} killed, {} survivors, {} dead cells, {:?}",
        total - alive.len(),
        alive.len(),
        dead.len(),
        started.elapsed()
    );
    assert!(total >= 250, "{total}");
    // A survivor must be a *dead* cell: one whose output reaches no output port and no
    // flip-flop of this harness. In the harness these are the decoder lines the lane does not
    // consume (`h_mov .. h_xor`, `end`: the lane builds its op from raw instruction bits, and
    // `end` belongs to the shared `done` logic of ig1_front). The decoder's own cells are
    // swept in tests/test_decoder.rs against every line.
    let live_survivors: Vec<&String> = alive
        .iter()
        .filter(|d| !dead.contains(d.split(':').next().unwrap_or("")))
        .collect();
    assert!(
        live_survivors.is_empty(),
        "live survivors: {live_survivors:?}"
    );
    assert!(
        !alive.is_empty() || dead.is_empty(),
        "dead cells must be the survivors"
    );
}

// ---------------------------------------------------------------------------------------
// Cell and flip-flop counts
// ---------------------------------------------------------------------------------------

/// The lane alone: every lane input is a top-level port, so no decoder or strobe logic is
/// counted.
fn lane_alone(as_module: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let one = |b: &mut NetlistBuilder, n: &str| b.input_bit(n);
    let ir = b.input("ir", 8);
    let rd = b.input("rd", 2);
    let (h_unary, h_ldi, h_rds) = (
        one(&mut b, "h_unary"),
        one(&mut b, "h_ldi"),
        one(&mut b, "h_rds"),
    );
    let (we, out, cmp) = (one(&mut b, "we"), one(&mut b, "out"), one(&mut b, "cmp"));
    let (mset, mnot) = (one(&mut b, "mset"), one(&mut b, "mnot"));
    let (nstart, go, dload) = (
        one(&mut b, "nstart"),
        one(&mut b, "go"),
        one(&mut b, "dload"),
    );
    let x = b.input("x", W);
    let y = b.input("y", W);
    let f = b.input("f", W);
    let lane_id = b.input("lane_id", W);
    let (clk, rst) = (one(&mut b, "clk"), one(&mut b, "rst"));
    let (moff, c, d) = if as_module {
        let name = lane_module(&mut b, &CFG);
        let s = |x: ingotg1_netlist::LaneOut| x;
        let _ = s;
        let v = |x| vec![x];
        let o = b.instance(
            "u_lane",
            &name,
            &[
                ("ir", &ir),
                ("rd", &rd),
                ("h_unary", &v(h_unary)),
                ("h_ldi", &v(h_ldi)),
                ("h_rds", &v(h_rds)),
                ("we", &v(we)),
                ("out", &v(out)),
                ("cmp", &v(cmp)),
                ("mset", &v(mset)),
                ("mnot", &v(mnot)),
                ("nstart", &v(nstart)),
                ("go", &v(go)),
                ("dload", &v(dload)),
                ("x", &x),
                ("y", &y),
                ("f", &f),
                ("lane_id", &lane_id),
                ("clk", &v(clk)),
                ("rst", &v(rst)),
            ],
        );
        (
            b.out_sig(&o, "moff"),
            b.out_bus(&o, "c"),
            b.out_bus(&o, "d"),
        )
    } else {
        let o = lane(
            &mut b,
            &CFG,
            &LaneInputs {
                ir: ir.clone(),
                ctl: LaneCtl {
                    rd,
                    h_unary,
                    h_ldi,
                    h_rds,
                    we,
                    out,
                    cmp,
                    mset,
                    mnot,
                },
                gate: ingotg1_netlist::DoneGate {
                    nstart,
                    done_eff: go,
                    go,
                },
                dload,
                x,
                y,
                f,
                lane_id,
                clk,
                rst,
            },
            None,
        );
        (o.moff, o.c, o.d)
    };
    b.output_sig("moff", moff);
    b.output_bus("c", &c);
    b.output_bus("d", &d);
    b.finish().expect("build")
}

#[test]
fn cell_and_flop_counts_are_locked() {
    let nl = lane_alone(false);
    assert_valid(&nl);
    let flat = nl.flatten().unwrap().stats();
    eprintln!(
        "ig1_lane W=8: {} cells {:?}",
        flat.total_cells, flat.cell_counts
    );
    assert_eq!(flat.total_cells, LANE_CELLS, "ig1_lane cells at W = 8");
    assert_eq!(count_kind(&nl, "DFF_R"), 45, "32 registers + moff + c + d");
    assert_eq!(count_kind(&nl, "BUF"), 1, "only the write-enable feedback");
    // the module instance flattens to exactly the same cells
    let m = lane_alone(true);
    assert_valid(&m);
    assert_eq!(count_kind(&m, "DFF_R"), 45);
    eprintln!("ig1_lane as module: {} cells", cell_count(&m));
    assert_eq!(cell_count(&m), LANE_CELLS);
}

/// Locked count (see the README table): the inline lane and the module instance are the same.
/// 363 = 45 flip-flops + 318 gates, one of them the write-enable `BUF`.
const LANE_CELLS: usize = 363;

// ---------------------------------------------------------------------------------------
// Hostile use
// ---------------------------------------------------------------------------------------

#[test]
fn bad_parameters_are_build_errors_not_panics() {
    for cfg in [
        LaneCfg { lanes: 4, width: 7 },
        LaneCfg { lanes: 4, width: 2 },
        LaneCfg { lanes: 0, width: 8 },
        LaneCfg { lanes: 5, width: 8 },
    ] {
        let mut b = NetlistBuilder::new("t");
        let ir = b.input("ir", 8);
        let rd = b.input("rd", 2);
        let s: Vec<_> = (0..9).map(|k| b.input_bit(&format!("s{k}"))).collect();
        let bus = |b: &mut NetlistBuilder, n: &str| b.input(n, cfg.width.max(1));
        let (x, y, f, lid) = (
            bus(&mut b, "x"),
            bus(&mut b, "y"),
            bus(&mut b, "f"),
            bus(&mut b, "l"),
        );
        let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
        let o = lane(
            &mut b,
            &cfg,
            &LaneInputs {
                ir,
                ctl: LaneCtl {
                    rd,
                    h_unary: s[0],
                    h_ldi: s[1],
                    h_rds: s[2],
                    we: s[3],
                    out: s[4],
                    cmp: s[5],
                    mset: s[6],
                    mnot: s[7],
                },
                gate: ingotg1_netlist::DoneGate {
                    nstart: s[8],
                    done_eff: s[8],
                    go: s[8],
                },
                dload: s[8],
                x,
                y,
                f,
                lane_id: lid,
                clk,
                rst,
            },
            None,
        );
        assert!(o.d.is_empty(), "{cfg:?}");
        assert!(b.finish().is_err(), "{cfg:?}");
    }
}

#[test]
fn wrong_input_widths_and_tiny_budgets_are_errors_not_panics() {
    // a 7-bit ir, and a range of cell budgets
    for max_cells in [0usize, 10, 100, 300] {
        let limits = Limits {
            max_cells,
            ..Limits::default()
        };
        let mut b = NetlistBuilder::with_limits("t", limits);
        let ir = b.input("ir", 8);
        let rd = b.input("rd", 2);
        let s: Vec<_> = (0..9).map(|k| b.input_bit(&format!("s{k}"))).collect();
        let (x, y, f, lid) = (
            b.input("x", W),
            b.input("y", W),
            b.input("f", W),
            b.input("l", W),
        );
        let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
        let _ = lane(
            &mut b,
            &CFG,
            &LaneInputs {
                ir,
                ctl: LaneCtl {
                    rd,
                    h_unary: s[0],
                    h_ldi: s[1],
                    h_rds: s[2],
                    we: s[3],
                    out: s[4],
                    cmp: s[5],
                    mset: s[6],
                    mnot: s[7],
                },
                gate: ingotg1_netlist::DoneGate {
                    nstart: s[8],
                    done_eff: s[8],
                    go: s[8],
                },
                dload: s[8],
                x,
                y,
                f,
                lane_id: lid,
                clk,
                rst,
            },
            None,
        );
        assert!(b.finish().is_err(), "budget {max_cells}");
    }
    let mut b = NetlistBuilder::new("t");
    let ir = b.input("ir", 7);
    let rd = b.input("rd", 2);
    let s: Vec<_> = (0..9).map(|k| b.input_bit(&format!("s{k}"))).collect();
    let (x, y, f, lid) = (
        b.input("x", W),
        b.input("y", W),
        b.input("f", W),
        b.input("l", W),
    );
    let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
    let o = lane(
        &mut b,
        &CFG,
        &LaneInputs {
            ir,
            ctl: LaneCtl {
                rd,
                h_unary: s[0],
                h_ldi: s[1],
                h_rds: s[2],
                we: s[3],
                out: s[4],
                cmp: s[5],
                mset: s[6],
                mnot: s[7],
            },
            gate: ingotg1_netlist::DoneGate {
                nstart: s[8],
                done_eff: s[8],
                go: s[8],
            },
            dload: s[8],
            x,
            y,
            f,
            lane_id: lid,
            clk,
            rst,
        },
        None,
    );
    assert!(o.c.is_empty());
    assert!(b.finish().is_err());
}

#[test]
fn the_alu_op_codes_are_what_the_lane_builds() {
    // documentation guard: the lane derives `op` from the byte; these are the codes it relies on
    assert_eq!(alu_op::CMPLT & 1, 1);
    assert_eq!(alu_op::CMPEQ & 1, 0);
    assert_eq!(alu_op::SHL >> 3, 1);
}
