//! # The Ingot-G1 lane ALU, as GPU00 section 2.3 states it (obligation P1)
//!
//! This file is the **specification** of `ig1_lane_alu_w8`, and it is hashed (`include_str!`)
//! into the `spec` field of the receipt, so changing a word of it regenerates the rows. It is
//! written from the instruction table of GPU00 section 2.3 and does **not** read the netlist
//! builder (`ingotg1_netlist::lane_alu`): the netlist routes one shared ripple adder through
//! operand conditioning and a tree of ten `MUX2` per bit; this file does arithmetic on nine-bit
//! integers and picks the answer with a chain of `op == k` multiplexers. Two different shapes
//! of one table is the point: a bug in one is unlikely to be the same bug in the other.
//!
//! ```text
//!  op   name    result r                       op   name   result r
//!  --   ------  -----------------------------  ---  -----  -----------------------------
//!   0   MOV     b                               8   SHL    (a << 1) mod 256
//!   1   ADD     a + b          (mod 256)        9   SHR    a >> 1, logical
//!   2   SUB     a - b          (mod 256)       10   NOT    NOT a
//!   3   AND     a AND b                        11   SWP    {a[3:0], a[7:4]}
//!   4   OR      a OR b                       12-15  the four unary ops again (bit 2 ignored
//!   5   XOR     a XOR b                              when bit 3 is set): 12 = SHL .. 15 = SWP
//!   6   CMPEQ   a - b    (not an ISA result: the lane never writes it)
//!   7   CMPLT   a - b    (ditto)
//! ```
//!
//! The lane emits 12..=15 for the unary instructions and never 8..=11 (`ig1_lane_alu` module
//! header); the claim covers **all sixteen codes** anyway, because a block proof must not depend
//! on how its caller happens to wire the port.
//!
//! ## The flags
//!
//! ```text
//!   eq   = (a == b)                              every op
//!   lt   = a < b unsigned, when op[1] = 1 (the adder is in subtract mode: ops 2, 3, 6, 7, 10, 11,
//!          14, 15); when op[1] = 0 the shared adder is adding, and the flag is the
//!          complement of its carry-out: lt = NOT carry(a + b)
//!   cond = op[0] ? lt : eq                       the compare result the mask unit reads
//! ```
//!
//! The one place this file is **not** independent of the module is `lt` when `op[1] = 0`: the
//! module documents that the flag means `a < b` only in subtract mode, so outside it the only
//! statement to be made is the circuit's own ("complement of the adder's carry"). The lane never
//! reads `lt` or `cond` outside `CMPEQ` and `CMPLT` (op 6 and 7, where `op[1] = 1`), and the lane
//! claims (`pipe_spec`, `mask_spec`) check that against `lane_step`. Stating the don't-care
//! region exactly, instead of restricting the claim to `op[1] = 1`, is what lets the enumeration
//! say `domain: full` over all 2^20 inputs.
//!
//! ## Two forms
//!
//! [`AluSpec`] is written once against `BvDomain`, so the same text runs as AIG edges (the SAT
//! miter) and as 64-lane words (the enumeration). [`alu_native`] is a second spelling in plain
//! `u64` arithmetic that never touches `BvDomain`; enumeration compares the two on every input,
//! which is what lets the receipt say `domain: full` (VER18 7.5).
//!
//! Ports, in order. Inputs: `op[4]`, `a[8]`, `b[8]`. Outputs: `result[8]`, `eq`, `lt`, `cond`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The datapath width this file is written for.
pub const W: usize = 8;

/// The ALU specification at `W = 8`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AluSpec;

/// The candidate result of op `k` (0..=15), in the domain.
fn candidate<D: BvDomain>(d: &mut D, k: u8, a: &D::V, b: &D::V) -> D::V {
    // The unary codes 12..=15 are the codes 8..=11 again.
    let k = if k >= 12 { k - 4 } else { k };
    match k {
        0 => b.clone(),
        1 => d.add(a, b),
        // 2, 6 and 7 are all a - b.
        2 | 6 | 7 => d.sub(a, b),
        3 => d.and(a, b),
        4 => d.or(a, b),
        5 => d.xor(a, b),
        8 => {
            let low7 = d.slice(a, 6, 0);
            let zero = d.constant(1, 0);
            d.concat(&low7, &zero)
        }
        9 => {
            let high7 = d.slice(a, 7, 1);
            let zero = d.constant(1, 0);
            d.concat(&zero, &high7)
        }
        10 => d.not(a),
        _ => {
            // 11: swap the nibbles.
            let lo = d.slice(a, 3, 0);
            let hi = d.slice(a, 7, 4);
            d.concat(&lo, &hi)
        }
    }
}

impl Spec for AluSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (op, a, b) = (&io.inputs[0], &io.inputs[1], &io.inputs[2]);
        // The result: a chain of `op == k` multiplexers over the table, op 0 as the default.
        let mut result = candidate(d, 0, a, b);
        for k in 1..16u8 {
            let kk = d.constant(4, u128::from(k));
            let hit = d.eq(op, &kk);
            let cand = candidate(d, k, a, b);
            result = d.mux(&hit, &cand, &result);
        }
        let eq = d.eq(a, b);
        // lt: a real comparison in subtract mode, the complement of the nine-bit carry otherwise.
        let sub = d.bit(op, 1);
        let ult = d.ult(a, b);
        let zero1 = d.constant(1, 0);
        let a9 = d.concat(&zero1, a);
        let b9 = d.concat(&zero1, b);
        let wide = d.add(&a9, &b9);
        let carry = d.bit(&wide, 8);
        let no_carry = d.not(&carry);
        let lt = d.mux(&sub, &ult, &no_carry);
        let op0 = d.bit(op, 0);
        let cond = d.mux(&op0, &lt, &eq);
        SpecOut {
            outputs: vec![result, eq, lt, cond],
            next: None,
        }
    }
}

/// `(result, eq, lt, cond)` for one `(op, a, b)` in plain integers (`a`, `b` are bytes).
pub fn alu_model(op: u64, a: u64, b: u64) -> (u64, u64, u64, u64) {
    let result = match op {
        0 => b,
        1 => (a + b) & 255,
        2 | 6 | 7 => a.wrapping_sub(b) & 255,
        3 => a & b,
        4 => a | b,
        5 => a ^ b,
        8 | 12 => (a << 1) & 255,
        9 | 13 => a >> 1,
        10 | 14 => !a & 255,
        _ => ((a & 15) << 4) | (a >> 4),
    };
    let eq = u64::from(a == b);
    let lt = if (op >> 1) & 1 == 1 {
        u64::from(a < b)
    } else {
        u64::from(a + b < 256)
    };
    let cond = if op & 1 == 1 { lt } else { eq };
    (result, eq, lt, cond)
}

/// The native-integer form of the ALU specification (VER18 7.5).
pub fn alu_native(io: &NativeIo) -> NativeOut {
    let (op, a, b) = (io.inputs[0] & 15, io.inputs[1] & 255, io.inputs[2] & 255);
    let (result, eq, lt, cond) = alu_model(op, a, b);
    NativeOut {
        outputs: vec![result, eq, lt, cond],
        next: 0,
    }
}
