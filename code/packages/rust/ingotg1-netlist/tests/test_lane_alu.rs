//! G1-04, obligation **P1**: `ig1_lane_alu` equals its specification for **every**
//! `(op, a, b)` at `W = 8`.
//!
//! The ALU has `4 + 8 + 8 = 20` input bits, so the check enumerates **2^20 = 1,048,576**
//! vectors (64 per simulator call, the bit-parallel mode) and asserts that is what it
//! enumerated.
//!
//! ## Where the expected values come from
//!
//! Not from this crate. The expectation is read from the **ISA model**
//! (`ingotg1_isa::concrete::step_cases`, i.e. `lane_step`): for each `(a, b)` and each op a
//! real instruction byte is run on a lane whose `r0 = a`, `r1 = b`, whose mask is active, and
//! the value `r0` takes (or the mask the compare leaves) is the expectation.
//!
//! ```text
//!   op  byte      what the model gives                    checked on
//!    0  0x01 MOV r0,r1   r0'                              result
//!    1  0x11 ADD r0,r1   r0'                              result
//!    2  0x21 SUB r0,r1   r0'                              result
//!    3  0x31 AND  4  0x41 OR  5  0x51 XOR   r0'            result
//!   8, 12  0xC0 SHL r0     9, 13  0xC1 SHR     10, 14  0xC2 NOT     11, 15  0xC3 SWP
//!                                                         r0'      result (both codes of each)
//!    6  0x61 CMPEQ r0,r1   moff' = NOT (a == b)           cond, and eq on every op
//!    7  0x71 CMPLT r0,r1   moff' = NOT (a <  b)           cond, and lt on every op with op[1] = 1
//! ```
//!
//! The lane emits 12..=15 for the unary operations and never 8..=11; the ALU defines both sets
//! (bit 2 is ignored when bit 3 is set), and **both** are checked here against the ISA's
//! `SHL`/`SHR`/`NOT`/`SWP`. Exactly one thing is *not* in the ISA: the `result` of the compare
//! ops 6 and 7 (the lane never writes it; the ALU documents it as `a - b`, the adder's output),
//! which is plain arithmetic written in `expect_result`. Every other expectation, for every
//! code, comes from the ISA table (`expect_result` reads it).
//!
//! The flags are checked where the ALU contracts them: `eq` on all 16 ops, `lt` on the ops
//! where the adder is in subtract mode (`op[1] = 1`: 2, 3, 6, 7, 10, 11, 14, 15, a superset
//! of the three the ISA uses), `cond` on the compare ops (6, 7).

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_builder::{Bus, Limits, NetlistBuilder};
use ingotg1_isa::concrete::step_cases;
use ingotg1_isa::state::{ArrayScalar, Clock};
use ingotg1_netlist::{alu_op, lane_alu, lane_alu_module, AluFault};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

const W: usize = 8;

/// The ISA's instruction byte for each ISA-defined op (`rd = r0`, `rs = r1`).
const OP_BYTES: [(u8, u8); 10] = [
    (alu_op::MOV, 0x01),
    (alu_op::ADD, 0x11),
    (alu_op::SUB, 0x21),
    (alu_op::AND, 0x31),
    (alu_op::OR, 0x41),
    (alu_op::XOR, 0x51),
    (alu_op::SHL, 0xC0),
    (alu_op::SHR, 0xC1),
    (alu_op::NOT, 0xC2),
    (alu_op::SWP, 0xC3),
];
const CMPEQ_BYTE: u8 = 0x61;
const CMPLT_BYTE: u8 = 0x71;

/// What the ISA model says, for every `(a, b)` (index `a << 8 | b`).
struct IsaTable {
    /// `r0'` for each op of [`OP_BYTES`].
    result: Vec<Vec<u8>>,
    /// `a == b` from `CMPEQ`.
    eq: Vec<bool>,
    /// `a < b` from `CMPLT`.
    lt: Vec<bool>,
}

fn state_for(a: u8, b: u8) -> (ArrayScalar, Clock) {
    let mut s = ArrayScalar::default();
    s.lanes[0].r = [a, b, 0, 0];
    (
        s,
        Clock {
            byte: 0,
            t: 5, // not slot 0, so m_eff = m = 1 for the default (active) mask
            g: 0,
            y: 0,
            f: 0,
        },
    )
}

