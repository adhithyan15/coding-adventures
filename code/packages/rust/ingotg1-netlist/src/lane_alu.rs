//! # `ig1_lane_alu`: the lane ALU, width-parametric (slice G1-04)
//!
//! Every lane of Ingot-G1 owns one of these. It takes the two register values `a = rd` and
//! `b = rs` and a 4-bit `op`, and produces the value the instruction would write back plus
//! the two comparison flags the mask unit needs. It follows the recipe of
//! `ingot4-netlist/src/alu.rs` (**one shared adder** with operand conditioning, the rest is
//! routing), but is a new block: Ingot-4's ALU is hard-wired to 4 bits and has no logic ops.
//!
//! ## The op codes
//!
//! The 4-bit `op` is chosen so that the lane can build it with **two multiplexers** from the
//! instruction byte: for a two-register instruction `0 ooo dd ss` the low three bits of `op`
//! are the `ooo` field, and for a unary instruction `1100 dd kk` they are `{0, kk}`.
//!
//! ```text
//!   op   name    result `r`                     notes
//!   --   ------  -----------------------------  ------------------------------------------
//!    0   MOV     b
//!    1   ADD     a + b                          adder, carry-in 0
//!    2   SUB     a - b                          adder with b inverted, carry-in 1
//!    3   AND     a AND b
//!    4   OR      a OR b
//!    5   XOR     a XOR b
//!    6   CMPEQ   a - b                          not an ISA result: the lane never writes it
//!    7   CMPLT   a - b                          (the adder is in subtract mode for `lt`)
//!    8   SHL     (a << 1) mod 2^W
//!    9   SHR     a >> 1, logical
//!   10   NOT     NOT a
//!   11   SWP     {a[W/2-1:0], a[W-1:W/2]}       swap the two halves (the nibbles at W = 8)
//!  12-15 (alias) bit 2 is ignored when bit 3 is set: 12 = SHL, 13 = SHR, 14 = NOT, 15 = SWP
//! ```
//!
//! ## The flags
//!
//! ```text
//!   eq   = (a == b)                 always valid; XOR of the operands is shared with `XOR`
//!   lt   = (a < b), unsigned        = NOT carry-out of  a + NOT b + 1 ;  valid whenever the adder
//!                                     is in subtract mode, i.e. op[1] = 1 (ops 2, 3, 6, 7, 10,
//!                                     11, 14, 15); the ISA uses it on 2 (SUB), 6 and 7
//!   cond = op[0] ? lt : eq          what the lane feeds the mask unit; valid for ops 6 and 7,
//!                                     where op[0] is the instruction's bit 4 (EQ = 0, LT = 1)
//! ```
//!
//! ## How it is built
//!
//! ```text
//!   sub    = op1                          1 for ops 2 (SUB), 6, 7 (the compares): the adder
//!                                          result is used only by ops 1, 2, 6, 7, so op1 alone
//!                                          picks add (op 1) or subtract (ops 2, 6, 7)
//!   adder  = ripple_adder( a , b XOR sub , cin = sub )      5W + W cells
//!   per bit i, a 10-MUX2 result tree:
//!
//!      group A (ops 0..7, selected by op[2:0])       group B (ops 8..11, selected by op[1:0])
//!      p0 = op0 ? sum   : b          (0, 1)           s0 = op0 ? a[i+1]  : a[i-1]   (SHL, SHR)
//!      p1 = op0 ? and   : sum        (2, 3)           s1 = op0 ? a[i+W/2]: NOT a[i] (NOT, SWP)
//!      p2 = op0 ? xor   : or         (4, 5)           gb = op1 ? s1 : s0
//!      q0 = op1 ? p1    : p0
//!      q1 = op1 ? sum   : p2         (6, 7 = sum: the two compare codes share the adder)
//!      ga = op2 ? q1    : q0
//!
//!      result[i] = op3 ? gb : ga
//! ```
//!
//! Cost per bit: 6 + 3 + 1 = 10 `MUX2`, one AND, OR, XOR, NOT, the conditioning XOR and the
//! five cells of the full adder: 80 + 8 + 8 + 8 + 8 + 8 + 40 = 160 for `W = 8`, plus the
//! `eq` (4), `lt` (1), `cond` (1) and one constant-0 cell for the shift ends (no op
//! decode: `op1` is the adder mode and the other op bits steer the mux tree directly). The spec's section 6.2 estimated 164 (it counted an 11-input result mux of 80
//! cells and did not count the flags).
//!
//! ## Sabotage hooks
//!
//! [`AluFault`] builds the same block with one deliberate mistake, as the spec's P1 asks
//! ("change `ADD` carry-in; swap `SHL`/`SHR`; make `CMPLT` signed"). The exhaustive check
//! must reject each, *for the stated reason*.

