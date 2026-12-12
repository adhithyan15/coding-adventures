//! The Ingot-4 ALU: every datapath operation of the 21-opcode ISA in one
//! 4-bit block.
//!
//! # What the ALU is for
//!
//! The ALU sees two nibbles and the carry flag and produces a **result nibble**
//! (which the accumulator may latch) and a **new carry** (which the carry flop
//! may latch).  *Whether* they are latched is the decoder's decision
//! (`acc_we`, `cy_we`); the ALU always computes both.
//!
//! * `a`  is the accumulator.
//! * `b`  is the second operand: register `Rn`, or the immediate nibble of
//!   `LDM`/`BBL` (the caller muxes it in; the decoder's `b_imm` says which).
//! * `cy` is the carry flop.
//!
//! # The op encoding
//!
//! A 4-bit `op` selects the operation.  Codes 13..=15 are **reserved and behave
//! as `HOLD`** (a defined, inert behaviour for a hostile or glitched op bus).
//!
//! ```text
//!  op  name    result                cy_out      used by
//!  --  ------  --------------------  ----------  ---------------------------
//!   0  HOLD    a                     cy          NOP, JCN, FIM, ... (no write)
//!   1  PASS_B  b                     cy          LDM, LD, XCH, BBL
//!   2  ADD     a + b + cy            carry out   ADD
//!   3  SUB     a + ~b + ~cy          carry out   SUB   (cy_out 1 = no borrow)
//!   4  IAC     a + 1                 a == 15     IAC
//!   5  CMA     ~a                    cy          CMA
//!   6  CLC     a                     0           CLC
//!   7  CMC     a                     ~cy         CMC
//!   8  TCC     {0,0,0,cy}            0           TCC
//!   9  CLB     0                     0           CLB
//!  10  RAL     {a2,a1,a0,cy}         a3          RAL  (rotate left through cy)
//!  11  RAR     {cy,a3,a2,a1}         a0          RAR  (rotate right through cy)
//!  12  TCS     9 + cy = {1,0,cy,~cy} 0           TCS
//! 13-15 (reserved: same as HOLD)
//! ```
//!
//! # How it is built
//!
//! One ripple adder serves `ADD`, `SUB` and `IAC` through *operand
//! conditioning*:
//!
//! ```text
//!             ADD        SUB          IAC
//!  adder A    a          a            a
//!  adder B    b          ~b           0
//!  carry-in   cy         ~cy          1
//! ```
//!
//! `SUB` is two's-complement subtraction with an inverted carry: `a - b - borrow
//! = a + ~b + (1 - borrow)`.  The incoming `CY` is used as the borrow (the 4004
//! complements the carry before adding), so `borrow = cy`, the carry-in of the
//! adder is `~cy`, and the result is `a - b - cy` (mod 16).  The adder's
//! carry-out is then "no borrow" (1 when no borrow occurred), which is exactly
//! what `CY` must hold afterwards.
//!
//! Everything else is routing: the `op` is decoded to one-hot lines and each
//! result bit is an AND-OR of the candidates that can drive it:
//!
//! ```text
//!   result[i] = sum[i]  & is_sum      (ADD, SUB, IAC)
//!             | b[i]    & is_pass
//!             | a[i]    & is_a          (HOLD, CLC, CMC, reserved)
//!             | ~a[i]   & is_cma
//!             | a[i-1]  & is_ral        (rotate left;  bit 0 takes cy)
//!             | a[i+1]  & is_rar        (rotate right; bit 3 takes cy)
//!             | tcc/tcs constants taken from cy
//! ```
//!
//! The `TCS` result `9 + cy` needs no adder: `9 = 1001`, `10 = 1010`, so bit 3
//! is 1, bit 2 is 0, bit 1 is `cy` and bit 0 is `~cy`.

use hnl_builder::datapath::ripple_adder;
use hnl_builder::{Bus, NetlistBuilder, Sig};