/// Run `byte` for all 65,536 `(a, b)` through the ISA model, 64 at a time, and map `r0'` and
/// `moff'` of lane 0 through `f`.
fn run_isa<T>(byte: u8, f: impl Fn(&ArrayScalar) -> T) -> Vec<T> {
    let mut out = Vec::with_capacity(65_536);
    for chunk in 0..1024usize {
        let cases: Vec<(ArrayScalar, Clock)> = (0..64)
            .map(|l| {
                let idx = chunk * 64 + l;
                let (mut s, mut c) = state_for((idx >> 8) as u8, idx as u8);
                c.byte = byte;
                // the case must run the instruction: the active mask is the default
                s.lanes[0].moff = false;
                (s, c)
            })
            .collect();
        let after = step_cases(&cases).expect("model");
        out.extend(after.iter().map(&f));
    }
    out
}

fn isa_table() -> &'static IsaTable {
    static T: OnceLock<IsaTable> = OnceLock::new();
    T.get_or_init(|| IsaTable {
        result: OP_BYTES
            .iter()
            .map(|&(_, byte)| run_isa(byte, |s| s.lanes[0].r[0]))
            .collect(),
        // moff' = NOT (m_eff AND cond) with m_eff = 1, so cond = NOT moff'
        eq: run_isa(CMPEQ_BYTE, |s| !s.lanes[0].moff),
        lt: run_isa(CMPLT_BYTE, |s| !s.lanes[0].moff),
    })
}

/// The expected `result` of `op` on `(a, b)`.
fn expect_result(op: u8, a: u8, b: u8) -> u8 {
    let t = isa_table();
    let ix = (usize::from(a) << 8) | usize::from(b);
    match op {
        alu_op::CMPEQ | alu_op::CMPLT => a.wrapping_sub(b), // ALU-defined, not an ISA result
        12..=15 => {
            // the codes the lane emits: the same ISA unary operation as 8..=11
            let k = OP_BYTES
                .iter()
                .position(|&(o, _)| o == 8 + (op & 3))
                .expect("op");
            t.result[k][ix]
        }
        _ => {
            let k = OP_BYTES.iter().position(|&(o, _)| o == op).expect("ISA op");
            t.result[k][ix]
        }
    }
}

/// The ALU as a top netlist, with an optional fault. Ports: `op[4] a[W] b[W]` ->
/// `result[W] eq lt cond`.
fn alu_nl(w: usize, fault: Option<AluFault>) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let op = b.input("op", 4);
    let a = b.input("a", w);
    let x = b.input("b", w);
    let o = lane_alu(&mut b, &op, &a, &x, fault);
    b.output_bus("result", &o.result);
    b.output_sig("eq", o.eq);
    b.output_sig("lt", o.lt);
    b.output_sig("cond", o.cond);
    b.finish().expect("build")
}

/// The ALU as the module `ig1_lane_alu_w8`, instantiated once.
fn alu_instance_nl() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let name = lane_alu_module(&mut b, W);
    let op = b.input("op", 4);
    let a = b.input("a", W);
    let x = b.input("b", W);
    let o = b.instance("u_alu", &name, &[("op", &op), ("a", &a), ("b", &x)]);
    let r = b.out_bus(&o, "result");
    b.output_bus("result", &r);
    for p in ["eq", "lt", "cond"] {
        let s = b.out_sig(&o, p);
        b.output_sig(p, s);
    }
    b.finish().expect("build")
}

/// Which ports are contractually valid for `op`.
fn lt_valid(op: u8) -> bool {
    op & 2 != 0 // the adder is in subtract mode: ops 2, 3, 6, 7, 10, 11, 14, 15
}
fn cond_valid(op: u8) -> bool {
    matches!(op, alu_op::CMPEQ | alu_op::CMPLT)
}

