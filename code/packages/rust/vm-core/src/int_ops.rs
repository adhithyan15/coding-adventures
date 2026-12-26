//! Integer semantics of the plain IIR arithmetic ops (LANG83 amendment A1,
//! LANG107 §3.5): **overflow traps**.
//!
//! This is the one place that says what `add`, `sub`, `mul`, `neg`, `div`,
//! `mod`, `shl` and `shr` mean on integers. Three engines call it, so they
//! cannot drift apart:
//!
//! - the interpreter ([`crate::dispatch`]),
//! - `jit-core`'s compiled tier (which mirrors it opcode by opcode, and is
//!   checked against it by a differential test), and
//! - `jit-core`'s constant folder, which folds an expression only when
//!   [`apply`] returns a value. An expression that would trap is left in the
//!   program, so it traps when it runs.
//!
//! # Which rule an instruction follows
//!
//! The instruction's `type_hint` chooses:
//!
//! | hint | rule | result outside the type |
//! |------|------|-------------------------|
//! | `i64`, `any`, anything unrecognised | [`IntRule::Checked`], 64 bits | trap |
//! | `u64` | the same (not a valid hint on arithmetic until an unsigned family exists) | trap |
//! | `i8`, `i16`, `i32` | [`IntRule::Checked`] with the narrow range | trap |
//! | `u4`, `u8`, `u16`, `u32` | [`IntRule::Wrap`] | reduced modulo 2^N |
//!
//! The last row is **transitional**. A1 says plain ops trap at every width,
//! but the languages that need wrapping (Nib, Oct, Tetrad, Brainfuck) still
//! emit plain ops at these hints, and the `int_*_wrap` family they must move
//! to is not implemented yet. Until it is, the unsigned narrow hints keep the
//! LANG-FULL E2 wrap rule they had before.
//!
//! # Worked examples
//!
//! | expression | hint | outcome |
//! |------------|------|---------|
//! | `MAX + 1` | `i64` | [`IntFault::Overflow`] |
//! | `-MIN` | `i64` | [`IntFault::Overflow`] |
//! | `MIN / -1` | `i64` | [`IntFault::Overflow`] |
//! | `MIN % -1` | `i64` | `0` (mathematically exact) |
//! | `100 + 100` | `i8` | [`IntFault::Overflow`] (200 > 127) |
//! | `200 + 100` | `u8` | `44` (transitional wrap) |
//! | `1 << 64` | `i64` | [`IntFault::Overflow`] (amount outside `0..=63`) |
//! | `1 << 63` | `i64` | [`IntFault::Overflow`] (2^63 does not fit) |

/// How an integer result is brought back into the instruction's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntRule {
    /// Two's-complement wrap: the low bits named by `mask` are kept.
    Wrap {
        /// The bits of the result that survive.
        mask: i64,
    },
    /// The exact result must lie in the signed `bits`-wide range.
    Checked {
        /// Width of the signed type, `8`, `16`, `32` or `64`.
        bits: u32,
    },
}

/// The two-operand ops of the integer family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntOp {
    /// `add`
    Add,
    /// `sub`
    Sub,
    /// `mul`
    Mul,
    /// `div` (truncating)
    Div,
    /// `mod` (truncating remainder)
    Mod,
    /// `shl`
    Shl,
    /// `shr` (arithmetic)
    Shr,
}

/// Why an integer op produced no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntFault {
    /// The exact result is outside the type, or a shift amount is outside
    /// `0..=N-1`. LANG83 `Trap.Overflow`.
    Overflow,
    /// `div` or `mod` by zero.
    DivByZero,
}

/// The rule an instruction with this `type_hint` follows.
///
/// ```
/// use vm_core::int_ops::{int_rule, IntRule};
/// assert_eq!(int_rule("any"), IntRule::Checked { bits: 64 });
/// assert_eq!(int_rule("i8"), IntRule::Checked { bits: 8 });
/// assert_eq!(int_rule("u8"), IntRule::Wrap { mask: 0xFF });
/// ```
pub fn int_rule(type_hint: &str) -> IntRule {
    match type_hint {
        "u4" => IntRule::Wrap { mask: 0xF },
        "u8" => IntRule::Wrap { mask: 0xFF },
        "u16" => IntRule::Wrap { mask: 0xFFFF },
        "u32" => IntRule::Wrap { mask: 0xFFFF_FFFF },
        "i8" => IntRule::Checked { bits: 8 },
        "i16" => IntRule::Checked { bits: 16 },
        "i32" => IntRule::Checked { bits: 32 },
        _ => IntRule::Checked { bits: 64 },
    }
}

/// `v` if it fits the signed `bits`-wide type, else `Overflow`.
///
/// Taking an `i128` lets callers pass the exact mathematical result of any
/// 64-bit operation, so one comparison decides every case.
fn fit(v: i128, bits: u32) -> Result<i64, IntFault> {
    let bound = 1i128 << (bits - 1);
    if v >= -bound && v < bound {
        Ok(v as i64)
    } else {
        Err(IntFault::Overflow)
    }
}

