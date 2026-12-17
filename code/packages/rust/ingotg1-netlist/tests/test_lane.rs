//! G1-04, obligation **P3** (as far as a simulation can go): the `ig1_lane` netlist equals the
//! ISA model's `lane_step` on **every** step it is shown, and its sabotaged twins do not.
//! The evidence word for this file is **tested**: it is simulation, not a SAT miter.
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
//! onto the state bits, so a wrong mapping cannot pass quietly.
//!
//! ## The expectation, and what is driven independently
//!
//! The expectation is `ingotg1_isa::lane_step` itself, called on `hw_proof::Concrete` (64
//! cases per call) with **every input drawn independently**: `x` and `lane_id` are two
//! independent random bytes (not `4g + k` and `k`), so `lane_id` is exercised as the free input
//! it is. (An earlier version went through `array_step`, which ties `lane = k` and `x = 4g + k`,
//! and could not have noticed a lane that ignored its `lane_id` port.)
//!
//! At `W` other than 8 the ISA model does not apply (it is 8-bit only), so the expectation is
//! `plain_next`, a plain scalar restatement of spec sections 2.3 and 2.4 at width `W`, written
//! here from `ingotg1_isa::decode`. At `W = 8` the two are also compared with each other.
//!
//! ## What is run at W = 8
//!
//! * **random**: 1,700 calls x 64 = 108,800 vectors, fixed seed, full random state (all
//!   registers, `moff`, `c`, `d`), a random byte, `done`, `t` (slot 0 and 15 over-represented),
//!   and independent random `x`, `y`, `f`, `lane_id`;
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
use hnl_builder::{Limits, NetlistBuilder, Sig};
use hw_proof::Concrete;
use ingotg1_isa::concrete::{lanes_of, values_of};
use ingotg1_isa::lane_step;
use ingotg1_isa::opcodes::{
    decode as isa_decode, Instr, Op1, Op2, Sel, END_BYTE, MNOT_BYTE, MSET_BYTE,
};
use ingotg1_isa::state::{LaneInputs as IsaInputs, LaneScalar, LaneState};
use ingotg1_netlist::{
    alu_op, decode, done_gate, lane, lane_id_const, lane_module, lane_module_name, AluFault,
    LaneCfg, LaneCtl, LaneFault, LaneInputs, MaskFault,
};
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;
use std::time::Instant;

const W: usize = 8;

fn cfg_of(w: usize) -> LaneCfg {
    LaneCfg { lanes: 4, width: w }
}

/// State bits of a lane at width `w`: `4w` registers, `moff`, and `c` and `d` of
/// `min(6, w)` bits each.
fn state_bits(w: usize) -> usize {
    4 * w + 1 + 2 * w.min(6)
}

// ---------------------------------------------------------------------------------------
// The netlist under test
// ---------------------------------------------------------------------------------------

/// The decoder lines the lane does not consume (`h_mov .. h_xor`, `end`), for the dead-cone
/// analysis of the mutation sweep.
const UNUSED_LINES: [&str; 7] = [
    "u_h_mov", "u_h_add", "u_h_sub", "u_h_and", "u_h_or", "u_h_xor", "u_end",
];

fn build_top(
    w: usize,
    fault: Option<LaneFault>,
    as_module: bool,
    op_tap: bool,
    extra: bool,
) -> Netlist {
    let cfg = cfg_of(w);
    let mut b = NetlistBuilder::new("top");
    let ir = b.input("ir", 8);
    let done = b.input_bit("done");
    let t = b.input("t", 4);
    let x = b.input("x", w);
    let y = b.input("y", w);
    let f = b.input("f", w);
    let lane_id = b.input("lane_id", w);
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let start = equals_const(&mut b, &t, 0);
    let dload = equals_const(&mut b, &t, 15);
    let g = done_gate(&mut b, done, start, None);
    let dec = decode(&mut b, &ir, g.go);
    if as_module {
        assert!(fault.is_none(), "the module form has no fault hook");
        let name = lane_module(&mut b, &cfg);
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
        let o = lane(&mut b, &cfg, &inputs, fault);
        b.output_sig("moff", o.moff);
        b.output_bus("c", &o.c);
        b.output_bus("d", &o.d);
        if op_tap {
            b.output_bus("op", &o.op);
        }
    }
    if extra {
        let lines: [Sig; 7] = [
            dec.h_mov, dec.h_add, dec.h_sub, dec.h_and, dec.h_or, dec.h_xor, dec.end,
        ];
        for (name, s) in UNUSED_LINES.iter().zip(lines) {
            b.output_sig(name, s);
        }
    }
    b.finish().expect("build")
}

