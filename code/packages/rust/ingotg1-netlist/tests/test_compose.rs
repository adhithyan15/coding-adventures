//! The composition check: the real decoder wired to the real mask unit, compared with the
//! ISA model (`ingotg1_isa::concrete::step_cases`, i.e. `lane_step` and `done_step`).
//!
//! Until now the decoder was checked against a table written from the same `Instr` predicates
//! the generator uses, and the mask unit against the model with hand-made class lines. This
//! test closes the gap: the only thing wired between them is the netlist.
//!
//! ```text
//!   byte(ir) ----> decode(go) ---> we out cmp mset mnot end, rd
//!   done, start -> done_gate --go--^                 |
//!   cond, moff ----------------> lane_mask <---------+--> moff', wr_en, out_en
//!                                 done_next(end) --> done'
//! ```
//!
//! Inputs enumerated exhaustively: byte (8) x done x start x moff x cond = 2^12 = 4096
//! vectors, `t = 0` when `start` is 1 and a fixed non-zero `t` otherwise. For each vector the
//! model runs under several register sets and both `c` values (0 and 0x3F). `cond` is an input
//! of the netlist (the lane datapath that produces it is a later slice), so for a compare byte
//! the model is given only register sets whose compare outcome equals `cond`; the vectors
//! where no register set can produce that `cond` (`rd == rs`: `CMPEQ` is always true and
//! `CMPLT` always false) cannot occur in hardware and are skipped, and counted.
//!
//! Compared: `moff'`, `done'`, which register is written (and that no other one is), and
//! whether `c` is written. A write that leaves the value unchanged under every register set
//! (`MOV r,r`, `AND r,r`, `OR r,r`) is invisible to the model and is accepted only for those.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::{Bus, NetlistBuilder, Sig};
use ingotg1_isa::concrete::step_cases;
use ingotg1_isa::opcodes::{decode as isa_decode, Instr, Op2};
use ingotg1_isa::state::{ArrayScalar, Clock};
use ingotg1_netlist::{decode, done_gate, done_next, lane_mask, Decoded, MaskInputs};

const INS: [(&str, u32); 5] = [
    ("byte", 8),
    ("done", 1),
    ("start", 1),
    ("moff", 1),
    ("cond", 1),
];
const OUTS: [(&str, u32); 5] = [
    ("moff_next", 1),
    ("done_next", 1),
    ("rd", 2),
    ("wr_en", 1),
    ("out_en", 1),
];

const T_NONZERO: u8 = 5;
const REG_SETS: [[u8; 4]; 5] = [
    [0x00, 0x01, 0x02, 0x03],
    [0xAA, 0x55, 0x0F, 0xF0],
    [0x81, 0x7E, 0x12, 0x34],
    [0xFF, 0x80, 0x01, 0x7F],
    [0x3F, 0x00, 0x40, 0xC1],
];

fn compose_nl(wrong: impl FnOnce(&mut NetlistBuilder, &Bus, Decoded) -> Decoded) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let byte = b.input("byte", 8);
    let done = b.input_bit("done");
    let start = b.input_bit("start");
    let moff = b.input_bit("moff");
    let cond = b.input_bit("cond");
    let g = done_gate(&mut b, done, start, None);
    let d = decode(&mut b, &byte, g.go);
    let d = wrong(&mut b, &byte, d);
    let dn = done_next(&mut b, &g, d.end, None);
    let l = lane_mask(
        &mut b,
        &g,
        &MaskInputs {
            moff,
            we: d.we,
            out: d.out,
            cmp: d.cmp,
            cond,
            mset: d.mset,
            mnot: d.mnot,
        },
        None,
    );
    b.output_sig("moff_next", l.moff_next);
    b.output_sig("done_next", dn);
    b.output_bus("rd", &d.rd);
    b.output_sig("wr_en", l.wr_en);
    b.output_sig("out_en", l.out_en);
    b.finish().expect("build")
}

/// The compare outcome of `byte` on register set `r` (only meaningful for a compare byte).
fn compare(byte: u8, r: &[u8; 4]) -> Option<bool> {
    match isa_decode(byte) {
        Instr::Two {
            op: Op2::CmpEq,
            rd,
            rs,
        } => Some(r[usize::from(rd)] == r[usize::from(rs)]),
        Instr::Two {
            op: Op2::CmpLt,
            rd,
            rs,
        } => Some(r[usize::from(rd)] < r[usize::from(rs)]),
        _ => None,
    }
}

/// Register sets to run the model with; empty when `cond` cannot occur for this byte.
fn sets_for(byte: u8, cond: bool) -> Vec<[u8; 4]> {
    let mut sets: Vec<[u8; 4]> = REG_SETS.to_vec();
    if let Instr::Two { op, rs, .. } = isa_decode(byte) {
        if op.is_compare() {
            // synthetic sets with a known outcome: rd = 0, rs = 1 (lt true, eq false) or 0
            let mut s = [0u8; 4];
            s[usize::from(rs)] = u8::from(cond ^ (op == Op2::CmpEq));
            sets.push(s);
            sets.retain(|r| compare(byte, r) == Some(cond));
        }
    }
    sets
}

struct Expect {
    moff_next: bool,
    done_next: bool,
    /// the register written, if the model saw one change
    written: Option<u8>,
    c_written: bool,
}

