//! # The Ingot-4 ALU, as PF46 section 6.4 states it
//!
//! This file is the **specification** of the ALU, and it is hashed (`include_str!`) into the
//! `spec` field of the receipt, so changing a word of it regenerates the rows. It is written
//! from the PF46 operation table and does **not** look at the netlist builder
//! (`ingot4_netlist::alu`): the netlist routes one shared ripple adder through operand
//! conditioning and an AND-OR result mux; this file does arithmetic on 5-bit integers and
//! picks the answer with a chain of `op == k` multiplexers. Two different shapes of the same
//! table is the point: a bug in one is unlikely to be the same bug in the other.
//!
//! ```text
//!  op  name    result                cy_out
//!  --  ------  --------------------  ------------------------------
//!   0  HOLD    a                     cy
//!   1  PASS_B  b                     cy
//!   2  ADD     a + b + cy            carry out of bit 3
//!   3  SUB     a + ~b + ~cy          1 = no borrow     (= a - b - cy mod 16)
//!   4  IAC     a + 1                 1 when a == 15
//!   5  CMA     ~a                    cy
//!   6  CLC     a                     0
//!   7  CMC     a                     ~cy
//!   8  TCC     {0,0,0,cy}            0
//!   9  CLB     0                     0
//!  10  RAL     {a2,a1,a0,cy}         a3
//!  11  RAR     {cy,a3,a2,a1}         a0
//!  12  TCS     9 + cy                0
//! 13-15 reserved: behave as HOLD
//! ```
//!
//! ## Two forms
//!
//! [`AluSpec`] is written once against `BvDomain`, so the same text runs as AIG edges (the SAT
//! miter) and as 64-lane words (the enumeration). [`alu_native`] is a second spelling in plain
//! `u64` arithmetic that never touches `BvDomain`; enumeration compares the two on every input,
//! which is what lets the receipt say `domain: full` (VER18 7.5).
//!
//! Ports, in order. Inputs: `op[4]`, `a[4]`, `b[4]`, `cy`. Outputs: `result[4]`, `cy_out`.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// How many op codes mean something; the rest are reserved and behave as HOLD.
pub const OPS: u8 = 13;

/// The ALU specification. `flip_carry_of` exists only so a test can hand the engine a
/// **deliberately wrong** specification (one op's carry inverted); the committed claim uses
/// `None`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AluSpec {
    /// When `Some(k)`, the carry-out of op `k` is inverted.
    pub flip_carry_of: Option<u8>,
}

/// `{carry, result}` as one 5-bit value: the carry is bit 4.
fn pack<D: BvDomain>(d: &mut D, carry: &D::V, result: &D::V) -> D::V {
    d.concat(carry, result)
}