fn lane_top(w: usize, fault: Option<LaneFault>, as_module: bool) -> Netlist {
    build_top(w, fault, as_module, false, false)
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

/// The slot of every flop of `sim`, asserted to be a bijection onto the state bits of `w`.
fn slots_of(sim: &HnlSimulator64, w: usize) -> Result<Vec<Slot>, String> {
    let slots: Vec<Slot> = sim
        .flop_names()
        .iter()
        .map(|n| slot_of(n).ok_or_else(|| format!("unmapped flop {n}")))
        .collect::<Result<_, _>>()?;
    let distinct: HashSet<Slot> = slots.iter().copied().collect();
    if slots.len() != state_bits(w) || distinct.len() != slots.len() {
        return Err(format!(
            "flop mapping is not a bijection onto the {} state bits: {} flops, {} distinct",
            state_bits(w),
            slots.len(),
            distinct.len()
        ));
    }
    Ok(slots)
}

// ---------------------------------------------------------------------------------------
// The expectation: the ISA model at W = 8, a plain restatement at any W
// ---------------------------------------------------------------------------------------

/// One step's worth of inputs and state. Every input is independent.
#[derive(Clone, Copy, Debug)]
struct Vec1 {
    s: LaneScalar,
    done: bool,
    byte: u8,
    t: u8,
    x: u8,
    y: u8,
    f: u8,
    lane: u8,
}

/// `ingotg1_isa::lane_step` on `Concrete`, 64 cases per call, every input independent.
fn isa_next(vs: &[Vec1]) -> Vec<LaneScalar> {
    let col = |width: usize, f: &dyn Fn(&Vec1) -> u64| {
        let v: Vec<u64> = vs.iter().map(f).collect();
        lanes_of(width, &v).expect("lanes")
    };
    let st = LaneState {
        r: std::array::from_fn(|i| col(8, &|v| u64::from(v.s.r[i]))),
        moff: col(1, &|v| u64::from(v.s.moff)),
        c: col(6, &|v| u64::from(v.s.c)),
        d: col(6, &|v| u64::from(v.s.d)),
    };
    let inp = IsaInputs {
        byte: col(8, &|v| u64::from(v.byte)),
        t: col(4, &|v| u64::from(v.t)),
        x: col(8, &|v| u64::from(v.x)),
        y: col(8, &|v| u64::from(v.y)),
        f: col(8, &|v| u64::from(v.f)),
        lane: col(8, &|v| u64::from(v.lane)),
    };
    let done = col(1, &|v| u64::from(v.done));
    let mut d = Concrete::new();
    let next = lane_step(&mut d, &st, &done, &inp).expect("model");
    let n = vs.len();
    let get = |l: &Vec<u64>| values_of(l, n).expect("values");
    let r: Vec<Vec<u64>> = next.r.iter().map(&get).collect();
    let (moff, c, dd) = (get(&next.moff), get(&next.c), get(&next.d));
    (0..n)
        .map(|i| LaneScalar {
            r: std::array::from_fn(|k| r[k][i] as u8),
            moff: moff[i] != 0,
            c: c[i] as u8,
            d: dd[i] as u8,
        })
        .collect()
}

/// Spec sections 2.3 and 2.4 at width `w`, as plain integer code, from `ingotg1_isa::decode`.
/// The colour register is `min(6, w)` bits wide and `SWP` swaps the two halves.
fn plain_next(w: usize, v: &Vec1) -> LaneScalar {
    let m: u16 = (1 << w) - 1;
    let cm: u16 = (1 << w.min(6)) - 1;
    let mut n = v.s;
    let go = !(v.done && v.t != 0);
    let m_eff = v.t == 0 || !v.s.moff;
    let live = go && m_eff;
    let reg = |i: u8| u16::from(v.s.r[usize::from(i)]);
    let mut m_new = m_eff;
    match isa_decode(v.byte) {
        Instr::Two { op, rd, rs } => {
            let (a, b) = (reg(rd), reg(rs));
            let val = match op {
                Op2::Mov => Some(b),
                Op2::Add => Some((a + b) & m),
                Op2::Sub => Some(a.wrapping_sub(b) & m),
                Op2::And => Some(a & b),
                Op2::Or => Some(a | b),
                Op2::Xor => Some(a ^ b),
                Op2::CmpEq => {
                    m_new = m_eff && a == b;
                    None
                }
                Op2::CmpLt => {
                    m_new = m_eff && a < b;
                    None
                }
            };
            if let (Some(val), true) = (val, live) {
                n.r[usize::from(rd)] = val as u8;
            }
        }
        Instr::Ldi { rd, imm } => {
            if live {
                n.r[usize::from(rd)] = (u16::from(imm) & m) as u8;
            }
        }
        Instr::One { op, rd } => {
            let a = reg(rd);
            let h = w / 2;
            let val = match op {
                Op1::Shl => (a << 1) & m,
                Op1::Shr => a >> 1,
                Op1::Not => !a & m,
                Op1::Swp => ((a << h) | (a >> h)) & m,
            };
            if live {
                n.r[usize::from(rd)] = val as u8;
            }
        }
        Instr::Rds { rd, sel } => {
            let val = match sel {
                Sel::X => v.x,
                Sel::Y => v.y,
                Sel::F => v.f,
                Sel::Lane => v.lane,
            };
            if live {
                n.r[usize::from(rd)] = (u16::from(val) & m) as u8;
            }
        }
        Instr::Out { rs } => {
            if live {
                n.c = (reg(rs) & cm) as u8;
            }
        }
        Instr::Mset => m_new = true,
        Instr::Mnot => m_new = !m_eff,
        Instr::End | Instr::Nop(_) => {}
    }
    n.moff = if go { !m_new } else { v.s.moff };
    if v.t == 15 {
        n.d = n.c; // d loads the D input of c
    }
    n
}

/// The expected next lane state of each vector at width `w`.
fn expect(w: usize, vs: &[Vec1]) -> Vec<LaneScalar> {
    if w == 8 {
        isa_next(vs)
    } else {
        vs.iter().map(|v| plain_next(w, v)).collect()
    }
}

// ---------------------------------------------------------------------------------------
// Vectors
// ---------------------------------------------------------------------------------------

struct Batch {
    v: Vec<Vec1>,
    /// the state the model says the lane reaches
    want: Vec<LaneScalar>,
}

const EDGES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x0F, 0x55, 0x7F, 0x80, 0x81, 0xAA, 0xF0, 0xFE, 0xFF,
];