/// Run the model for one vector; `None` when the vector cannot occur.
fn model(byte: u8, done: bool, start: bool, moff: bool, cond: bool) -> Option<Expect> {
    let sets = sets_for(byte, cond);
    if sets.is_empty() {
        return None;
    }
    let t = if start { 0 } else { T_NONZERO };
    let mut cases: Vec<(ArrayScalar, Clock)> = Vec::new();
    for r in &sets {
        for c in [0u8, 0x3F] {
            let mut s = ArrayScalar::default();
            s.lanes[0].r = *r;
            s.lanes[0].moff = moff;
            s.lanes[0].c = c;
            s.done = done;
            cases.push((
                s,
                Clock {
                    byte,
                    t,
                    g: 0,
                    y: 0,
                    f: 0,
                },
            ));
        }
    }
    let after = step_cases(&cases).expect("model");
    let first = after[0].lanes[0];
    let mut written = None;
    let mut c_written = false;
    for ((before, _), a) in cases.iter().zip(&after) {
        // the mask and done do not depend on the register set or c
        assert_eq!(a.lanes[0].moff, first.moff);
        assert_eq!(a.done, after[0].done);
        for i in 0..4 {
            if a.lanes[0].r[i] != before.lanes[0].r[i] {
                assert!(
                    written.is_none() || written == Some(i as u8),
                    "two registers"
                );
                written = Some(i as u8);
            }
        }
        c_written |= a.lanes[0].c != before.lanes[0].c;
    }
    Some(Expect {
        moff_next: first.moff,
        done_next: after[0].done,
        written,
        c_written,
    })
}

/// Compare the composition with the model over the whole 2^12 space. Returns
/// `(enumerated, compared, skipped)`.
fn compose_check(nl: &Netlist) -> Result<(usize, usize, usize), String> {
    let seen = observe(nl, &INS, &OUTS);
    let (mut compared, mut skipped) = (0, 0);
    for (v, o) in &seen {
        let (byte, done, start, moff, cond) =
            (v[0] as u8, v[1] == 1, v[2] == 1, v[3] == 1, v[4] == 1);
        let Some(e) = model(byte, done, start, moff, cond) else {
            skipped += 1;
            continue;
        };
        compared += 1;
        let (m_next, d_next, rd, wr, out) =
            (o[0] == 1, o[1] == 1, o[2] as u8, o[3] == 1, o[4] == 1);
        let ctx = format!("byte {byte:#04x} done {done} start {start} moff {moff} cond {cond}");
        let bad = |what: &str| Err(format!("mismatch: {what}: {ctx}"));
        if m_next != e.moff_next {
            return bad("moff_next");
        }
        if d_next != e.done_next {
            return bad("done_next");
        }
        if out != e.c_written {
            return bad("out_en vs c written");
        }
        match e.written {
            Some(i) => {
                if !wr || rd != i {
                    return bad("wr_en/rd vs register written");
                }
            }
            None => {
                // an invisible write is allowed only for MOV/AND/OR with rd == rs
                let invisible_ok = matches!(
                    isa_decode(byte),
                    Instr::Two { op: Op2::Mov | Op2::And | Op2::Or, rd, rs } if rd == rs
                );
                if wr && !invisible_ok {
                    return bad("wr_en with no register written");
                }
            }
        }
    }
    Ok((seen.len(), compared, skipped))
}

#[test]
fn the_decoder_wired_to_the_mask_unit_equals_the_isa_model() {
    let nl = compose_nl(|_, _, d| d);
    assert_valid(&nl);
    let (n, compared, skipped) = compose_check(&nl).expect("composition equals the ISA model");
    assert_eq!(n, 1 << 12, "enumerated count must equal 2^inputs");
    assert_eq!(compared + skipped, n);
    // 8 compare bytes have rd == rs (4 per op); each has one cond value no register set can
    // produce (CMPEQ r,r is never false, CMPLT r,r never true); x done x start x moff
    assert_eq!(
        skipped,
        8 * 8,
        "only the impossible cond values are skipped"
    );
}

fn expect_composition_caught(nl: &Netlist, what: &str) {
    let e = compose_check(nl).expect_err(&format!("{what} must be caught"));
    assert!(e.starts_with("mismatch:"), "{what}: {e}");
}

#[test]
fn vacuity_a_wrong_decoder_line_fails_the_composition() {
    // a compare byte (0x60) is also flagged as a register write
    let bad = compose_nl(|b, byte, mut d| {
        let lits: Vec<Sig> = (0..8)
            .map(|k| {
                if (0x60u8 >> k) & 1 == 1 {
                    byte[k]
                } else {
                    b.not(byte[k])
                }
            })
            .collect();
        let hit = b.and_n(&lits);
        d.we = b.or(d.we, hit);
        d
    });
    expect_composition_caught(&bad, "a wrong `we` predicate");
}

#[test]
fn vacuity_swapped_mset_and_mnot_lines_fail_the_composition() {
    let bad = compose_nl(|_, _, mut d| {
        std::mem::swap(&mut d.mset, &mut d.mnot);
        d
    });
    expect_composition_caught(&bad, "swapped MSET/MNOT");
}

#[test]
fn vacuity_a_wrong_rd_field_fails_the_composition() {
    let bad = compose_nl(|b, byte, mut d| {
        // LDI would read rd from bits 3:2 like everything else
        d.rd = vec![byte[2], byte[3]];
        let _ = b;
        d
    });
    expect_composition_caught(&bad, "a wrong rd field");
}

#[test]
fn vacuity_end_not_decoded_fails_the_composition() {
    let bad = compose_nl(|b, _, mut d| {
        d.end = b.konst(false);
        d
    });
    expect_composition_caught(&bad, "END not decoded");
}