use crate::{one, NIBBLE};

/// ALU op codes; the full truth table is at the top of `src/alu.rs` and in the README.
pub mod alu_op {
    /// `result = a`, `cy_out = cy` (nothing changes).
    pub const HOLD: u8 = 0;
    /// `result = b`, `cy_out = cy`.
    pub const PASS_B: u8 = 1;
    /// `result = a + b + cy`, `cy_out` = carry.
    pub const ADD: u8 = 2;
    /// `result = a + ~b + ~cy`, `cy_out` = carry (1 = no borrow).
    pub const SUB: u8 = 3;
    /// `result = a + 1`, `cy_out` = carry.
    pub const IAC: u8 = 4;
    /// `result = ~a`, `cy_out = cy`.
    pub const CMA: u8 = 5;
    /// `result = a`, `cy_out = 0`.
    pub const CLC: u8 = 6;
    /// `result = a`, `cy_out = ~cy`.
    pub const CMC: u8 = 7;
    /// `result = cy`, `cy_out = 0`.
    pub const TCC: u8 = 8;
    /// `result = 0`, `cy_out = 0`.
    pub const CLB: u8 = 9;
    /// Rotate `{cy, a}` left.
    pub const RAL: u8 = 10;
    /// Rotate `{cy, a}` right.
    pub const RAR: u8 = 11;
    /// `result = 9 + cy`, `cy_out = 0`.
    pub const TCS: u8 = 12;
    /// How many op codes are meaningful (the rest are reserved = `HOLD`).
    pub const COUNT: u8 = 13;
}

/// What an ALU instance produces.
#[derive(Clone, Debug)]
pub struct AluOut {
    /// The 4-bit result (empty if the build has failed).
    pub result: Bus,
    /// The new carry.
    pub cy_out: Sig,
}

/// Cells in the ALU (a generous bound used to reserve the cell budget up
/// front, so a nearly-full builder refuses *before* emitting anything).
const ALU_CELL_BOUND: usize = 160;