fn random_lane(rng: &mut Rng, w: usize) -> LaneScalar {
    let m = ((1u16 << w) - 1) as u8;
    let mut l = LaneScalar::default();
    for r in l.r.iter_mut() {
        *r = if rng.below(4) == 0 {
            EDGES[rng.below(12) as usize]
        } else {
            rng.next() as u8
        } & m;
    }
    // make register equality (CMPEQ) and ordering ties likely
    if rng.below(4) == 0 {
        let (i, j) = (rng.below(4) as usize, rng.below(4) as usize);
        l.r[j] = l.r[i];
    }
    let cm = ((1u16 << w.min(6)) - 1) as u8;
    l.moff = rng.below(3) == 0;
    l.c = (rng.next() as u8) & cm;
    l.d = (rng.next() as u8) & cm;
    l
}

fn random_vec(rng: &mut Rng, w: usize) -> Vec1 {
    let m = ((1u16 << w) - 1) as u8;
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
    Vec1 {
        s: random_lane(rng, w),
        done: rng.below(3) == 0,
        byte,
        t,
        // x and lane_id are independent: lane_id is a free input
        x: rng.next() as u8 & m,
        y: rng.next() as u8 & m,
        f: rng.next() as u8 & m,
        lane: rng.next() as u8 & m,
    }
}

/// A vector with the lane's four registers set explicitly (other state random).
fn directed(
    rng: &mut Rng,
    w: usize,
    byte: u8,
    done: bool,
    t: u8,
    moff: bool,
    regs: [u8; 4],
) -> Vec1 {
    let m = ((1u16 << w) - 1) as u8;
    let mut v = random_vec(rng, w);
    v.byte = byte;
    v.t = t;
    v.done = done;
    v.s.r = regs.map(|r| r & m);
    v.s.moff = moff;
    v
}

fn into_batches(w: usize, vecs: Vec<Vec1>) -> Vec<Batch> {
    vecs.chunks(64)
        .map(|chunk| Batch {
            v: chunk.to_vec(),
            want: expect(w, chunk),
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

fn build_vectors(w: usize, random_calls: usize) -> Vectors {
    let mut rng = Rng::new(0x1D07_6104 + w as u64);
    let random: Vec<Vec1> = (0..random_calls * 64)
        .map(|_| random_vec(&mut rng, w))
        .collect();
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
                    dir.push(directed(&mut rng, w, byte, done, t, moff, regs));
                }
            }
        }
    }
    // per opcode: every pair of edge values in the registers the byte reads
    for byte in 0..=255u8 {
        for &a in &EDGES {
            for &b in &EDGES {
                let mut v = directed(&mut rng, w, byte, false, 5, false, [a, b, a, b]);
                // registers named by the byte: rd (bits 3:2, or 5:4 for LDI) gets a, rs gets b
                let rd = if byte & 0xC0 == 0x80 {
                    (byte >> 4) & 3
                } else {
                    (byte >> 2) & 3
                };
                let rs = byte & 3;
                let m = ((1u16 << w) - 1) as u8;
                let mut r = [rng.next() as u8 & m; 4];
                r[usize::from(rd)] = a & m;
                r[usize::from(rs)] = b & m;
                v.s.r = r;
                dir.push(v);
            }
        }
    }
    Vectors {
        random: into_batches(w, random),
        directed: into_batches(w, dir),
    }
}

const RANDOM_VECTORS: usize = 1700 * 64;
const DIRECTED_VECTORS: usize = 256 * 6 * 2 * 3 + 256 * 144;
const TOTAL_VECTORS: usize = RANDOM_VECTORS + DIRECTED_VECTORS;

fn vectors() -> &'static Vectors {
    static V: OnceLock<Vectors> = OnceLock::new();
    V.get_or_init(|| build_vectors(W, 1700))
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

/// Drive the inputs of `vs` (one per simulator lane) onto `sim`; `rst` is low.
fn apply_inputs(sim: &mut HnlSimulator64, w: usize, vs: &[&Vec1]) -> Result<(), String> {
    let n = vs.len();
    let ports: [PortFn; 8] = [
        ("ir", 8, Box::new(|l| u64::from(vs[l].byte))),
        ("done", 1, Box::new(|l| u64::from(vs[l].done))),
        ("t", 4, Box::new(|l| u64::from(vs[l].t))),
        ("x", w, Box::new(|l| u64::from(vs[l].x))),
        ("y", w, Box::new(|l| u64::from(vs[l].y))),
        ("f", w, Box::new(|l| u64::from(vs[l].f))),
        ("lane_id", w, Box::new(|l| u64::from(vs[l].lane))),
        ("rst", 1, Box::new(|_| 0)),
    ];
    for (name, bits, f) in &ports {
        sim.set_input_lanes(name, &words(f, *bits, n))
            .map_err(|e| format!("set {name}: {e:?}"))?;
    }
    Ok(())
}