/// Apply a two-operand integer op under `rule`.
///
/// Never panics, whatever the operands: every host-level overflow is computed
/// in `i128` or with a `wrapping_*` form.
pub fn apply(op: IntOp, rule: IntRule, a: i64, b: i64) -> Result<i64, IntFault> {
    if matches!(op, IntOp::Div | IntOp::Mod) && b == 0 {
        return Err(IntFault::DivByZero);
    }
    match rule {
        IntRule::Wrap { mask } => {
            // Out-of-range shift amounts are clamped here, as before; see the
            // module header for why the unsigned narrow hints are unchanged.
            let shift = b.clamp(0, 63) as u32;
            let v = match op {
                IntOp::Add => a.wrapping_add(b),
                IntOp::Sub => a.wrapping_sub(b),
                IntOp::Mul => a.wrapping_mul(b),
                IntOp::Div => a.wrapping_div(b),
                IntOp::Mod => a.wrapping_rem(b),
                IntOp::Shl => a << shift,
                IntOp::Shr => a >> shift,
            };
            Ok(v & mask)
        }
        IntRule::Checked { bits } => {
            let (x, y) = (i128::from(a), i128::from(b));
            let exact = match op {
                IntOp::Add => x + y,
                IntOp::Sub => x - y,
                IntOp::Mul => x * y,
                // `MIN / -1` is 2^63 here, which `fit` rejects.
                IntOp::Div => x / y,
                // `MIN % -1` is exactly 0.
                IntOp::Mod => x % y,
                IntOp::Shl | IntOp::Shr => {
                    let amount = u32::try_from(b).ok().filter(|n| *n < bits);
                    let n = amount.ok_or(IntFault::Overflow)?;
                    if op == IntOp::Shl {
                        // |x| < 2^63 and n < 64, so this cannot overflow i128.
                        x << n
                    } else {
                        x >> n
                    }
                }
            };
            fit(exact, bits)
        }
    }
}

/// `neg a` under `rule`. Only `MIN` of the type overflows.
pub fn neg(rule: IntRule, a: i64) -> Result<i64, IntFault> {
    match rule {
        IntRule::Wrap { mask } => Ok(a.wrapping_neg() & mask),
        IntRule::Checked { bits } => fit(-i128::from(a), bits),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MIN` and `MAX` of a signed width, for the boundary tables.
    fn range(bits: u32) -> (i64, i64) {
        let max = ((1u64 << (bits - 1)) - 1) as i64;
        (-max - 1, max)
    }

    #[test]
    fn every_checked_width_traps_one_past_each_end() {
        for bits in [8, 16, 32, 64] {
            let r = IntRule::Checked { bits };
            let (min, max) = range(bits);
            let over = Err(IntFault::Overflow);
            assert_eq!(apply(IntOp::Add, r, max, 0), Ok(max), "{bits}");
            assert_eq!(apply(IntOp::Add, r, max, 1), over, "{bits}");
            assert_eq!(apply(IntOp::Add, r, min, -1), over, "{bits}");
            assert_eq!(apply(IntOp::Sub, r, min, 1), over, "{bits}");
            assert_eq!(apply(IntOp::Sub, r, max, -1), over, "{bits}");
            assert_eq!(apply(IntOp::Mul, r, max, 2), over, "{bits}");
            assert_eq!(apply(IntOp::Mul, r, min, -1), over, "{bits}");
            assert_eq!(apply(IntOp::Div, r, min, -1), over, "{bits}");
            assert_eq!(apply(IntOp::Mod, r, min, -1), Ok(0), "{bits}");
            assert_eq!(apply(IntOp::Div, r, min, 0), Err(IntFault::DivByZero), "{bits}");
            assert_eq!(neg(r, min), over, "{bits}");
            assert_eq!(neg(r, max), Ok(min + 1), "{bits}");
        }
    }

    #[test]
    fn checked_shifts_trap_on_amount_and_on_lost_bits() {
        for bits in [8, 16, 32, 64] {
            let r = IntRule::Checked { bits };
            let (min, _) = range(bits);
            let over = Err(IntFault::Overflow);
            let top = i64::from(bits - 1);
            assert_eq!(apply(IntOp::Shl, r, 1, top), over, "2^(N-1) is one past MAX, {bits}");
            assert_eq!(apply(IntOp::Shl, r, -1, top), Ok(min), "{bits}");
            assert_eq!(apply(IntOp::Shr, r, min, top), Ok(-1), "{bits}");
            for amount in [-1, i64::from(bits), i64::MAX, i64::MIN] {
                assert_eq!(apply(IntOp::Shl, r, 0, amount), over, "{bits} {amount}");
                assert_eq!(apply(IntOp::Shr, r, 0, amount), over, "{bits} {amount}");
            }
        }
    }

    #[test]
    fn unsigned_narrow_hints_still_wrap() {
        for (hint, mask) in [("u4", 0xF), ("u8", 0xFF), ("u16", 0xFFFF), ("u32", 0xFFFF_FFFF)] {
            let r = int_rule(hint);
            assert_eq!(apply(IntOp::Add, r, mask, 1), Ok(0), "{hint}");
            assert_eq!(apply(IntOp::Sub, r, 0, 1), Ok(mask), "{hint}");
            assert_eq!(neg(r, 1), Ok(mask), "{hint}");
        }
        // The exact product needs 64 unsigned bits; the wrap must not trap.
        assert_eq!(apply(IntOp::Mul, int_rule("u32"), 0xFFFF_FFFF, 0xFFFF_FFFF), Ok(1));
    }
}
