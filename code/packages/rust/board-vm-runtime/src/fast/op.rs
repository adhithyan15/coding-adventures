//! # The operation word
//!
//! Every operation is one 32-bit word, optionally followed by literal words:
//!
//! ```text
//!    31      24 23      16 15       8 7        0
//!   +----------+----------+----------+----------+
//!   |    c     |    b     |    a     |    op    |
//!   +----------+----------+----------+----------+
//! ```
//!
//! | operation            | a        | b          | c            | literal words |
//! |----------------------|----------|------------|--------------|---------------|
//! | `TRAP`               |          |            |              |               |
//! | `COUNT`              | n        |            |              |               |
//! | `MOV`                | dest     | source     |              |               |
//! | `LOADK`              | dest     | imm16 low  | imm16 high   |               |
//! | `LOADK32`            | dest     |            |              | value         |
//! | `ADD`..`LT`          | dest     | left       | right        |               |
//! | `ADDI`..`LTI`        | dest     | left       | right value  |               |
//! | `ADDK`..`LTK`        | dest     | left       |              | right value   |
//! | `NEZ`                | dest     | source     |              |               |
//! | `JMP`                | depth*   | n          | offset       |               |
//! | `JZ`, `JNZ`          | slot*    | n          | offset       |               |
//! | `GPIO_OPEN`          | dest     | pin        | n            | mode slot     |
//! | `GPIO_WRITE`         | handle   | level      | n            |               |
//! | `GPIO_READ`          | dest     | handle     | n            |               |
//! | `GPIO_CLOSE`         | handle   | local mask | n            | stack mask    |
//! | `SLEEP`, `SLEEP_LAST`| duration | n          | depth        |               |
//! | `NOW`                | dest     | n          |              |               |
//! | `BRIDGE`             | dest     | flags      | n            | see below     |
//! | `HALT`               | n        | depth      |              |               |
//! | `RETURN`             | value    | n          | depth        | type code     |
//!
//! `n` counts the bytecode instructions the word stands for. A jump offset is
//! a signed count of words from the word **after** the jump.
//!
//! ## The depth of a pause
//!
//! A run can pause at a backward jump, a sleep or a bridged call, and its
//! report states the operand stack's depth. The word that paused it says the
//! depth, so a pause rebuilds nothing (see [`pause_depth`]):
//!
//! ```text
//!   backward JMP       a = depth                  (a forward JMP has a = 0)
//!   backward JZ, JNZ   a = the home slot the condition was popped from,
//!                      which is STACK_BASE + depth
//!   SLEEP, SLEEP_LAST  c = depth
//!   BRIDGE             a = the home slot of the first argument; the call's
//!                      result, if it has one, is one more
//! ```
//!
//! `BRIDGE` is followed by `id | argc << 16`, one word per argument in pop
//! order, and, when it closes a handle, the local mask and the stack mask.
//! An argument word is `tag | slot << 8`, or for constant bytes
//! `TAG_BYTES | offset << 8 | len << 24`.

pub const OP_MASK: u32 = 63;

pub const TRAP: u8 = 0;
pub const COUNT: u8 = 1;
pub const MOV: u8 = 2;
pub const LOADK: u8 = 3;
pub const LOADK32: u8 = 4;
/// Ten register forms, then ten small-constant forms, then ten
/// literal-word forms, each in the order of [`Binary`].
pub const BINARY_REG: u8 = 8;
pub const BINARY_SMALL: u8 = 18;
pub const BINARY_LITERAL: u8 = 28;
pub const NEZ: u8 = 38;
pub const JMP: u8 = 39;
pub const JZ: u8 = 40;
pub const JNZ: u8 = 41;
pub const GPIO_OPEN: u8 = 42;
pub const GPIO_WRITE: u8 = 43;
pub const GPIO_READ: u8 = 44;
pub const GPIO_CLOSE: u8 = 45;
pub const SLEEP: u8 = 46;
pub const SLEEP_LAST: u8 = 47;
pub const NOW: u8 = 48;
pub const BRIDGE: u8 = 49;
pub const HALT: u8 = 50;
pub const RETURN: u8 = 51;
/// Codes at and above this are undefined.
pub const END: u8 = 52;

