//! # `lane_step`: one definition of what a lane does in one clock
//!
//! ```text
//!   lane_step :  (lane state, done, byte, t, X, Y, F, LANE)  ->  lane state'
//! ```
//!
//! Everything is written against [`hw_proof::BvDomain`], so the same text runs as plain
//! arithmetic on 64 states at once (`Concrete`) and can be bit-blasted (`Symbolic`). The
//! semantics are section 2.3 of `GPU00-ingot-g1.md`; section 2.4 defines the mask.
//!
//! ## The rule in four lines
//!
//! ```text
//!   done_eff = done AND (t != 0)               END freezes the lanes until slot 0 comes round
//!   m_eff    = (t == 0) ? 1 : NOT moff         every group starts all-active
//!   go       = NOT done_eff
//!   write    = go AND m_eff    (registers and c)       mask update = go only
//! ```
//!
//! A register write is **predicated** (needs `m_eff`); the compares, `MSET` and `MNOT` are the
//! mask updates themselves and are not. Every instruction, including a no-op, leaves
//! `m <- m_eff` at least, so slot 0 always re-arms the mask.
//!
//! ## A worked example: S6's `CMPLT r0,r1` then `OUT r2`, lane 0 of group 20 (x = 80)
//!
//! ```text
//!   r0 = 80, r1 = 81, m_eff = 1
//!   CMPLT: m <- 1 AND (80 < 81) = 1       OUT r2: c <- r2[5:0] (lane stays active)
//!   lane 1 (x = 81): m <- 1 AND (81 < 81) = 0, so OUT r2 leaves c alone
//! ```
//!
//! ## Decoding
//!
//! The byte is decoded by bit-level predicates (a *hit* per instruction family), not by a
//! `match`: that is what makes it a circuit. [`crate::opcodes::decode`] is an independent
//! plain decoder; a test checks the two agree on all 256 bytes.

use crate::error::IsaError;
use crate::opcodes::{END_BYTE, LANES, MNOT_BYTE, MSET_BYTE, REGS, SLOTS};
use crate::state::{expect_width, ArrayInputs, ArrayState, LaneInputs, LaneState};
use hw_proof::BvDomain;

/// `v[hi:lo] == value` as a 1-bit value.
fn field_is<D: BvDomain>(d: &mut D, v: &D::V, hi: usize, lo: usize, value: u128) -> D::V {
    let s = d.slice(v, hi, lo);
    let c = d.constant(hi - lo + 1, value);
    d.eq(&s, &c)
}

/// Register `idx` (2 bits) of `regs`, by a mux tree.
fn read_reg<D: BvDomain>(d: &mut D, regs: &[D::V; REGS], idx: &D::V) -> D::V {
    let b0 = d.bit(idx, 0);
    let b1 = d.bit(idx, 1);
    let lo = d.mux(&b0, &regs[1], &regs[0]);
    let hi = d.mux(&b0, &regs[3], &regs[2]);
    d.mux(&b1, &hi, &lo)
}

/// A 4-way select on the 2-bit field `sel`: `0 -> v0 .. 3 -> v3`.
fn select4<D: BvDomain>(d: &mut D, sel: &D::V, v: [&D::V; 4]) -> D::V {
    let b0 = d.bit(sel, 0);
    let b1 = d.bit(sel, 1);
    let lo = d.mux(&b0, v[1], v[0]);
    let hi = d.mux(&b0, v[3], v[2]);
    d.mux(&b1, &hi, &lo)
}

/// The slot-0 view of the shared flops: `(t == 0, done_eff)` as 1-bit values.
fn slot_zero_and_done_eff<D: BvDomain>(d: &mut D, done: &D::V, t: &D::V) -> (D::V, D::V) {
    let t0 = field_is(d, t, 3, 0, 0);
    let not_t0 = d.not(&t0);
    let done_eff = d.and(done, &not_t0);
    (t0, done_eff)
}