impl Spec for AluSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (op, a, b, cy) = (&io.inputs[0], &io.inputs[1], &io.inputs[2], &io.inputs[3]);
        let zero1 = d.constant(1, 0);
        // Everything arithmetic happens in 5 bits so bit 4 *is* the carry.
        let a5 = d.concat(&zero1, a);
        let b5 = d.concat(&zero1, b);
        let zero4 = d.constant(4, 0);
        let cy5 = d.concat(&zero4, cy);
        let ncy = d.not(cy);

        // ADD: the integer sum.
        let t = d.add(&a5, &b5);
        let add = d.add(&t, &cy5);

        // SUB: PF46 says ACC + ~Rn + ~CY, and a + ~b + ~cy = a - b - cy (mod 16), so the
        // incoming borrow is CY itself (CY = 0: plain a - b, as in the PF46 worked example).
        // The carry-out is "no borrow", written with a comparison rather than the netlist's
        // inverted-operand adder.
        let borrow5 = d.concat(&zero4, cy);
        let b_plus = d.add(&b5, &borrow5);
        let diff = d.sub(&a5, &b_plus);
        let diff4 = d.slice(&diff, 3, 0);
        let lt = d.ult(&a5, &b_plus);
        let no_borrow = d.not(&lt);
        let sub = pack(d, &no_borrow, &diff4);

        // IAC: a + 1, carry when a was 15.
        let one5 = d.constant(5, 1);
        let inc = d.add(&a5, &one5);
        let inc4 = d.slice(&inc, 3, 0);
        let fifteen = d.constant(4, 15);
        let was15 = d.eq(a, &fifteen);
        let iac = pack(d, &was15, &inc4);

        let cma_r = d.not(a);
        let a_lo3 = d.slice(a, 2, 0);
        let ral_r = d.concat(&a_lo3, cy);
        let a_hi3 = d.slice(a, 3, 1);
        let rar_r = d.concat(cy, &a_hi3);
        let a3 = d.bit(a, 3);
        let a0 = d.bit(a, 0);
        let zero3 = d.constant(3, 0);
        let tcc_r = d.concat(&zero3, cy);
        let nine = d.constant(4, 9);
        let cy4 = d.concat(&zero3, cy);
        let tcs_r = d.add(&nine, &cy4);

        let cands: Vec<(u8, D::V)> = vec![
            (1, pack(d, cy, b)),
            (2, add),
            (3, sub),
            (4, iac),
            (5, pack(d, cy, &cma_r)),
            (6, pack(d, &zero1, a)),
            (7, pack(d, &ncy, a)),
            (8, pack(d, &zero1, &tcc_r)),
            (9, pack(d, &zero1, &zero4)),
            (10, pack(d, &a3, &ral_r)),
            (11, pack(d, &a0, &rar_r)),
            (12, pack(d, &zero1, &tcs_r)),
        ];
        // HOLD is the default (and the answer for the reserved codes 13 to 15).
        let mut value = pack(d, cy, a);
        for (k, cand) in cands {
            let cand = if self.flip_carry_of == Some(k) {
                let c = d.bit(&cand, 4);
                let nc = d.not(&c);
                let r = d.slice(&cand, 3, 0);
                pack(d, &nc, &r)
            } else {
                cand
            };
            let kk = d.constant(4, u128::from(k));
            let hit = d.eq(op, &kk);
            value = d.mux(&hit, &cand, &value);
        }
        let result = d.slice(&value, 3, 0);
        let carry = d.bit(&value, 4);
        SpecOut {
            outputs: vec![result, carry],
            next: None,
        }
    }
}

/// `(result, cy_out)` for one op, in plain integers. `a`, `b` are nibbles, `cy` is 0 or 1.
pub fn alu_model(op: u64, a: u64, b: u64, cy: u64) -> (u64, u64) {
    match op {
        1 => (b, cy),
        2 => {
            let t = a + b + cy;
            (t & 15, t >> 4)
        }
        3 => {
            // a + ~b + ~cy: the carry is 1 exactly when no borrow was needed.
            let t = a + (15 - b) + (1 - cy);
            (t & 15, t >> 4)
        }
        4 => ((a + 1) & 15, u64::from(a == 15)),
        5 => (!a & 15, cy),
        6 => (a, 0),
        7 => (a, 1 - cy),
        8 => (cy, 0),
        9 => (0, 0),
        10 => (((a << 1) | cy) & 15, a >> 3),
        11 => ((a >> 1) | (cy << 3), a & 1),
        12 => ((9 + cy) & 15, 0),
        // HOLD, and the reserved codes 13 to 15.
        _ => (a, cy),
    }
}

/// The native-integer form of the ALU specification (VER18 7.5).
pub fn alu_native(io: &NativeIo) -> NativeOut {
    let (op, a, b, cy) = (
        io.inputs[0] & 15,
        io.inputs[1] & 15,
        io.inputs[2] & 15,
        io.inputs[3] & 1,
    );
    let (result, carry) = alu_model(op, a, b, cy);
    NativeOut {
        outputs: vec![result, carry],
        next: 0,
    }
}
