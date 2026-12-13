//! # The architectural state, generic over the value type
//!
//! PF46 section 5, as one struct. `V` is whatever the domain calls a bit-vector: `Lanes` (64
//! bit-sliced patterns) for `hw_proof::Concrete`, `BitVec` (AIG edges) for `Symbolic`.
//!
//! ```text
//!   pc      W bits      program counter
//!   acc     4 bits      accumulator
//!   cy      1 bit       carry (after SUB: 1 = no borrow)
//!   regs    16 x 4      R0..R15
//!   stack   3 x W       return addresses, in the 4004 oracles' numbering
//!   sp      2 bits      stack pointer, next-write convention (Inv: sp != 3)
//!   halted  1 bit       set by HLT, cleared only by reset
//! ```
//!
//! `ROM` is **not** here. The model is a function of the two bytes fetched, which is exactly
//! what the netlist sees at its ROM port, so "for any ROM contents" is a quantifier over the
//! two byte inputs and not over a memory.
//!
//! The 24 fields, in the order [`State::fields`] returns them: `pc`, `acc`, `cy`,
//! `regs[0..16]`, `stack[0..3]`, `sp`, `halted`.

use crate::error::IsaError;
use hw_proof::BvDomain;

/// The narrowest PC the model supports: the Tiny Tapeout profile (PF46 section 5).
pub const MIN_WIDTH: usize = 8;
/// The widest PC: the architectural 4004 address (PF46 section 5).
pub const MAX_WIDTH: usize = 12;
/// Index registers (`R0..R15`).
pub const REGISTERS: usize = 16;
/// Return-stack slots (PF46 section 5).
pub const STACK_SLOTS: usize = 3;
/// How many fields a [`State`] has.
pub const FIELD_COUNT: usize = 3 + REGISTERS + STACK_SLOTS + 2;

/// The machine state of one Ingot-4, in domain values.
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
    /// Return-address slots in the oracles' numbering, `W` bits each.
    pub stack: Vec<V>,
    /// Stack pointer (next-write), 2 bits.
    pub sp: V,
    /// `HALTED`, 1 bit.
    pub halted: V,
}

/// The width of each of the 24 fields at PC width `w`, in [`State::fields`] order.
pub fn field_widths(w: usize) -> [usize; FIELD_COUNT] {
    let mut out = [4; FIELD_COUNT];
    out[0] = w;
    out[2] = 1;
    // acc (index 1) and the sixteen registers (3..19) keep the initial 4 bits.
    for slot in &mut out[3 + REGISTERS..3 + REGISTERS + STACK_SLOTS] {
        *slot = w;
    }
    out[FIELD_COUNT - 2] = 2;
    out[FIELD_COUNT - 1] = 1;
    out
}

/// Names of the 24 fields, in [`State::fields`] order (for diagnostics).
pub const FIELD_NAMES: [&str; FIELD_COUNT] = [
    "pc", "acc", "cy", "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11",
    "r12", "r13", "r14", "r15", "stack0", "stack1", "stack2", "sp", "halted",
];

impl<V> State<V> {
    /// The 24 fields in order: `pc`, `acc`, `cy`, `R0..R15`, `stack0..2`, `sp`, `halted`.
    pub fn fields(&self) -> Vec<&V> {
        let mut out = Vec::with_capacity(FIELD_COUNT);
        out.push(&self.pc);
        out.push(&self.acc);
        out.push(&self.cy);
        out.extend(self.regs.iter());
        out.extend(self.stack.iter());
        out.push(&self.sp);
        out.push(&self.halted);
        out
    }

    /// Build a state from its 24 fields in [`State::fields`] order.
    pub fn from_fields(fields: Vec<V>) -> Result<State<V>, IsaError> {
        let all: [V; FIELD_COUNT] =
            fields
                .try_into()
                .map_err(|v: Vec<V>| IsaError::FieldCount {
                    expected: FIELD_COUNT,
                    got: v.len(),
                })?;
        let [pc, acc, cy, regs @ .., s0, s1, s2, sp, halted] = all;
        Ok(State {
            pc,
            acc,
            cy,
            regs: Vec::from(regs),
            stack: vec![s0, s1, s2],
            sp,
            halted,
        })
    }
}

impl<V: Clone + std::fmt::Debug> State<V> {
    /// The reset state (PF46 section 5): everything 0.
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
            sp: zero(d, FIELD_COUNT - 2),
            halted: zero(d, FIELD_COUNT - 1),
        }
    }

    /// Refuse a state whose register list or stack list has the wrong length.
    ///
    /// The total field count alone is not enough: `16 + 3` and `17 + 2` both give 24 fields,
    /// and the width-by-position check below would then pass a state the step cannot read
    /// (it pairs registers two at a time and indexes slot 2). So `check` tests the split next, before any width.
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