fn read_lane_state(slots: &[Slot], after: &[u64], l: usize) -> LaneScalar {
    let mut got = LaneScalar::default();
    for (&s, w) in slots.iter().zip(after) {
        if (w >> l) & 1 == 1 {
            set_slot(&mut got, s);
        }
    }
    got
}

fn diff_fields(got: &LaneScalar, want: &LaneScalar) -> BTreeSet<&'static str> {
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
    diffs
}

/// Run every batch through `nl` (width `w`). With `stop_at_first`, the first difference is an
/// `Err("mismatch: ...")`; otherwise all differences are collected.
fn run(nl: &Netlist, w: usize, sets: &[&[Batch]], stop_at_first: bool) -> Result<Report, String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let slots = slots_of(&sim, w)?;
    let mut report = Report::default();
    for batch in sets.iter().flat_map(|s| s.iter()) {
        let n = batch.v.len();
        let refs: Vec<&Vec1> = batch.v.iter().collect();
        apply_inputs(&mut sim, w, &refs)?;
        let state: Vec<u64> = slots
            .iter()
            .map(|&s| {
                (0..n).fold(0u64, |acc, l| {
                    acc | (u64::from(slot_value(&batch.v[l].s, s)) << l)
                })
            })
            .collect();
        sim.load_state(&state).map_err(|e| format!("load: {e:?}"))?;
        sim.tick("clk").map_err(|e| format!("tick: {e:?}"))?;
        let after = sim.state();
        for l in 0..n {
            let got = read_lane_state(&slots, &after, l);
            let v = &batch.v[l];
            report.vectors += 1;
            for field in diff_fields(&got, &batch.want[l]) {
                let m = Mismatch {
                    field,
                    byte: v.byte,
                    t: v.t,
                };
                if stop_at_first {
                    return Err(format!(
                        "mismatch: field {field} byte {:#04x} t {} done {}",
                        m.byte, m.t, v.done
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
    run(nl, W, &[&v.directed, &v.random], stop)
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

const CFG: LaneCfg = LaneCfg { lanes: 4, width: 8 };

fn go_of(v: &Vec1) -> bool {
    !(v.done && v.t != 0)
}

#[test]
fn the_vector_set_covers_the_stated_space() {
    let v = vectors();
    let random: usize = v.random.iter().map(|b| b.v.len()).sum();
    let directed: usize = v.directed.iter().map(|b| b.v.len()).sum();
    assert_eq!(random, RANDOM_VECTORS);
    assert_eq!(random, 108_800);
    assert!(random >= 100_000);
    assert_eq!(directed, DIRECTED_VECTORS);
    assert_eq!(random + directed, TOTAL_VECTORS);
    // every (byte, go, mask) was run: 256 x 2 x 2
    let triples = |bs: &[Batch]| -> HashSet<(u8, bool, bool)> {
        bs.iter()
            .flat_map(|b| b.v.iter())
            .map(|x| (x.byte, go_of(x), x.s.moff))
            .collect()
    };
    let both: Vec<&Batch> = v.directed.iter().chain(&v.random).collect();
    let all: HashSet<_> = both
        .iter()
        .flat_map(|b| b.v.iter())
        .map(|x| (x.byte, go_of(x), x.s.moff))
        .collect();
    assert_eq!(all.len(), 256 * 2 * 2, "every byte x go x mask state");
    // the directed set alone has them all, so the claim does not rest on luck
    assert_eq!(triples(&v.directed).len(), 1024);
    // slot 0 and slot 15, and both done values, in each of the two sets
    for set in [&v.directed, &v.random] {
        let vs: Vec<&Vec1> = set.iter().flat_map(|b| b.v.iter()).collect();
        assert!(vs.iter().any(|x| x.t == 0), "slot 0");
        assert!(vs.iter().any(|x| x.t == 15), "slot 15");
        assert!(vs.iter().any(|x| x.done), "done = 1");
        assert!(vs.iter().any(|x| !x.done), "done = 0");
        assert!(vs.iter().any(|x| x.done && x.t == 0), "done = 1 at slot 0");
        assert!(
            vs.iter().any(|x| x.done && x.t == 15),
            "done = 1 at slot 15"
        );
    }
    // `x` and `lane_id` are independent full 8-bit inputs: lane_id is not x[1:0], not confined
    // to 0..3, and every one of its bits (and every one of x's) takes both values
    let vs: Vec<&Vec1> = v.random.iter().flat_map(|b| b.v.iter()).collect();
    assert!(vs.iter().any(|x| x.lane != x.x & 3), "lane_id != x[1:0]");
    assert!(vs.iter().any(|x| x.lane >= 4), "lane_id above 3");
    assert!(vs.iter().any(|x| x.lane > 3 && x.lane != x.x));
    for j in 0..8 {
        for pick in [|x: &Vec1| x.lane, |x: &Vec1| x.x] {
            assert!(vs.iter().any(|x| (pick(x) >> j) & 1 == 1));
            assert!(vs.iter().any(|x| (pick(x) >> j) & 1 == 0));
        }
    }
}

#[test]
fn the_plain_model_agrees_with_the_isa_model_at_w8() {
    // The width-generic expectation (used at W = 4 and 6) is tested against `lane_step`
    // itself on every W = 8 vector, so the two oracles cannot drift.
    let v = vectors();
    let mut n = 0;
    for b in v.directed.iter().chain(&v.random) {
        for (x, want) in b.v.iter().zip(&b.want) {
            assert_eq!(&plain_next(8, x), want, "{x:?}");
            n += 1;
        }
    }
    assert_eq!(n, TOTAL_VECTORS);
}

#[test]
fn p3_the_lane_equals_the_isa_lane_step_inline() {
    let nl = lane_top(8, None, false);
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
    assert_eq!(r.vectors, TOTAL_VECTORS);
}

#[test]
fn p3_the_module_form_equals_the_isa_lane_step() {
    let nl = lane_top(8, None, true);
    assert_valid(&nl);
    let r = run_all(&nl, false).expect("run");
    assert!(
        r.mismatches.is_empty(),
        "{:?}",
        &r.mismatches[..r.mismatches.len().min(5)]
    );
    assert_eq!(r.vectors, TOTAL_VECTORS);
}

#[test]
fn the_lane_number_is_a_free_input_and_a_constant_helper_ties_it() {
    // Free input: P3 above drives `lane_id` as its own random byte, independent of `x`, and
    // compares against `lane_step`; the two sabotage tests below tie it to `x[1:0]` or to
    // 0..3 and are rejected on `RDS r,LANE` only.
    // Helper: with lane_id tied to k, `RDS r0,LANE` (0xD3) writes k, for k in 0..4.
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
    // the helper validates the config too
    let mut b = NetlistBuilder::new("t");
    assert!(lane_id_const(&mut b, &LaneCfg { lanes: 4, width: 7 }, 1).is_empty());
    assert!(b.finish().is_err(), "odd width");
}

// ---------------------------------------------------------------------------------------
// Sabotage controls: each must fail, for the stated reason
// ---------------------------------------------------------------------------------------

fn sabotaged(f: LaneFault) -> Report {
    let nl = lane_top(8, Some(f), false);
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
    // and only on OUT bytes 0xE1..=0xE3 (0xE0 has rd = rs = 0, so it cannot differ)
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
fn sabotage_lane_id_tied_to_x_is_rejected_on_rds_lane_only() {
    // lane_id = {x[1:0], 0...}: right whenever the top level happens to wire x = 4g + k and
    // lane = k, wrong for a free lane_id. Only a test that drives the two independently sees it.
    for f in [LaneFault::LaneIdFromX, LaneFault::LaneIdHighZero] {
        let r = sabotaged(f);
        assert_eq!(
            fields(&r),
            BTreeSet::from(["r0", "r1", "r2", "r3"]),
            "{f:?}"
        );
        // RDS rd,LANE: 0xD3 | dd << 2 = 0xD3, 0xD7, 0xDB, 0xDF
        subset(
            &bytes(&r),
            |b| b & 0xF3 == 0xD3,
            &format!("{f:?} must show on RDS LANE bytes only"),
        );
        assert!(!bytes(&r).is_empty());
    }
    // and the vector set really does separate them (the old step_cases tie would not)
    let vs: Vec<&Vec1> = vectors().random.iter().flat_map(|b| b.v.iter()).collect();
    assert!(vs.iter().any(|x| x.lane != x.x & 3));
    assert!(vs.iter().any(|x| x.lane & 0xFC != 0));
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
    // SHL and SHR: 0xC0 | dd << 2 | {0, 1}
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

    // Forcing missing: the slot-0 forcing of the effective mask is dropped, so a lane whose
    // moff survived from the last group is still masked off at t = 0
    let r = sabotaged(LaneFault::Mask(MaskFault::ForcingMissing));
    assert_eq!(
        fields(&r),
        BTreeSet::from(["c", "moff", "r0", "r1", "r2", "r3"]),
        "the stale mask leaks into writes (registers, colour) and into the new mask"
    );
    assert!(
        r.mismatches.iter().all(|m| m.t == 0),
        "only slot 0 can differ: that is where the forcing acts"
    );
    // the stale mask reaches `moff` through every byte, so it shows on nearly all of them
    assert!(bytes(&r).len() > 200, "{}", bytes(&r).len());

    let r = sabotaged(LaneFault::Mask(MaskFault::WriteIgnoresMask));
    // a masked-off lane still writes registers or the colour, and only those
    let fs = fields(&r);
    assert!(fs
        .iter()
        .all(|f| f.starts_with('r') || *f == "c" || *f == "d"));
    assert!(fs.iter().any(|f| f.starts_with('r')));
    assert!(fs.contains("c"));
    assert!(!fs.contains("moff"));
}

#[test]
fn two_mask_faults_are_equivalent_inside_the_composition() {
    // `MaskIgnoresFreeze` and `WriteIgnoresFreeze` are observable on the standalone unit
    // (tests/test_mask.rs) but not here: the decoder already gates `we`, `out`, `cmp`, `mset`
    // and `mnot` by `go`, so the second `go` in the mask unit is redundant. The check passes
    // on both, which is the documented equivalence, not a hole.
    for f in [MaskFault::MaskIgnoresFreeze, MaskFault::WriteIgnoresFreeze] {
        let nl = lane_top(8, Some(LaneFault::Mask(f)), false);
        assert_eq!(check_ok(&nl), Ok(TOTAL_VECTORS), "{f:?}");
    }
}

// ---------------------------------------------------------------------------------------
// Mutation sweep over every gate and mux of the harness (decoder, done gate, lane)
// ---------------------------------------------------------------------------------------

#[test]
fn single_cell_mutation_sweep_over_the_lane_and_its_front() {
    // The sweep rewrites every AND/OR/NAND/NOR/XOR/XNOR/NOT/BUF cell and every MUX2 of the
    // harness, one at a time. It does NOT cover the 45 flip-flops or the constant cell, which
    // are not rewritable by a pin-compatible change; the flops are covered by the flop-to-state
    // bijection and the full-state compare of every vector.
    let nl = lane_top(8, None, false);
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
    assert_eq!(total, 365, "mutants of the lane + decoder + done gate");
    assert_eq!(dead.len(), 10);
    // survivors == dead cells, by equality
    let alive_names: BTreeSet<String> = alive
        .iter()
        .map(|d| d.split(':').next().unwrap_or("").to_string())
        .collect();
    let dead_names: BTreeSet<String> = dead.iter().cloned().collect();
    assert_eq!(alive.len(), 10, "{alive:?}");
    assert_eq!(
        alive_names, dead_names,
        "every survivor is a dead cell, and vice versa"
    );

    // Every dead cell is a decoder cell for a line the lane does not consume (`h_mov .. h_xor`,
    // `end`): they are exactly the cells in the cone of those seven lines and in no other
    // output's cone. Shown structurally by naming them as extra output ports.
    let ext = build_top(8, None, false, false, true);
    let base_ports = ["moff", "c", "d"];
    let extra_cone = cone(&ext, Some(&UNUSED_LINES));
    let base_cone = cone(&ext, Some(&base_ports));
    let origin: BTreeSet<String> = extra_cone.difference(&base_cone).cloned().collect();
    assert_eq!(
        origin, dead_names,
        "the dead cells are exactly the decoder cells that feed only the unconsumed lines"
    );
    // with those lines observed, nothing is dead
    assert!(dead_cells(&ext).is_empty());
    assert_eq!(cell_count(&ext), cell_count(&nl));
}

// ---------------------------------------------------------------------------------------
// Cell and flip-flop counts
// ---------------------------------------------------------------------------------------

/// The lane alone: every lane input is a top-level port, so no decoder or strobe logic is
/// counted.
fn lane_alone(cfg: &LaneCfg, as_module: bool) -> Netlist {
    let w = cfg.width;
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
    let x = b.input("x", w);
    let y = b.input("y", w);
    let f = b.input("f", w);
    let lane_id = b.input("lane_id", w);
    let (clk, rst) = (one(&mut b, "clk"), one(&mut b, "rst"));
    let (moff, c, d) = if as_module {
        let name = lane_module(&mut b, cfg);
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
            cfg,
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
    let nl = lane_alone(&CFG, false);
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
    let m = lane_alone(&CFG, true);
    assert_valid(&m);
    assert_eq!(count_kind(&m, "DFF_R"), 45);
    eprintln!("ig1_lane as module: {} cells", cell_count(&m));
    assert_eq!(cell_count(&m), LANE_CELLS);
}

/// Locked count (see the README table): the inline lane and the module instance are the same.
/// 363 = 45 flip-flops + 318 gates, one of them the write-enable `BUF`.
const LANE_CELLS: usize = 363;

#[test]
fn the_budget_bound_covers_the_real_counts() {
    // `lane` pre-reserves `40 W + 100` cells; the real count must fit (otherwise the pre-check
    // would turn a legal lane into a build error), and the bound must not be absurdly loose.
    for w in (4..=32).step_by(2) {
        let cfg = LaneCfg { lanes: 4, width: w };
        let n = cell_count(&lane_alone(&cfg, false));
        assert!(n <= 40 * w + 100, "W={w}: {n} cells exceed the budget");
        if w >= 8 {
            assert!(
                40 * w + 100 <= n * 2,
                "W={w}: budget {} vs {n}",
                40 * w + 100
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// Hostile use
// ---------------------------------------------------------------------------------------

fn dummy_lane(b: &mut NetlistBuilder, cfg: &LaneCfg, ir_bits: usize) -> ingotg1_netlist::LaneOut {
    let ir = b.input("ir", ir_bits);
    let rd = b.input("rd", 2);
    let s: Vec<_> = (0..9).map(|k| b.input_bit(&format!("s{k}"))).collect();
    let bus = |b: &mut NetlistBuilder, n: &str| b.input(n, cfg.width.clamp(1, 64));
    let (x, y, f, lid) = (bus(b, "x"), bus(b, "y"), bus(b, "f"), bus(b, "l"));
    let (clk, rst) = (b.input_bit("clk"), b.input_bit("rst"));
    lane(
        b,
        cfg,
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
    )
}

#[test]
fn bad_parameters_are_build_errors_not_panics() {
    // exactly lanes in {2, 4} and an even width of at least 4 are accepted
    for cfg in [
        LaneCfg { lanes: 4, width: 7 },
        LaneCfg { lanes: 4, width: 2 },
        LaneCfg { lanes: 0, width: 8 },
        LaneCfg { lanes: 1, width: 8 },
        LaneCfg { lanes: 3, width: 8 },
        LaneCfg { lanes: 5, width: 8 },
    ] {
        let mut b = NetlistBuilder::new("t");
        let o = dummy_lane(&mut b, &cfg, 8);
        assert!(o.d.is_empty(), "{cfg:?}");
        assert!(b.finish().is_err(), "{cfg:?}");
        // the module form and the lane-id helper reject them too
        let mut b = NetlistBuilder::new("t");
        let _ = lane_module(&mut b, &cfg);
        assert!(b.finish().is_err(), "module {cfg:?}");
    }
    for lanes in [2usize, 4] {
        let mut b = NetlistBuilder::new("t");
        let o = dummy_lane(&mut b, &LaneCfg { lanes, width: 8 }, 8);
        assert_eq!(o.d.len(), 6, "lanes = {lanes} is legal");
        assert!(b.finish().is_ok(), "lanes = {lanes}");
    }
}

#[test]
fn the_module_name_carries_the_lane_count() {
    let a = lane_module_name(&LaneCfg { lanes: 4, width: 8 });
    let c = lane_module_name(&LaneCfg { lanes: 2, width: 8 });
    let d = lane_module_name(&LaneCfg { lanes: 4, width: 6 });
    assert_eq!(a, "ig1_lane_l4_w8");
    assert_ne!(a, c);
    assert_ne!(a, d);
    // two configs defined in one builder are two modules, not a silent reuse of the first
    let mut b = NetlistBuilder::new("t");
    assert_eq!(lane_module(&mut b, &LaneCfg { lanes: 4, width: 8 }), a);
    assert_eq!(lane_module(&mut b, &LaneCfg { lanes: 2, width: 8 }), c);
    assert!(b.has_module(&a) && b.has_module(&c));
}

#[test]
fn wrong_input_widths_and_tiny_budgets_are_errors_not_panics() {
    for max_cells in [0usize, 10, 100, 300] {
        let limits = Limits {
            max_cells,
            ..Limits::default()
        };
        let mut b = NetlistBuilder::with_limits("t", limits);
        let _ = dummy_lane(&mut b, &CFG, 8);
        assert!(b.finish().is_err(), "budget {max_cells}");
    }
    // a 7-bit ir
    let mut b = NetlistBuilder::new("t");
    let o = dummy_lane(&mut b, &CFG, 7);
    assert!(o.c.is_empty());
    assert!(b.finish().is_err());
}

// ---------------------------------------------------------------------------------------
// The op code the lane hands the ALU
// ---------------------------------------------------------------------------------------

#[test]
fn the_alu_op_codes_are_what_the_lane_builds() {
    // The lane builds `op = {h_unary, ir[6], h_unary ? ir[1] : ir[5], h_unary ? ir[0] : ir[4]}`.
    // Read the tap for all 256 bytes and assert the exact code, per opcode class.
    let nl = build_top(8, None, false, true, false);
    assert_valid(&nl);
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    for chunk in (0..=255u8).collect::<Vec<_>>().chunks(64) {
        let irs: Vec<u64> = chunk.iter().map(|&b| u64::from(b)).collect();
        sim.set_input_lanes("ir", &words(|l| irs[l], 8, irs.len()))
            .unwrap();
        for (name, bits) in [("done", 1), ("t", 4)] {
            sim.set_input_lanes(name, &vec![0; bits]).unwrap();
        }
        // read the combinational tap (no clock edge)
        for (l, &byte) in chunk.iter().enumerate() {
            let got = sim.read_lane("op", l).unwrap();
            let want = match isa_decode(byte) {
                // two-register instructions (incl. compares): ir[6:4], 0..=7
                Instr::Two { op, .. } => u64::from(op as u8),
                // unary: 12 + kk (never 8..=11)
                Instr::One { op, .. } => 12 + u64::from(op as u8),
                // everything else only has to be a legal 4-bit code; it is don't-care
                _ => got,
            };
            assert_eq!(got, want, "byte {byte:#04x}");
            if matches!(isa_decode(byte), Instr::Two { .. } | Instr::One { .. }) {
                seen.insert(got);
            }
        }
    }
    // codes 0..=7 and 12..=15 are emitted; 8..=11 never are, for any real ALU instruction
    let want: BTreeSet<u64> = (0..=7).chain(12..=15).collect();
    assert_eq!(seen, want);
    // the constants the ALU documents agree
    assert_eq!(alu_op::CMPLT & 1, 1);
    assert_eq!(alu_op::CMPEQ & 1, 0);
    assert_eq!(alu_op::SHL | 4, 12, "unary instructions land on 12 + kk");
}

// ---------------------------------------------------------------------------------------
// Reset
// ---------------------------------------------------------------------------------------

fn reset_clears_everything(nl: &Netlist, w: usize) {
    let mut sim = HnlSimulator64::new(nl).unwrap();
    let slots = slots_of(&sim, w).expect("slots");
    let mut rng = Rng::new(0xDEAD_0000 + w as u64);
    let state: Vec<u64> = (0..slots.len()).map(|_| rng.next() | 1).collect();
    sim.load_state(&state).unwrap();
    let loaded = sim.state();
    assert!(
        loaded.iter().all(|&s| s != 0),
        "random nonzero state loaded"
    );
    assert_eq!(slots.len(), state_bits(w));
    sim.set_input("rst", 1).unwrap();
    sim.tick("clk").unwrap();
    let after = sim.state();
    assert_eq!(after.len(), state_bits(w));
    assert!(
        after.iter().all(|&s| s == 0),
        "all flops read 0 after reset: {after:x?}"
    );
}

#[test]
fn reset_clears_all_45_flops_to_zero() {
    reset_clears_everything(&lane_top(8, None, false), 8);
    reset_clears_everything(&lane_top(8, None, true), 8);
    reset_clears_everything(&lane_top(4, None, false), 4);
    reset_clears_everything(&lane_top(6, None, false), 6);
    // reset is asynchronous: it clears without a clock edge too
    let nl = lane_top(8, None, false);
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    let n = sim.flop_names().len();
    assert_eq!(n, 45);
    sim.load_state(&vec![u64::MAX; n]).unwrap();
    sim.set_input("rst", 1).unwrap();
    sim.tick("clk").unwrap();
    assert!(sim.state().iter().all(|&s| s == 0));
}

// ---------------------------------------------------------------------------------------
// Width parametricity: W = 4 and W = 6 with the real decoder and done gate
// ---------------------------------------------------------------------------------------

#[test]
fn the_lane_is_width_parametric_at_w4_and_w6() {
    // The ISA model is 8-bit only, so at W != 8 the expectation is `plain_next`, a plain
    // restatement of spec 2.3/2.4 (itself tested against `lane_step` at W = 8 above).
    for w in [4usize, 6] {
        let nl = lane_top(w, None, false);
        assert_valid(&nl);
        let expect_flops = 4 * w + 1 + 2 * w.min(6);
        assert_eq!(count_kind(&nl, "DFF_R"), expect_flops, "W={w}");
        assert_eq!(expect_flops, if w == 4 { 25 } else { 37 });
        let v = build_vectors(w, 300);
        let r = run(&nl, w, &[&v.directed, &v.random], false).expect("run");
        assert!(
            r.mismatches.is_empty(),
            "W={w}: {:?}",
            &r.mismatches[..r.mismatches.len().min(5)]
        );
        assert_eq!(r.vectors, 300 * 64 + DIRECTED_VECTORS, "W={w}");
        // the module form too
        let m = lane_top(w, None, true);
        assert_eq!(count_kind(&m, "DFF_R"), expect_flops);
        let r = run(&m, w, &[&v.directed, &v.random], false).expect("run");
        assert!(r.mismatches.is_empty(), "W={w} module");
        // a sabotage is still caught at this width
        let s = lane_top(w, Some(LaneFault::RdsSwapsXy), false);
        let r = run(&s, w, &[&v.directed, &v.random], false).expect("run");
        assert!(!r.mismatches.is_empty(), "W={w}: sabotage must be caught");
    }
}

/// The definition of the shared `done` flag and slot counter, for the multi-cycle program.
fn program_run(w: usize, nl: &Netlist) {
    let mut sim = HnlSimulator64::new(nl).unwrap();
    let slots = slots_of(&sim, w).expect("slots");
    let mut rng = Rng::new(0xF00D + w as u64);
    let m = ((1u16 << w) - 1) as u8;
    // 64 independent simulator lanes: own program, own x, y, f, lane_id
    let prog: Vec<Vec<u8>> = (0..64)
        .map(|_| {
            (0..32)
                .map(|_| {
                    if rng.below(24) == 0 {
                        END_BYTE
                    } else {
                        rng.next() as u8
                    }
                })
                .collect()
        })
        .collect();
    let io: Vec<[u8; 4]> = (0..64)
        .map(|_| {
            [
                rng.next() as u8 & m,
                rng.next() as u8 & m,
                rng.next() as u8 & m,
                rng.next() as u8 & m,
            ]
        })
        .collect();
    let mut st = vec![LaneScalar::default(); 64];
    let mut done = [false; 64];
    sim.set_input("rst", 1).unwrap();
    sim.tick("clk").unwrap();
    assert!(sim.state().iter().all(|&s| s == 0));
    let mut ended = 0;
    #[allow(clippy::needless_range_loop)] // `cycle` indexes every lane's program
    for cycle in 0..32usize {
        let t = (cycle % 16) as u8;
        let vs: Vec<Vec1> = (0..64)
            .map(|l| Vec1 {
                s: st[l],
                done: done[l],
                byte: prog[l][cycle],
                t,
                x: io[l][0],
                y: io[l][1],
                f: io[l][2],
                lane: io[l][3],
            })
            .collect();
        let refs: Vec<&Vec1> = vs.iter().collect();
        apply_inputs(&mut sim, w, &refs).unwrap();
        sim.tick("clk").unwrap();
        let after = sim.state();
        for l in 0..64 {
            let want = plain_next(w, &vs[l]);
            let got = read_lane_state(&slots, &after, l);
            assert_eq!(
                got, want,
                "W={w} cycle {cycle} lane {l} byte {:#04x}",
                vs[l].byte
            );
            st[l] = want;
            // the shared flag: set by END while running, cleared by a new group's slot 0
            let ends = go_of(&vs[l]) && vs[l].byte == END_BYTE;
            done[l] = (done[l] && t != 0) || ends;
            ended += usize::from(ends);
        }
    }
    assert!(ended > 0, "the programs include END");
}

#[test]
fn a_short_program_runs_from_reset_at_w4_w6_and_w8() {
    for w in [4usize, 6, 8] {
        program_run(w, &lane_top(w, None, false));
    }
}
