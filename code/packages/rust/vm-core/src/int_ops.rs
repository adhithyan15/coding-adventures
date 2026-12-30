//! Shared integer exact-or-trap rules for every IIR execution engine.
//!
//! P0 [#22826](https://github.com/adhithyan15/coding-adventures/issues/22826):
//! the legacy `add`/`sub`/`mul`/`neg` handlers used plain `+ - * -` on `i64`,
//! so a debug build panicked (`attempt to add with overflow`) while a release
//! build silently wrapped — the two profiles disagreed on the same program.
//! The backend P0s ([#23305](https://github.com/adhithyan15/coding-adventures/issues/23305)–[#23311](https://github.com/adhithyan15/coding-adventures/issues/23311))
//! extend the same rule to every engine: integer overflow traps, and swapping
//! the engine is unobservable.
//!
//! ## The rule, in one table
//!
//! | op | full-width (`i64`, no narrow hint) | narrow hint (`u4`/`u8`/`u16`/`u32`) |
//! |---|---|---|
//! | `add`/`sub`/`mul` | exact value, else `Trap.Overflow` | wrap then mask (v0.5.0 contract: `u8` `200+100` is `44`) |
//! | `neg` | exact value, else `Trap.Overflow` (`-MIN`) | wrap then mask |
//! | `div`/`mod` by zero | `DivisionByZero`, every width | same |
//! | `div` `MIN / -1` | `Trap.Overflow` (owner rule; legacy `div` wrapped — changed here) | `Trap.Overflow` |
//! | `shl`/`shr` amount outside `0..width_bits` | `Trap.Overflow` (legacy clamped — changed here) | `Trap.Overflow` |
//!
//! Narrow widths keep wrapping because the v0.5.0 register-width contract
//! documents it and backends agree on it; what changes is that the wrap is
//! now computed with explicit `wrapping_*` arithmetic, so debug and release
//! can no longer disagree and no host process can panic. Every behavior
//! change from the legacy handlers is called out in the table above and
//! pinned by the `iir-int-oracle` conformance corpus.
//!
//! This module owns no VM state and performs no dispatch: it maps
//! `(op, a, b, width)` to an outcome. `dispatch.rs` maps outcomes to
//! `Value`/errors, and the independent `iir-int-oracle` crate re-derives the
//! same table from the spec text so the conformance gate measures the
//! implementation against the contract, not against itself.

use crate::errors::VMError;

/// The result width of an integer op, from the instruction's `type_hint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntWidth {
    /// Full 64-bit register: overflow traps.
    I64,
    /// Narrow widths: overflow wraps, then masks. Documented v0.5.0 contract.
    U4,
    U8,
    U16,
    U32,
}

impl IntWidth {
    /// Derive the width from an IIR `type_hint`. The legacy module-level
    /// `u8_wrap` flag forces every op to `U8`, preserving its meaning.
    pub fn from_hint(type_hint: &str, u8_wrap: bool) -> Self {
        if u8_wrap {
            return IntWidth::U8;
        }
        match type_hint {
            "u4" => IntWidth::U4,
            "u8" => IntWidth::U8,
            "u16" => IntWidth::U16,
            "u32" => IntWidth::U32,
            _ => IntWidth::I64,
        }
    }

    /// Number of value bits. Shifts with an amount outside `0..bits` trap.
    pub fn bits(self) -> u32 {
        match self {
            IntWidth::I64 => 64,
            IntWidth::U4 => 4,
            IntWidth::U8 => 8,
            IntWidth::U16 => 16,
            IntWidth::U32 => 32,
        }
    }

    /// Mask applied to a wrapped narrow result. Full width is identity.
    pub fn mask(self, v: i64) -> i64 {
        match self {
            IntWidth::I64 => v,
            IntWidth::U4 => v & 0xF,
            IntWidth::U8 => v & 0xFF,
            IntWidth::U16 => v & 0xFFFF,
            IntWidth::U32 => v & 0xFFFF_FFFF,
        }
    }
}

/// Why an integer op failed. Maps to [`VMError`] via [`trap_error`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntTrap {
    Overflow,
    DivZero,
}

/// Raise the [`VMError`] for a trap. Overflow becomes the `Trap.Overflow`
/// leaf; division by zero keeps the long-standing `DivisionByZero` variant
/// every backend already matches on.
pub fn trap_error(t: IntTrap) -> VMError {
    match t {
        IntTrap::Overflow => VMError::Trap {
            kind: "Trap.Overflow".to_string(),
        },
        IntTrap::DivZero => VMError::DivisionByZero,
    }
}

/// Full-width exact-or-trap core shared by all six trapping sites.
/// Narrow widths wrap explicitly and mask; full width uses `checked_*`.
fn binary_checked(
    a: i64,
    b: i64,
    width: IntWidth,
    full: fn(i64, i64) -> Option<i64>,
    wrap: fn(i64, i64) -> i64,
) -> Result<i64, IntTrap> {
    match width {
        IntWidth::I64 => full(a, b).ok_or(IntTrap::Overflow),
        narrow => Ok(narrow.mask(wrap(a, b))),
    }
}

/// `add`: exact at full width, wrap-and-mask at narrow widths.
pub fn checked_add(a: i64, b: i64, width: IntWidth) -> Result<i64, IntTrap> {
    binary_checked(a, b, width, i64::checked_add, i64::wrapping_add)
}