/// `(port, op)` -> (mismatching vectors, first `(a, b)`).
type Failures = BTreeMap<(&'static str, u8), (usize, (u8, u8))>;

/// The outcome of one full scan.
#[derive(Debug, Default)]
struct Scan {
    /// Vectors enumerated.
    enumerated: usize,
    /// One bit per 64-vector call, indexed by `(op << 16 | a << 8 | b) >> 6`; each call covers
    /// 64 consecutive indices, so "every bit set exactly once" is "every one of the 2^20
    /// `(op, a, b)` was enumerated exactly once".
    visited: Vec<u64>,
    /// `(port, op)` -> (mismatching vectors, first `(a, b)`).
    failures: Failures,
}

/// Enumerate every `(op, a, b)` (bit-parallel, 64 `b` values per call) and compare with the
/// ISA model. With `stop_at_first`, return `Err("mismatch: ...")` at the first difference.
fn scan(nl: &Netlist, stop_at_first: bool) -> Result<Scan, String> {
    let t = isa_table();
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    // bit j of lane l is (l >> j) & 1: the low six bits of `b`
    let pat: [u64; 6] = [
        0xAAAA_AAAA_AAAA_AAAA,
        0xCCCC_CCCC_CCCC_CCCC,
        0xF0F0_F0F0_F0F0_F0F0,
        0xFF00_FF00_FF00_FF00,
        0xFFFF_0000_FFFF_0000,
        0xFFFF_FFFF_0000_0000,
    ];
    let splat = |bit: bool| if bit { !0u64 } else { 0 };
    let mut out = Scan {
        visited: vec![0u64; (1 << 20) / 64 / 64],
        ..Scan::default()
    };
    for op in 0..16u8 {
        for a in 0..=255u8 {
            for b_hi in 0..4u8 {
                let op_w: Vec<u64> = (0..4).map(|j| splat((op >> j) & 1 == 1)).collect();
                let a_w: Vec<u64> = (0..8).map(|j| splat((a >> j) & 1 == 1)).collect();
                let b_w: Vec<u64> = (0..8)
                    .map(|j| {
                        if j < 6 {
                            pat[j]
                        } else {
                            splat((b_hi >> (j - 6)) & 1 == 1)
                        }
                    })
                    .collect();
                for (name, w) in [("op", &op_w), ("a", &a_w), ("b", &b_w)] {
                    sim.set_input_lanes(name, w)
                        .map_err(|e| format!("set {name}: {e:?}"))?;
                }
                let got_r = sim.read_lanes("result").map_err(|e| format!("{e:?}"))?;
                let got = |name: &str| -> Result<u64, String> {
                    Ok(sim.read_lanes(name).map_err(|e| format!("{e:?}"))?[0])
                };
                let (got_eq, got_lt, got_cond) = (got("eq")?, got("lt")?, got("cond")?);
                // expected, bit-sliced: one word per output bit, bit l = lane l
                let mut exp_r = [0u64; 8];
                let (mut exp_eq, mut exp_lt) = (0u64, 0u64);
                for l in 0..64usize {
                    let b = (b_hi << 6) | l as u8;
                    let ix = (usize::from(a) << 8) | usize::from(b);
                    let r = expect_result(op, a, b);
                    for (j, word) in exp_r.iter_mut().enumerate() {
                        *word |= u64::from((r >> j) & 1) << l;
                    }
                    exp_eq |= u64::from(t.eq[ix]) << l;
                    exp_lt |= u64::from(t.lt[ix]) << l;
                }
                let exp_cond = if op & 1 == 1 { exp_lt } else { exp_eq }; // valid for 6, 7
                let mut diffs: Vec<(&'static str, u64)> = Vec::new();
                let rdiff = got_r
                    .iter()
                    .zip(&exp_r)
                    .fold(0u64, |acc, (g, e)| acc | (g ^ e));
                diffs.push(("result", rdiff));
                diffs.push(("eq", got_eq ^ exp_eq));
                if lt_valid(op) {
                    diffs.push(("lt", got_lt ^ exp_lt));
                }
                if cond_valid(op) {
                    diffs.push(("cond", got_cond ^ exp_cond));
                }
                for (port, d) in diffs {
                    if d != 0 {
                        let l = d.trailing_zeros() as u8;
                        let first = (a, (b_hi << 6) | l);
                        if stop_at_first {
                            return Err(format!(
                                "mismatch: output {port} op {op} a {:#04x} b {:#04x}",
                                first.0, first.1
                            ));
                        }
                        let e = out.failures.entry((port, op)).or_insert((0, first));
                        e.0 += d.count_ones() as usize;
                    }
                }
                let call =
                    ((usize::from(op) << 16) | (usize::from(a) << 8) | usize::from(b_hi << 6)) >> 6;
                let (word, bit) = (call / 64, call % 64);
                if out.visited[word] >> bit & 1 == 1 {
                    return Err(format!("mismatch: call {call} enumerated twice"));
                }
                out.visited[word] |= 1 << bit;
                out.enumerated += 64;
            }
        }
    }
    Ok(out)
}

fn scan_ok(nl: &Netlist) -> Result<usize, String> {
    scan(nl, true).map(|s| s.enumerated)
}

// ---------------------------------------------------------------------------------------
// P1
// ---------------------------------------------------------------------------------------

#[test]
fn p1_the_lane_alu_equals_the_isa_model_for_every_op_a_b() {
    let nl = alu_nl(W, None);
    assert_valid(&nl);
    let started = Instant::now();
    let s = scan(&nl, false).expect("scan");
    let took = started.elapsed();
    assert_eq!(
        s.enumerated,
        1usize << (alu_op::OP_BITS + 2 * W),
        "enumerated count must equal 2^(op_bits + 16)"
    );
    assert_eq!(s.enumerated, 1_048_576);
    // distinct as well as counted: the 16,384 calls cover the 2^20 indices exactly once each
    assert!(s.visited.iter().all(|&w| w == !0u64), "every call visited");
    assert!(s.failures.is_empty(), "mismatches: {:?}", s.failures);
    eprintln!("P1 exhaustive: {} vectors in {took:?}", s.enumerated);
}

#[test]
fn p1_the_module_form_is_the_same_block() {
    let nl = alu_instance_nl();
    assert_valid(&nl);
    assert_eq!(scan_ok(&nl), Ok(1 << 20));
}

#[test]
fn the_isa_table_itself_is_sane() {
    // ADD is a + b mod 256, SUB a - b, compares as expected: a spot check that the oracle
    // has not drifted to something degenerate (e.g. all zero).
    for (a, b) in [(0u8, 0u8), (1, 255), (200, 100), (255, 255), (7, 9)] {
        assert_eq!(expect_result(alu_op::ADD, a, b), a.wrapping_add(b));
        assert_eq!(expect_result(alu_op::SUB, a, b), a.wrapping_sub(b));
        assert_eq!(expect_result(alu_op::AND, a, b), a & b);
        assert_eq!(expect_result(alu_op::OR, a, b), a | b);
        assert_eq!(expect_result(alu_op::XOR, a, b), a ^ b);
        assert_eq!(expect_result(alu_op::MOV, a, b), b);
        assert_eq!(expect_result(alu_op::SHL, a, b), a << 1);
        assert_eq!(expect_result(alu_op::SHR, a, b), a >> 1);
        assert_eq!(expect_result(alu_op::NOT, a, b), !a);
        assert_eq!(expect_result(alu_op::SWP, a, b), a.rotate_left(4));
        let ix = (usize::from(a) << 8) | usize::from(b);
        assert_eq!(isa_table().eq[ix], a == b);
        assert_eq!(isa_table().lt[ix], a < b);
    }
}

// ---------------------------------------------------------------------------------------
// Sabotage controls (spec P1): each must fail, for the stated reason
// ---------------------------------------------------------------------------------------

fn failing_keys(fault: AluFault) -> Failures {
    let nl = alu_nl(W, Some(fault));
    assert_valid(&nl);
    let s = scan(&nl, false).expect("scan");
    assert_eq!(s.enumerated, 1 << 20, "the whole space was enumerated");
    s.failures
}

#[test]
fn sabotage_add_carry_in_is_rejected_on_add_and_nothing_else() {
    let f = failing_keys(AluFault::AddCarryIn);
    let keys: Vec<_> = f.keys().copied().collect();
    assert_eq!(keys, vec![("result", alu_op::ADD)], "{f:?}");
    // a + b + 1 is wrong for every (a, b): all 65,536 vectors of ADD
    assert_eq!(f[&("result", alu_op::ADD)].0, 65_536);
    // and the stop-at-first form of the check reports a genuine mismatch
    let e = expect_mismatch(
        scan_ok(&alu_nl(W, Some(AluFault::AddCarryIn))),
        "ADD carry-in",
    );
    assert!(e.contains("output result op 1 "), "{e}");
}

#[test]
fn sabotage_swapped_shifts_are_rejected_on_shl_and_shr_codes_8_9_12_13() {
    let f = failing_keys(AluFault::SwapShifts);
    let keys: Vec<_> = f.keys().copied().collect();
    // SHL = 8, SHR = 9, and their twins 12 and 13 (the codes the lane emits)
    assert_eq!(
        keys,
        vec![("result", 8), ("result", 9), ("result", 12), ("result", 13)],
        "{f:?}"
    );
    // a << 1 and a >> 1 agree only when a is 0 or ... never for these: (a<<1)%256 == a>>1
    // exactly when a == 0 (a == 128 gives 0 vs 64), so 255 of 256 a-values differ for every b
    assert_eq!(f[&("result", 8)].0, 255 * 256);
    let e = expect_mismatch(
        scan_ok(&alu_nl(W, Some(AluFault::SwapShifts))),
        "swapped shifts",
    );
    assert!(e.contains("output result op 8 "), "{e}");
}

#[test]
fn sabotage_signed_cmplt_is_rejected_on_lt_and_on_cmplt_cond_only() {
    let f = failing_keys(AluFault::SignedLt);
    let keys: Vec<_> = f.keys().copied().collect();
    // lt is checked on every op with the adder in subtract mode (op[1] = 1); cond only
    // reads lt on CMPLT (op 7) among the checked ops 6 and 7
    assert_eq!(
        keys,
        vec![
            ("cond", alu_op::CMPLT),
            ("lt", 2),
            ("lt", 3),
            ("lt", 6),
            ("lt", 7),
            ("lt", 10),
            ("lt", 11),
            ("lt", 14),
            ("lt", 15),
        ],
        "{f:?}"
    );
    // signed and unsigned `<` differ exactly when the sign bits differ: 2 * 128 * 128
    assert_eq!(f[&("lt", alu_op::CMPLT)].0, 2 * 128 * 128);
    assert_eq!(f[&("cond", alu_op::CMPLT)].0, 2 * 128 * 128);
    // the result and eq are not touched
    assert!(!keys.iter().any(|k| k.0 == "result" || k.0 == "eq"));
}

// ---------------------------------------------------------------------------------------
// Mutation sweep
// ---------------------------------------------------------------------------------------

#[test]
fn single_cell_mutation_sweep_over_the_lane_alu() {
    let nl = alu_nl(W, None);
    let started = Instant::now();
    let (total, alive) = survivors(&nl, &scan_ok);
    eprintln!(
        "ALU mutants: {total} total, {} killed, survivors {alive:?}, {:?}",
        total - alive.len(),
        started.elapsed()
    );
    assert!(total >= 100, "the sweep must cover the whole ALU: {total}");
    assert!(
        alive.is_empty(),
        "survivors of the single-cell sweep: {alive:?}"
    );
}

// ---------------------------------------------------------------------------------------
// Cell counts, widths
// ---------------------------------------------------------------------------------------

#[test]
fn cell_counts_are_locked() {
    let nl = alu_nl(W, None);
    let flat = nl.flatten().unwrap().stats();
    eprintln!("ig1_lane_alu W=8: {:?}", flat.cell_counts);
    assert_eq!(cell_count(&nl), 167, "ig1_lane_alu cells at W = 8");
    assert_eq!(count_kind(&nl, "DFF_R"), 0, "the ALU is combinational");
    assert_eq!(count_kind(&nl, "MUX2"), 81, "10 per bit + the flag mux");
    assert_eq!(
        count_kind(&nl, "XOR2"),
        32,
        "W conditioning + W xor op + W for the sum adders"
    );
    assert_eq!(
        count_kind(&nl, "CONST_0"),
        1,
        "one constant for the shift ends"
    );
    // 20 cells per bit + (eq tree, lt 1, cond 1, constant 1): the eq tree is a NOR of W
    // bits, which is one cell at W = 4 and a NOT after an OR tree above that
    for (w, total) in [(4usize, 84), (6, 127), (8, 167), (16, 329)] {
        assert_eq!(cell_count(&alu_nl(w, None)), total, "W = {w}");
    }
}

/// A plain restatement of the ALU for the narrow widths, written without the ISA crate (the
/// ISA model is 8-bit only): the same op table, modulo `2^w`.
fn plain(op: u8, a: u64, b: u64, w: usize) -> (u64, bool, bool) {
    let m = (1u64 << w) - 1;
    let h = w / 2;
    let r = match op {
        alu_op::MOV => b,
        alu_op::ADD => a + b,
        alu_op::SUB | alu_op::CMPEQ | alu_op::CMPLT => a.wrapping_sub(b),
        alu_op::AND => a & b,
        alu_op::OR => a | b,
        alu_op::XOR => a ^ b,
        8 | 12 => a << 1,
        9 | 13 => a >> 1,
        10 | 14 => !a,
        _ => ((a << h) | (a >> h)) & m,
    } & m;
    (r, a == b, a < b)
}

#[test]
fn the_alu_is_width_parametric_exhaustive_at_w4_and_w6() {
    for w in [4usize, 6] {
        let nl = alu_nl(w, None);
        assert_valid(&nl);
        let mut sim = HnlSimulator64::new(&nl).unwrap();
        let mut n = 0usize;
        for op in 0..16u64 {
            for a in 0..(1u64 << w) {
                for b in 0..(1u64 << w) {
                    sim.set_input("op", op).unwrap();
                    sim.set_input("a", a).unwrap();
                    sim.set_input("b", b).unwrap();
                    let (r, eq, lt) = plain(op as u8, a, b, w);
                    let got = sim.read_lane("result", 0).unwrap();
                    assert_eq!(got, r, "W {w} op {op} a {a} b {b}");
                    assert_eq!(sim.read_lane("eq", 0).unwrap() == 1, eq);
                    if cond_valid(op as u8) {
                        let want = if op & 1 == 1 { lt } else { eq };
                        assert_eq!(
                            sim.read_lane("cond", 0).unwrap() == 1,
                            want,
                            "W {w} op {op}"
                        );
                    }
                    if lt_valid(op as u8) {
                        assert_eq!(sim.read_lane("lt", 0).unwrap() == 1, lt, "W {w} op {op}");
                    }
                    n += 1;
                }
            }
        }
        assert_eq!(n, 1 << (4 + 2 * w));
    }
}

// ---------------------------------------------------------------------------------------
// Hostile use
// ---------------------------------------------------------------------------------------

#[test]
fn bad_widths_are_build_errors_not_panics() {
    for (opw, aw, bw) in [
        (4, 7, 7),
        (4, 2, 2),
        (4, 0, 0),
        (3, 8, 8),
        (4, 8, 6),
        (5, 8, 8),
    ] {
        let mut b = NetlistBuilder::new("t");
        let op = b.input("op", opw);
        let a: Bus = if aw == 0 {
            Vec::new()
        } else {
            b.input("a", aw)
        };
        let x: Bus = if bw == 0 {
            Vec::new()
        } else {
            b.input("b", bw)
        };
        let o = lane_alu(&mut b, &op, &a, &x, None);
        assert!(o.result.is_empty(), "{opw} {aw} {bw}");
        assert!(b.finish().is_err(), "{opw} {aw} {bw}");
    }
}

#[test]
fn a_tiny_cell_budget_is_an_error_not_a_panic() {
    for max_cells in [0usize, 1, 20, 100, 160] {
        let limits = Limits {
            max_cells,
            ..Limits::default()
        };
        let mut b = NetlistBuilder::with_limits("t", limits);
        let op = b.input("op", 4);
        let a = b.input("a", 8);
        let x = b.input("b", 8);
        let o = lane_alu(&mut b, &op, &a, &x, None);
        b.output_bus("result", &o.result);
        assert!(b.finish().is_err(), "budget {max_cells}");
    }
}

#[test]
fn defining_the_module_twice_reuses_it() {
    let mut b = NetlistBuilder::new("t");
    assert_eq!(lane_alu_module(&mut b, 8), lane_alu_module(&mut b, 8));
    assert_ne!(lane_alu_module(&mut b, 8), lane_alu_module(&mut b, 4));
}

#[test]
fn the_budget_bounds_cover_the_real_counts() {
    // the reservation is `21 W + 16` cells for the ALU: it must cover the real count at
    // every even width, and stay within 15% of it for W >= 8
    for w in (4..=64usize).step_by(2) {
        let real = cell_count(&alu_nl(w, None));
        let bound = 21 * w + 16;
        assert!(real <= bound, "W = {w}: {real} cells > bound {bound}");
        if w >= 8 {
            assert!(
                bound * 100 <= real * 115,
                "W = {w}: bound {bound} is slack vs {real}"
            );
        }
    }
}