/// The next value of `done`: `done_eff OR (byte == END)`.
///
/// `done` is cleared by slot 0 (the instruction at slot 0 runs, so an `END` there sets it
/// again) and is otherwise sticky.
pub fn done_step<D: BvDomain>(
    d: &mut D,
    done: &D::V,
    t: &D::V,
    byte: &D::V,
) -> Result<D::V, IsaError> {
    expect_width(d, "done", done, 1)?;
    expect_width(d, "t", t, 4)?;
    expect_width(d, "byte", byte, 8)?;
    let (_, done_eff) = slot_zero_and_done_eff(d, done, t);
    let end = field_is(d, byte, 7, 0, u128::from(END_BYTE));
    let next = d.or(&done_eff, &end);
    finish(d, next)
}

/// Read the domain's sticky fault after a build.
fn finish<D: BvDomain, T>(d: &D, out: T) -> Result<T, IsaError> {
    match d.fault() {
        Some(f) => Err(IsaError::Domain(f.clone())),
        None => Ok(out),
    }
}

/// One clock of one lane. `done` is the shared flop (1 bit). See the module documentation.
pub fn lane_step<D: BvDomain>(
    d: &mut D,
    s: &LaneState<D::V>,
    done: &D::V,
    inp: &LaneInputs<D::V>,
) -> Result<LaneState<D::V>, IsaError> {
    s.check(d)?;
    inp.check(d)?;
    expect_width(d, "done", done, 1)?;

    let b = &inp.byte;
    let one1 = d.constant(1, 1);
    let zero1 = d.constant(1, 0);

    // ---- the shared view: slot 0 and the freeze
    let (t0, done_eff) = slot_zero_and_done_eff(d, done, &inp.t);
    let go = d.not(&done_eff);
    let m_stored = d.not(&s.moff);
    let m_eff = d.or(&t0, &m_stored); // section 2.4: m_eff = 1 at slot 0
    let live = d.and(&m_eff, &go); // a predicated write happens only when live

    // ---- decode (section 2.2)
    let b7 = d.bit(b, 7);
    let b6 = d.bit(b, 6);
    let b5 = d.bit(b, 5);
    let b4 = d.bit(b, 4);
    let two = d.not(&b7); // 0 ooo dd ss
    let ldi = field_is(d, b, 7, 6, 0b10);
    let unary = field_is(d, b, 7, 4, 0xC);
    let rds = field_is(d, b, 7, 4, 0xD);
    let out = field_is(d, b, 7, 2, 0b11_1000);
    let mset = field_is(d, b, 7, 0, u128::from(MSET_BYTE));
    let mnot = field_is(d, b, 7, 0, u128::from(MNOT_BYTE));
    let op3 = d.slice(b, 6, 4);
    let is_op = |d: &mut D, n: u128| {
        let c = d.constant(3, n);
        let e = d.eq(&op3, &c);
        d.and(&two, &e)
    };
    let (h_mov, h_add, h_sub) = (is_op(d, 0), is_op(d, 1), is_op(d, 2));
    let (h_and, h_or, h_xor) = (is_op(d, 3), is_op(d, 4), is_op(d, 5));
    let b65 = d.and(&b6, &b5);
    let is_cmp = d.and(&two, &b65); // ops 6 and 7

    // ---- operands: rd is bits [5:4] for LDI and [3:2] otherwise; rs is always [1:0]
    let rd_ldi = d.slice(b, 5, 4);
    let rd_std = d.slice(b, 3, 2);
    let rd = d.mux(&ldi, &rd_ldi, &rd_std);
    let rs = d.slice(b, 1, 0);
    let a = read_reg(d, &s.r, &rd);
    let bv = read_reg(d, &s.r, &rs);

    // ---- the result mux (one family at a time; the families are mutually exclusive)
    let zero8 = d.constant(8, 0);
    let mut res = zero8;
    let sum = d.add(&a, &bv);
    let diff = d.sub(&a, &bv);
    let and_v = d.and(&a, &bv);
    let or_v = d.or(&a, &bv);
    let xor_v = d.xor(&a, &bv);
    for (hit, val) in [
        (&h_mov, &bv),
        (&h_add, &sum),
        (&h_sub, &diff),
        (&h_and, &and_v),
        (&h_or, &or_v),
        (&h_xor, &xor_v),
    ] {
        res = d.mux(hit, val, &res);
    }
    // LDI: zero-extended imm4
    let imm = d.slice(b, 3, 0);
    let z4 = d.constant(4, 0);
    let ldi_v = d.concat(&z4, &imm);
    res = d.mux(&ldi, &ldi_v, &res);
    // unary: SHL SHR NOT SWP, selected by kk = b[1:0]
    let low7 = d.slice(&a, 6, 0);
    let high7 = d.slice(&a, 7, 1);
    let lo4 = d.slice(&a, 3, 0);
    let hi4 = d.slice(&a, 7, 4);
    let shl = d.concat(&low7, &zero1);
    let shr = d.concat(&zero1, &high7);
    let not_a = d.not(&a);
    let swp = d.concat(&lo4, &hi4);
    let un_v = select4(d, &rs, [&shl, &shr, &not_a, &swp]);
    res = d.mux(&unary, &un_v, &res);
    // RDS: X Y F LANE, selected by b[1:0]
    let rds_v = select4(d, &rs, [&inp.x, &inp.y, &inp.f, &inp.lane]);
    res = d.mux(&rds, &rds_v, &res);

    // ---- register writes (predicated)
    let not_cmp = d.not(&is_cmp);
    let two_wr = d.and(&two, &not_cmp);
    let we_a = d.or(&two_wr, &ldi);
    let we_b = d.or(&unary, &rds);
    let we = d.or(&we_a, &we_b);
    let wr = d.and(&we, &live);
    let mut r_next = s.r.clone();
    for (i, slot) in r_next.iter_mut().enumerate().take(REGS) {
        let sel = field_is(d, &rd, 1, 0, i as u128);
        let en = d.and(&wr, &sel);
        *slot = d.mux(&en, &res, &s.r[i]);
    }

    // ---- OUT: c <- rs[5:0], predicated
    let out_en = d.and(&out, &live);
    let colour = d.slice(&bv, 5, 0);
    let c_next = d.mux(&out_en, &colour, &s.c);

    // ---- the mask: CMPEQ / CMPLT AND into it; MSET sets; MNOT complements m_eff
    let c_eq = d.eq(&a, &bv);
    let c_lt = d.ult(&a, &bv);
    let cond = d.mux(&b4, &c_lt, &c_eq); // op 6 = 110 (EQ, b4 = 0), op 7 = 111 (LT, b4 = 1)
    let narrowed = d.and(&m_eff, &cond);
    let not_m_eff = d.not(&m_eff);
    let mut m_new = m_eff.clone();
    m_new = d.mux(&is_cmp, &narrowed, &m_new);
    m_new = d.mux(&mset, &one1, &m_new);
    m_new = d.mux(&mnot, &not_m_eff, &m_new);
    let moff_new = d.not(&m_new);
    let moff_next = d.mux(&go, &moff_new, &s.moff);

    // ---- the display copy: loaded from the D input of c at slot 15, whatever `done` says
    let t15 = field_is(d, &inp.t, 3, 0, (SLOTS - 1) as u128);
    let d_next = d.mux(&t15, &c_next, &s.d);

    finish(
        d,
        LaneState {
            r: r_next,
            moff: moff_next,
            c: c_next,
            d: d_next,
        },
    )
}

/// One clock of the whole array: four lanes fed `X = 4*g + k` and `LANE = k`, plus `done`.
pub fn array_step<D: BvDomain>(
    d: &mut D,
    s: &ArrayState<D::V>,
    inp: &ArrayInputs<D::V>,
) -> Result<ArrayState<D::V>, IsaError> {
    expect_width(d, "g", &inp.g, 6)?;
    let mut failure = None;
    let lanes: [LaneState<D::V>; LANES] = std::array::from_fn(|k| {
        let k2 = d.constant(2, k as u128);
        let x = d.concat(&inp.g, &k2); // 4*g + k: g above a 2-bit k
        let lane_id = d.constant(8, k as u128);
        let li = LaneInputs {
            byte: inp.byte.clone(),
            t: inp.t.clone(),
            x,
            y: inp.y.clone(),
            f: inp.f.clone(),
            lane: lane_id,
        };
        lane_step(d, &s.lanes[k], &s.done, &li).unwrap_or_else(|e| {
            failure.get_or_insert(e);
            s.lanes[k].clone()
        })
    });
    if let Some(e) = failure {
        return Err(e);
    }
    let done = done_step(d, &s.done, &inp.t, &inp.byte)?;
    Ok(ArrayState { lanes, done })
}