/// Inline ALU: appends the gates to `b`.  `op`, `a` and `x` (operand B) must
/// each be 4 bits wide.
pub fn alu(b: &mut NetlistBuilder, op: &Bus, a: &Bus, x: &Bus, cy: Sig) -> AluOut {
    let fail = |b: &NetlistBuilder| AluOut {
        result: Vec::new(),
        cy_out: b.placeholder(),
    };
    if !(b.check_eq("alu op", NIBBLE, op.len())
        && b.check_eq("alu a", NIBBLE, a.len())
        && b.check_eq("alu b", NIBBLE, x.len())
        && b.budget(Some(ALU_CELL_BOUND)))
    {
        return fail(b);
    }

    // One-hot op lines d[k] = (op == k).  CLB (k = 9) needs no line of its own:
    // its result is "no candidate selected" = 0 and its carry is 0 the same
    // way, so building d[9] would only add a dead cell (the sabotage sweep in
    // `tests/test_sabotage.rs` found exactly that).
    let nop: Bus = op.iter().map(|&s| b.not(s)).collect();
    let skip = usize::from(alu_op::CLB);
    let mut d: Vec<Sig> = Vec::with_capacity(16);
    for k in 0..16usize {
        if k == skip {
            d.push(b.placeholder());
            continue;
        }
        let lits: Vec<Sig> = (0..NIBBLE)
            .map(|i| if (k >> i) & 1 == 1 { op[i] } else { nop[i] })
            .collect();
        d.push(b.and_n(&lits));
    }

    // Which candidate drives the result, and which keeps the carry.
    let is_sum = b.or_n(&[d[2], d[3], d[4]]);
    let is_a = b.or_n(&[d[0], d[6], d[7], d[13], d[14], d[15]]);
    let keep_cy = b.or_n(&[d[0], d[1], d[5], d[13], d[14], d[15]]);
    let adds_b = b.or(d[2], d[3]); // ADD and SUB put `b` into the adder
    let tcc_or_ral = b.or(d[8], d[10]);

    // Operand conditioning for the shared adder (see the module docs).
    let bx: Bus = x
        .iter()
        .map(|&xi| {
            let inv = b.xor(xi, d[3]); // ~b for SUB
            b.and(inv, adds_b) // 0 for IAC
        })
        .collect();
    let cy_x = b.xor(cy, d[3]); // ~cy for SUB
    let cin_b = b.and(cy_x, adds_b);
    let cin = b.or(cin_b, d[4]); // IAC: carry-in 1
    let (sum, carry) = ripple_adder(b, a, &bx, cin);

    let ncy = b.not(cy);
    let na: Bus = a.iter().map(|&ai| b.not(ai)).collect();
    if sum.len() != NIBBLE || na.len() != NIBBLE {
        return fail(b);
    }

    let mut result = Vec::with_capacity(NIBBLE);
    for i in 0..NIBBLE {
        let mut terms: Vec<Sig> = vec![
            b.and(is_sum, sum[i]),
            b.and(d[1], x[i]),
            b.and(is_a, a[i]),
            b.and(d[5], na[i]),
        ];
        // Rotate left: bit i takes a[i-1] (bit 0 takes cy).
        let left = if i == 0 { cy } else { a[i - 1] };
        // Rotate right: bit i takes a[i+1] (bit 3 takes cy).
        let right = if i == NIBBLE - 1 { cy } else { a[i + 1] };
        if i == 0 {
            // TCC puts cy in bit 0 (same wire as RAL's bit-0 input).
            terms.push(b.and(tcc_or_ral, left));
            terms.push(b.and(d[11], right));
            terms.push(b.and(d[12], ncy)); // TCS: 9 + cy = ..., bit 0 = ~cy
        } else {
            terms.push(b.and(d[10], left));
            terms.push(b.and(d[11], right));
            if i == 1 {
                terms.push(b.and(d[12], cy)); // TCS bit 1 = cy
            }
            if i == 3 {
                terms.push(d[12]); // TCS bit 3 = 1
            }
        }
        result.push(b.or_n(&terms));
    }

    // New carry.
    let c_sum = b.and(is_sum, carry);
    let c_keep = b.and(keep_cy, cy);
    let c_cmc = b.and(d[7], ncy);
    let c_ral = b.and(d[10], a[3]);
    let c_rar = b.and(d[11], a[0]);
    let cy_out = b.or_n(&[c_sum, c_keep, c_cmc, c_ral, c_rar]);
    AluOut { result, cy_out }
}

/// Defines module `ingot4_alu` (once): inputs `op[4]`, `a[4]`, `b[4]`, `cy`;
/// outputs `result[4]`, `cy_out`.  Returns the module name.
pub fn alu_module(b: &mut NetlistBuilder) -> String {
    let name = "ingot4_alu".to_string();
    if !b.has_module(&name) {
        b.define_module(&name, |m| {
            let op = m.input("op", NIBBLE);
            let a = m.input("a", NIBBLE);
            let x = m.input("b", NIBBLE);
            let cy = m.input_bit("cy");
            let o = alu(m, &op, &a, &x, cy);
            m.output_bus("result", &o.result);
            m.output_sig("cy_out", o.cy_out);
        });
    }
    name
}

/// Instance form of [`alu`].
pub fn alu_inst(b: &mut NetlistBuilder, inst: &str, op: &Bus, a: &Bus, x: &Bus, cy: Sig) -> AluOut {
    let m = alu_module(b);
    let o = b.instance(
        inst,
        &m,
        &[("op", op), ("a", a), ("b", x), ("cy", &one(cy))],
    );
    AluOut {
        result: b.out_bus(&o, "result"),
        cy_out: b.out_sig(&o, "cy_out"),
    }
}