/// `BRIDGE` flag: the call may wait and code remains, so its return is a
/// check point.
pub const BRIDGE_CHECK_POINT: u8 = 1;
pub const BRIDGE_HAS_RESULT: u8 = 2;
pub const BRIDGE_CLOSES: u8 = 4;

/// A slot's type code is its bit in a type set: unit, bool, u8, u16, u32,
/// i16, handle, bytes.
pub const TAG_UNIT: u8 = 0;
pub const TAG_BOOL: u8 = 1;
pub const TAG_U8: u8 = 2;
pub const TAG_U16: u8 = 3;
pub const TAG_U32: u8 = 4;
pub const TAG_I16: u8 = 5;
pub const TAG_HANDLE: u8 = 6;
pub const TAG_BYTES: u8 = 7;

pub const fn word(op: u8, a: u8, b: u8, c: u8) -> u32 {
    op as u32 | (a as u32) << 8 | (b as u32) << 16 | (c as u32) << 24
}

// dispatch-form: begin (hashed, see `DISPATCH_FORM`)
/// `R`, the most any word may charge of itself (BVM25, "What a dispatched
/// word may charge").
pub const MAX_CHARGE: u8 = 4;

/// `c(w)`: the most instructions the translator folds into a word of this
/// kind. The translator keeps every flush segment's count at most the sum of
/// this over its words, so that counted instructions cannot outrun
/// dispatches.
pub const fn charge(code: u8) -> u8 {
    match code {
        BINARY_REG..NEZ | GPIO_OPEN | BRIDGE | COUNT => MAX_CHARGE,
        NEZ | JZ | JNZ | GPIO_WRITE | GPIO_READ => 3,
        MOV | LOADK | LOADK32 | GPIO_CLOSE | SLEEP | SLEEP_LAST | NOW | RETURN => 2,
        _ => 1,
    }
}
// dispatch-form: end

/// Whether the word takes a count, and so ends a flush segment.
pub const fn charges(code: u8) -> bool {
    matches!(code, COUNT | JMP | JZ..=RETURN)
}

/// The operand stack's depth when a run pauses at `word`, a check-point word
/// of a checked image. Any other word gives 0. It is only ever reported, so
/// a corrupted word can give a wrong number and nothing worse.
pub const fn pause_depth(word: u32) -> u8 {
    let [code, a, b, c] = word.to_le_bytes();
    match code & OP_MASK as u8 {
        JMP => a,
        JZ | JNZ => a.saturating_sub(super::Port::STACK_BASE),
        SLEEP | SLEEP_LAST => c,
        BRIDGE => a
            .saturating_sub(super::Port::STACK_BASE)
            .saturating_add((b & BRIDGE_HAS_RESULT != 0) as u8),
        _ => 0,
    }
}

/// The two-operand operations. `u32` wrapping arithmetic; comparisons give 0
/// or 1; shift counts are taken modulo 32, as in the stack interpreter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Lt,
}

impl Binary {
    pub const ALL: [Self; 10] = [
        Self::Add,
        Self::Sub,
        Self::Mul,
        Self::And,
        Self::Or,
        Self::Xor,
        Self::Shl,
        Self::Shr,
        Self::Eq,
        Self::Lt,
    ];

    // dispatch-form: begin (hashed, see `DISPATCH_FORM`)
    pub const fn apply(self, a: u32, b: u32) -> u32 {
        match self {
            Self::Add => a.wrapping_add(b),
            Self::Sub => a.wrapping_sub(b),
            Self::Mul => a.wrapping_mul(b),
            Self::And => a & b,
            Self::Or => a | b,
            Self::Xor => a ^ b,
            Self::Shl => a << (b & 31),
            Self::Shr => a >> (b & 31),
            Self::Eq => (a == b) as u32,
            Self::Lt => (a < b) as u32,
        }
    }
    // dispatch-form: end
}
