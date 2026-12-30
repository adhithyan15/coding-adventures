//! Independent integer-operation oracle for IIR engines.
//!
//! This crate is the authority for what `add`/`sub`/`mul`/`neg`/`div`/`mod`/
//! `shl`/`shr` observably do — **derived from the contract table, not from any
//! engine's source**. It shares no code with `vm-core` (not even
//! `int_ops.rs`): the two are written from the same spec text and the
//! conformance gate asserts they agree, so an implementation bug and an
//! oracle bug would have to be the *same* misunderstanding in two
//! independently written places to escape.
//!
//! Contract (LANG83 + owner rule, P0 #23308):
//!
//! - Full width (`i64`, no narrow hint): exact value, else `Trap.Overflow`.
//! - Narrow widths (`u4`/`u8`/`u16`/`u32`): wrap then mask (v0.5.0 contract).
//! - Division by zero: `DivZero` at every width. `MIN / -1` traps Overflow.
//! - `MIN % -1` is 0. Shift amounts outside `0..width_bits` trap Overflow.
//!
//! [`Outcome`] deliberately carries no engine concepts (no `Value`, no frame):
//! an engine adapter maps its own result into an `Outcome` and the
//! [`check`](crate::check) runner diffs adapters against the corpus.

pub mod corpus;
pub mod fake;

mod check;
pub use check::{EngineAdapter, Mismatch, check_engine};

/// An integer op the oracle models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Neg,
    Div,
    Mod,
    Shl,
    Shr,
}

impl Op {
    /// All eight ops, for corpus enumeration.
    pub const ALL: [Op; 8] = [
        Op::Add,
        Op::Sub,
        Op::Mul,
        Op::Neg,
        Op::Div,
        Op::Mod,
        Op::Shl,
        Op::Shr,
    ];

    pub fn is_unary(self) -> bool {
        matches!(self, Op::Neg)
    }

    pub fn name(self) -> &'static str {
        match self {
            Op::Add => "add",
            Op::Sub => "sub",
            Op::Mul => "mul",
            Op::Neg => "neg",
            Op::Div => "div",
            Op::Mod => "mod",
            Op::Shl => "shl",
            Op::Shr => "shr",
        }
    }
}

/// The result width named by an IIR `type_hint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Width {
    I64,
    U4,
    U8,
    U16,
    U32,
}

impl Width {
    pub const ALL: [Width; 5] = [Width::I64, Width::U4, Width::U8, Width::U16, Width::U32];

    pub fn bits(self) -> u32 {
        match self {
            Width::I64 => 64,
            Width::U4 => 4,
            Width::U8 => 8,
            Width::U16 => 16,
            Width::U32 => 32,
        }
    }

    fn mask(self, v: i64) -> i64 {
        match self {
            Width::I64 => v,
            Width::U4 => v & 0xF,
            Width::U8 => v & 0xFF,
            Width::U16 => v & 0xFFFF,
            Width::U32 => v & 0xFFFF_FFFF,
        }
    }
}

/// What an engine observably produces for one `(op, a, b, width)` cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The exact (or masked, for narrow widths) value.
    Value(i64),
    /// The engine trapped integer overflow.
    TrapOverflow,
    /// The engine reported division by zero.
    DivZero,
}

/// Evaluate the contract for one cell. Panic-free on all inputs by
/// construction: every potentially overflowing primitive below is an
/// explicitly `wrapping_*`/`checked_*`/`saturating`-free total operation,
/// and the corpus test asserts the full `u8` cross product plus the `i64`
/// boundary set without overflow in the oracle itself.
pub fn eval(op: Op, a: i64, b: i64, width: Width) -> Outcome {
    // Narrow widths wrap-then-mask for every op; only the divisor/amount
    // guards still trap there.
    let wrap_result = |v: i64| Outcome::Value(width.mask(v));
    match op {
        Op::Add => match width {
            Width::I64 => match a.checked_add(b) {
                Some(v) => Outcome::Value(v),
                None => Outcome::TrapOverflow,
            },
            _ => wrap_result(a.wrapping_add(b)),
        },
        Op::Sub => match width {
            Width::I64 => match a.checked_sub(b) {
                Some(v) => Outcome::Value(v),
                None => Outcome::TrapOverflow,
            },
            _ => wrap_result(a.wrapping_sub(b)),
        },
        Op::Mul => match width {
            Width::I64 => match a.checked_mul(b) {
                Some(v) => Outcome::Value(v),
                None => Outcome::TrapOverflow,
            },
            _ => wrap_result(a.wrapping_mul(b)),
        },
        Op::Neg => match width {
            // `b` is ignored (unary op); only `-MIN` overflows.
            Width::I64 => match a.checked_neg() {
                Some(v) => Outcome::Value(v),
                None => Outcome::TrapOverflow,
            },
            _ => wrap_result(a.wrapping_neg()),
        },
        Op::Div => {
            if b == 0 {
                return Outcome::DivZero;
            }
            if a == i64::MIN && b == -1 {
                return Outcome::TrapOverflow;
            }
            wrap_result(a.wrapping_div(b))
        }
        Op::Mod => {
            if b == 0 {
                return Outcome::DivZero;
            }
            wrap_result(a.wrapping_rem(b))
        }
        Op::Shl => {
            if b < 0 || (b as u64) >= width.bits() as u64 {
                return Outcome::TrapOverflow;
            }
            wrap_result(a.wrapping_shl(b as u32))
        }
        Op::Shr => {
            if b < 0 || (b as u64) >= width.bits() as u64 {
                return Outcome::TrapOverflow;
            }
            wrap_result(a.wrapping_shr(b as u32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p0_repro_cells_trap() {
        // The exact repro from #22826, now against the oracle.
        assert_eq!(eval(Op::Add, i64::MAX, 1, Width::I64), Outcome::TrapOverflow);
        assert_eq!(eval(Op::Sub, i64::MIN, 1, Width::I64), Outcome::TrapOverflow);
        assert_eq!(eval(Op::Mul, i64::MAX, 2, Width::I64), Outcome::TrapOverflow);
        assert_eq!(eval(Op::Neg, i64::MIN, 0, Width::I64), Outcome::TrapOverflow);
    }

    #[test]
    fn narrow_widths_wrap() {
        assert_eq!(eval(Op::Add, 200, 100, Width::U8), Outcome::Value(44));
        assert_eq!(eval(Op::Div, i64::MIN, -1, Width::I64), Outcome::TrapOverflow);
        assert_eq!(eval(Op::Mod, i64::MIN, -1, Width::I64), Outcome::Value(0));
        assert_eq!(eval(Op::Shl, 1, 64, Width::I64), Outcome::TrapOverflow);
        assert_eq!(eval(Op::Shl, 1, 8, Width::U8), Outcome::TrapOverflow);
        assert_eq!(eval(Op::Shl, 1, 7, Width::U8), Outcome::Value(128));
    }
}