use hnl_bricks_comb::{is_zero, ripple_adder};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The op codes of [`lane_alu`] (see the table in the module documentation).
pub mod alu_op {
    /// `r = b`.
    pub const MOV: u8 = 0;
    /// `r = a + b`.
    pub const ADD: u8 = 1;
    /// `r = a - b`.
    pub const SUB: u8 = 2;
    /// `r = a AND b`.
    pub const AND: u8 = 3;
    /// `r = a OR b`.
    pub const OR: u8 = 4;
    /// `r = a XOR b`.
    pub const XOR: u8 = 5;
    /// A compare (`cond = eq`); `r = a - b`, which the lane never writes.
    pub const CMPEQ: u8 = 6;
    /// A compare (`cond = lt`); `r = a - b`, which the lane never writes.
    pub const CMPLT: u8 = 7;
    /// `r = a << 1`.
    pub const SHL: u8 = 8;
    /// `r = a >> 1`, logical.
    pub const SHR: u8 = 9;
    /// `r = NOT a`.
    pub const NOT: u8 = 10;
    /// `r = ` the halves of `a` swapped.
    pub const SWP: u8 = 11;
    /// Width of the op field, in bits.
    pub const OP_BITS: usize = 4;
}

/// One deliberate mistake, for the sabotage controls (spec P1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AluFault {
    /// `ADD` gets a carry-in of 1 (`cin = sub OR op0`), so `a + b` becomes `a + b + 1`.
    AddCarryIn,
    /// `SHL` and `SHR` are swapped.
    SwapShifts,
    /// `lt` is the **signed** comparison (`lt XOR a[W-1] XOR b[W-1]`).
    SignedLt,
}

impl AluFault {
    /// Every fault, in a fixed order.
    pub const ALL: [AluFault; 3] = [
        AluFault::AddCarryIn,
        AluFault::SwapShifts,
        AluFault::SignedLt,
    ];
}

/// What [`lane_alu`] produces.
#[derive(Clone, Debug)]
pub struct AluOut {
    /// The `W`-bit result (empty if the build has failed).
    pub result: Bus,
    /// `a == b`, valid for every op.
    pub eq: Sig,
    /// `a < b` unsigned, valid whenever the adder is in subtract mode (`op[1] = 1`, which
    /// includes `SUB`, `CMPEQ` and `CMPLT`).
    pub lt: Sig,
    /// `op[0] ? lt : eq`: the compare result, valid for ops `CMPEQ` and `CMPLT`.
    pub cond: Sig,
}

/// A generous bound on the cells of one ALU bit, used to reserve the cell budget before
/// anything is emitted (the real figure is 20 per bit).
const CELLS_PER_BIT: usize = 24;

/// Smallest width the lane supports: the `LDI` immediate is 4 bits and `SWP` swaps halves.
pub const MIN_WIDTH: usize = 4;

/// Check a datapath width: even (for `SWP`) and at least [`MIN_WIDTH`].
pub(crate) fn check_width_even(b: &mut NetlistBuilder, what: &str, w: usize) -> bool {
    if !b.check_width(what, w) {
        return false;
    }
    if w < MIN_WIDTH || w & 1 != 0 {
        b.fail(BuildError::BadParameter(format!(
            "{what}: width {w} must be even and at least {MIN_WIDTH}"
        )));
        return false;
    }
    true
}

fn failed(b: &NetlistBuilder) -> AluOut {
    let p = b.placeholder();
    AluOut {
        result: Vec::new(),
        eq: p,
        lt: p,
        cond: p,
    }
}

