//! # The core state, generic over the value type
//!
//! ISA-ingot4x-step-model section 2, as one struct. `V` is whatever the domain calls a
//! bit-vector: `Lanes` (64 bit-sliced patterns) for `hw_proof::Concrete`, `BitVec` (AIG
//! edges) for `Symbolic`.
//!
//! ```text
//!   pc      W bits      program counter, modulo 2^W
//!   acc     4 bits      accumulator
//!   cy      1 bit       carry (after a subtract: 1 = no borrow)
//!   regs    16 x 4      R0..R15; pair Pp = (R2p, R2p+1), R2p the high nibble
//!   stack   3 x W       return addresses, in the oracles' numbering
//!   sp      2 bits      next-write stack pointer (Inv: sp != 3)
//!   halted  1 bit       set by HLT, cleared only by reset
//!   dcl     3 bits      ACC[2:0] at the last DCL
//! ```
//!
//! Program ROM, data RAM, status characters, ports and the `SRC` latch are **not** here: the
//! core sees only the bytes and the nibble the outside world returned (see [`crate::env`]).
//!
//! The 25 fields, in the order [`State::fields`] returns them: `pc`, `acc`, `cy`,
//! `regs[0..16]`, `stack[0..3]`, `sp`, `halted`, `dcl`.

use crate::error::IsaError;
use hw_proof::BvDomain;

/// The narrowest PC the model supports: the window profile (ING04 section 9, P1).
pub const MIN_WIDTH: usize = 8;
/// The widest PC: the architectural 12-bit address.
pub const MAX_WIDTH: usize = 12;
/// Index registers (`R0..R15`).
pub const REGISTERS: usize = 16;
/// Return-stack slots.
pub const STACK_SLOTS: usize = 3;
/// How many fields a [`State`] has.
pub const FIELD_COUNT: usize = 3 + REGISTERS + STACK_SLOTS + 3;

/// The core state of one Ingot-4X, in domain values.
#[derive(Clone, Debug)]
pub struct State<V> {
    /// Program counter, `W` bits.
    pub pc: V,
    /// Accumulator, 4 bits.
    pub acc: V,
    /// Carry, 1 bit.
    pub cy: V,
    /// `R0..R15`, 4 bits each.
    pub regs: Vec<V>,
    /// Return-address slots, `W` bits each.
    pub stack: Vec<V>,
    /// Stack pointer (next-write), 2 bits.
    pub sp: V,
    /// `HALTED`, 1 bit.
    pub halted: V,
    /// The `DCL` latch, 3 bits.
    pub dcl: V,
}

/// The width of each of the 25 fields at PC width `w`, in [`State::fields`] order.
pub fn field_widths(w: usize) -> [usize; FIELD_COUNT] {
    let mut out = [4; FIELD_COUNT];
    out[0] = w;
    out[2] = 1;
    // acc (index 1) and the sixteen registers (3..19) keep the initial 4 bits.
    for slot in &mut out[3 + REGISTERS..3 + REGISTERS + STACK_SLOTS] {
        *slot = w;
    }
    out[FIELD_COUNT - 3] = 2;
    out[FIELD_COUNT - 2] = 1;
    out[FIELD_COUNT - 1] = 3;
    out
}

/// Names of the 25 fields, in [`State::fields`] order (for diagnostics).
pub const FIELD_NAMES: [&str; FIELD_COUNT] = [
    "pc", "acc", "cy", "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11",
    "r12", "r13", "r14", "r15", "stack0", "stack1", "stack2", "sp", "halted", "dcl",
];

impl<V> State<V> {
    /// The 25 fields in order: `pc`, `acc`, `cy`, `R0..R15`, `stack0..2`, `sp`, `halted`,
    /// `dcl`.
    pub fn fields(&self) -> Vec<&V> {
        let mut out = Vec::with_capacity(FIELD_COUNT);
        out.push(&self.pc);
        out.push(&self.acc);
        out.push(&self.cy);
        out.extend(self.regs.iter());
        out.extend(self.stack.iter());
        out.push(&self.sp);
        out.push(&self.halted);
        out.push(&self.dcl);
        out
    }

    /// Build a state from its 25 fields in [`State::fields`] order.
    pub fn from_fields(fields: Vec<V>) -> Result<State<V>, IsaError> {
        let all: [V; FIELD_COUNT] =
            fields
                .try_into()
                .map_err(|v: Vec<V>| IsaError::FieldCount {
                    expected: FIELD_COUNT,
                    got: v.len(),
                })?;
        let [pc, acc, cy, regs @ .., s0, s1, s2, sp, halted, dcl] = all;
        Ok(State {
            pc,
            acc,
            cy,
            regs: Vec::from(regs),
            stack: vec![s0, s1, s2],
            sp,
            halted,
            dcl,
        })
    }
}

impl<V: Clone + std::fmt::Debug> State<V> {
    /// The reset state (spec section 7.4): everything 0.
    pub fn reset<D: BvDomain<V = V>>(d: &mut D, w: usize) -> State<V> {
        let widths = field_widths(w);
        let zero = |d: &mut D, i: usize| d.constant(widths[i], 0);
        State {
            pc: zero(d, 0),
            acc: zero(d, 1),
            cy: zero(d, 2),
            regs: (0..REGISTERS).map(|i| zero(d, 3 + i)).collect(),
            stack: (0..STACK_SLOTS)
                .map(|i| zero(d, 3 + REGISTERS + i))
                .collect(),
            sp: zero(d, FIELD_COUNT - 3),
            halted: zero(d, FIELD_COUNT - 2),
            dcl: zero(d, FIELD_COUNT - 1),
        }
    }

    /// Refuse a state whose register list or stack list has the wrong length (the total
    /// field count alone is not enough: `17 + 2` slots also make 25).
    pub fn check_slots(&self) -> Result<(), IsaError> {
        for (what, expected, got) in [
            ("regs", REGISTERS, self.regs.len()),
            ("stack", STACK_SLOTS, self.stack.len()),
        ] {
            if got != expected {
                return Err(IsaError::SlotCount {
                    what,
                    expected,
                    got,
                });
            }
        }
        Ok(())
    }

    /// Check every field's width against PC width `w` (after `check_slots`).
    pub fn check<D: BvDomain<V = V>>(&self, d: &D, w: usize) -> Result<(), IsaError> {
        let widths = field_widths(w);
        let fields = self.fields();
        if fields.len() != FIELD_COUNT {
            return Err(IsaError::FieldCount {
                expected: FIELD_COUNT,
                got: fields.len(),
            });
        }
        self.check_slots()?;
        for (i, v) in fields.into_iter().enumerate() {
            let got = d.width(v);
            if got != widths[i] {
                return Err(IsaError::Shape {
                    what: FIELD_NAMES[i],
                    expected: widths[i],
                    got,
                });
            }
        }
        Ok(())
    }
}