/// `sub`: exact at full width, wrap-and-mask at narrow widths.
pub fn checked_sub(a: i64, b: i64, width: IntWidth) -> Result<i64, IntTrap> {
    binary_checked(a, b, width, i64::checked_sub, i64::wrapping_sub)
}

/// `mul`: exact at full width, wrap-and-mask at narrow widths.
pub fn checked_mul(a: i64, b: i64, width: IntWidth) -> Result<i64, IntTrap> {
    binary_checked(a, b, width, i64::checked_mul, i64::wrapping_mul)
}

/// `neg`: only `-MIN` overflows, at every width the mask decides.
/// `U4..U32` of `MIN` wraps then masks exactly as before, now panic-free.
pub fn checked_neg(a: i64, width: IntWidth) -> Result<i64, IntTrap> {
    match width {
        IntWidth::I64 => a.checked_neg().ok_or(IntTrap::Overflow),
        narrow => Ok(narrow.mask(a.wrapping_neg())),
    }
}

/// Integer `div`: zero divisor is `DivZero` at every width; `MIN / -1`
/// traps `Overflow` at every width (owner rule — legacy `div` wrapped).
pub fn checked_div(a: i64, b: i64, width: IntWidth) -> Result<i64, IntTrap> {
    if b == 0 {
        return Err(IntTrap::DivZero);
    }
    if a == i64::MIN && b == -1 {
        return Err(IntTrap::Overflow);
    }
    Ok(width.mask(a.wrapping_div(b)))
}

/// Integer `mod`: zero divisor is `DivZero`; `MIN % -1` is mathematically 0
/// (`wrapping_rem` — no trap, the quotient is what overflowed, not this).
pub fn checked_mod(a: i64, b: i64, width: IntWidth) -> Result<i64, IntTrap> {
    if b == 0 {
        return Err(IntTrap::DivZero);
    }
    Ok(width.mask(a.wrapping_rem(b)))
}

/// Shift guard: an amount outside `0..width.bits()` traps `Overflow` at
/// every width (owner rule — legacy `shl`/`shr` clamped silently).
pub fn check_shift_amount(n: i64, width: IntWidth) -> Result<u32, IntTrap> {
    if n < 0 || (n as u64) >= width.bits() as u64 {
        return Err(IntTrap::Overflow);
    }
    Ok(n as u32)
}

/// `shl`: guarded amount, then wrapping shift and mask.
pub fn checked_shl(a: i64, n: i64, width: IntWidth) -> Result<i64, IntTrap> {
    let s = check_shift_amount(n, width)?;
    Ok(width.mask(a.wrapping_shl(s)))
}

/// `shr`: arithmetic shift, guarded amount, then mask.
pub fn checked_shr(a: i64, n: i64, width: IntWidth) -> Result<i64, IntTrap> {
    let s = check_shift_amount(n, width)?;
    Ok(width.mask(a.wrapping_shr(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_width_traps_and_narrow_wraps() {
        assert_eq!(
            checked_add(i64::MAX, 1, IntWidth::I64),
            Err(IntTrap::Overflow)
        );
        assert_eq!(checked_add(200, 100, IntWidth::U8), Ok(44));
        assert_eq!(
            checked_sub(i64::MIN, 1, IntWidth::I64),
            Err(IntTrap::Overflow)
        );
        assert_eq!(
            checked_mul(i64::MAX, 2, IntWidth::I64),
            Err(IntTrap::Overflow)
        );
        assert_eq!(checked_neg(i64::MIN, IntWidth::I64), Err(IntTrap::Overflow));
        assert_eq!(checked_neg(5, IntWidth::I64), Ok(-5));
        // Non-overflowing full-width values pass through untouched.
        assert_eq!(checked_add(2, 3, IntWidth::I64), Ok(5));
        assert_eq!(checked_mul(i64::MIN, 1, IntWidth::I64), Ok(i64::MIN));
        assert_eq!(
            checked_mul(-1, i64::MIN, IntWidth::I64),
            Err(IntTrap::Overflow)
        );
    }

    #[test]
    fn div_mod_edges() {
        assert_eq!(checked_div(1, 0, IntWidth::I64), Err(IntTrap::DivZero));
        assert_eq!(
            checked_div(i64::MIN, -1, IntWidth::I64),
            Err(IntTrap::Overflow)
        );
        assert_eq!(
            checked_div(i64::MIN, -1, IntWidth::U8),
            Err(IntTrap::Overflow)
        );
        assert_eq!(checked_div(7, 2, IntWidth::I64), Ok(3));
        assert_eq!(checked_mod(i64::MIN, -1, IntWidth::I64), Ok(0));
        assert_eq!(checked_mod(1, 0, IntWidth::U8), Err(IntTrap::DivZero));
    }

    #[test]
    fn shift_amounts_trap() {
        assert_eq!(checked_shl(1, 64, IntWidth::I64), Err(IntTrap::Overflow));
        assert_eq!(checked_shl(1, -1, IntWidth::I64), Err(IntTrap::Overflow));
        assert_eq!(checked_shl(1, 63, IntWidth::I64), Ok(i64::MIN));
        assert_eq!(checked_shl(1, 8, IntWidth::U8), Err(IntTrap::Overflow));
        assert_eq!(checked_shl(1, 7, IntWidth::U8), Ok(128));
        assert_eq!(checked_shr(8, 1, IntWidth::U8), Ok(4));
        assert_eq!(checked_shr(1, 64, IntWidth::I64), Err(IntTrap::Overflow));
    }
}