/// Inline lane ALU. `op` must be 4 bits; `a` and `x` (operand `b`) must be the same even
/// width of at least 4.
pub fn lane_alu(
    b: &mut NetlistBuilder,
    op: &Bus,
    a: &Bus,
    x: &Bus,
    fault: Option<AluFault>,
) -> AluOut {
    let w = a.len();
    let ok = b.check_eq("ig1 lane alu op", alu_op::OP_BITS, op.len())
        && check_width_even(b, "ig1 lane alu a", w)
        && b.check_eq("ig1 lane alu b", w, x.len())
        && b.budget(w.checked_mul(CELLS_PER_BIT).and_then(|c| c.checked_add(16)));
    if !ok {
        return failed(b);
    }
    let (op0, op1, op2, op3) = (op[0], op[1], op[2], op[3]);

    // sub = op1.  The adder's output is consumed only by ADD (op 1: op1 = 0) and by the
    // compare/SUB codes 2, 6, 7 (op1 = 1), so `op1` alone puts the adder in the right mode.
    // (An earlier draft decoded `op1 AND (op2 OR NOT op0)`; the single-cell mutation sweep
    // showed that the extra gates changed `sub` only on ops that never read the adder, so
    // they were dead logic and are gone.)
    let sub = op1;

    // The shared adder: a + (b XOR sub) + cin.  For SUB this is a + NOT b + 1 = a - b.
    let bx: Bus = x.iter().map(|&xi| b.xor(xi, sub)).collect();
    let cin = if fault == Some(AluFault::AddCarryIn) {
        b.or(sub, op0) // ADD (op0 = 1, sub = 0) now carries in a 1
    } else {
        sub
    };
    let (sum, carry) = ripple_adder(b, a, &bx, cin);

    // The logic candidates and NOT.
    let and_v = b.and_bus(a, x);
    let or_v = b.or_bus(a, x);
    let xor_v = b.xor_bus(a, x);
    let not_a = b.not_bus(a);
    if [&sum, &and_v, &or_v, &xor_v, &not_a]
        .iter()
        .any(|v| v.len() != w)
    {
        return failed(b);
    }

    // The flags.  a == b is "a XOR b is zero"; a < b is the borrow, NOT the adder's carry-out.
    let eq = is_zero(b, &xor_v);
    let lt_unsigned = b.not(carry);
    let lt = if fault == Some(AluFault::SignedLt) {
        let signs = b.xor(a[w - 1], x[w - 1]);
        b.xor(lt_unsigned, signs)
    } else {
        lt_unsigned
    };
    let cond = b.mux(eq, lt, op0);

    // The result tree, one bit at a time (see the module documentation).
    let zero = b.konst(false);
    let half = w / 2;
    let mut result = Vec::with_capacity(w);
    for i in 0..w {
        let down = if i == 0 { zero } else { a[i - 1] }; // a << 1
        let up = if i == w - 1 { zero } else { a[i + 1] }; // a >> 1
        let (shl, shr) = if fault == Some(AluFault::SwapShifts) {
            (up, down)
        } else {
            (down, up)
        };
        let swp = a[(i + half) % w];

        let p0 = b.mux(x[i], sum[i], op0);
        let p1 = b.mux(sum[i], and_v[i], op0);
        let p2 = b.mux(or_v[i], xor_v[i], op0);
        let q0 = b.mux(p0, p1, op1);
        let q1 = b.mux(p2, sum[i], op1);
        let ga = b.mux(q0, q1, op2);

        let s0 = b.mux(shl, shr, op0);
        let s1 = b.mux(not_a[i], swp, op0);
        let gb = b.mux(s0, s1, op1);

        result.push(b.mux(ga, gb, op3));
    }
    AluOut {
        result,
        eq,
        lt,
        cond,
    }
}

/// The name of the module [`lane_alu_module`] defines for width `w`.
pub fn lane_alu_module_name(w: usize) -> String {
    format!("ig1_lane_alu_w{w}")
}

/// Defines module `ig1_lane_alu_w{w}`: inputs `op[4]`, `a[w]`, `b[w]`; outputs `result[w]`,
/// `eq`, `lt`, `cond`. Returns its name.
pub fn lane_alu_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = lane_alu_module_name(w);
    if !b.has_module(&name) {
        b.define_module(&name, |m| {
            let op = m.input("op", alu_op::OP_BITS);
            let a = m.input("a", w);
            let x = m.input("b", w);
            let o = lane_alu(m, &op, &a, &x, None);
            m.output_bus("result", &o.result);
            m.output_sig("eq", o.eq);
            m.output_sig("lt", o.lt);
            m.output_sig("cond", o.cond);
        });
    }
    name
}
