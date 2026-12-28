//! LANG83 backend declaration: which standard operations the BEAM (Erlang VM) backend lowers.
//!
//! Every backend crate answers the same question for every entry of
//! [`interpreter_ir::op_registry::STANDARD_OPS`]: *do you lower this operation,
//! or do you refuse it, and why?* The answer is the [`OP_SUPPORT`] table below;
//! `lang-aot`'s `check_module_for` consults it to refuse an unsupported
//! operation **at compile time** with a typed error, instead of letting it reach
//! a lowering arm that might miscompile it.
//!
//! **What "Lowered" means here.** `lower_iir_to_beam` emits BEAM instructions
//! for the operation (an inline BIF, or a `call_ext` into `erlang`, `math`,
//! `lists` or `io`).
//!
//! **What is Refused.** The LANG83 PR6c IEEE arithmetic (`f64_add` …
//! `f64_neg`): see [`NO_IEEE_SPECIALS`].
//!
//! Three tests keep the table honest:
//!
//! 1. `every_standard_op_is_declared` — every registry entry is declared exactly
//!    once (so adding a registry op fails this crate's CI until it decides);
//! 2. `builtin_rows_agree_with_the_builtin_table` — every Builtin row agrees with
//!    the table the lowering itself consults, so the two cannot drift;
//! 3. `lang-aot/tests/op_conformance.rs` compiles a case for every `Lowered` op
//!    through this backend, which checks the Op rows behaviourally.
//!
//! See `code/specs/LANG83-iir-standard-operation-registry.md`.

use interpreter_ir::op_registry::{
    support_from_table, OpSupport, NO_TAGGED_WORD_RUNTIME, RICH_IO_IS_LOWERED_FIRST,
};
use OpSupport::{Lowered, Refused};

/// Why the BEAM backend refuses the LANG83 PR6c IEEE arithmetic.
///
/// An Erlang float is always finite: there is no term for `+Infinity`,
/// `-Infinity` or `NaN`, and `1.0 / 0.0` (or an overflowing `*`) raises
/// `badarith`. The PR6c contract says `f64_div(1, 0)` *is* `+Infinity` and
/// never traps, so no BEAM instruction sequence can honour it; refusing at
/// compile time (`lang-aot` reports `UnsupportedOps`) is the honest answer.
/// `f64_signbit` needs no special values and is lowered (OTP 27 keeps `-0.0`
/// distinct from `0.0`).
pub const NO_IEEE_SPECIALS: &str = "BEAM floats have no +/-Infinity or NaN and Erlang \
     float arithmetic raises badarith instead of producing them, so the non-trapping IEEE \
     contract cannot be met (LANG83 PR6c)";

/// This backend's answer for every LANG83 standard operation.
pub const OP_SUPPORT: &[(&str, OpSupport)] = &[
    // ── Output: rich forms, lowered before any back end (LANG108) ──────────────────────────────────────────────────────────────
    ("print_i64", Refused(RICH_IO_IS_LOWERED_FIRST)),
    ("putchar", Refused(RICH_IO_IS_LOWERED_FIRST)),
    ("print_str", Refused(RICH_IO_IS_LOWERED_FIRST)),
    ("write_i64", Refused(RICH_IO_IS_LOWERED_FIRST)),
    // ── Strings (LANG-FULL E4) ──────────────────────────────────────────────
    ("str_const", Lowered),
    ("str_len", Lowered),
    ("str_index", Lowered),
    ("str_slice", Lowered),
    ("str_concat", Lowered),
    ("str_eq", Lowered),
    ("str_cmp", Lowered),
    // ── Arithmetic ──────────────────────────────────────────────────────────
    ("add", Lowered),
    ("sub", Lowered),
    ("mul", Lowered),
    ("div", Lowered),
    ("mod", Lowered),
    ("neg", Lowered),
    ("i64_div_floor", Lowered),
    ("i64_mod_floor", Lowered),
    // LANG83 PR4 — overflow-checked arithmetic (`Trap.Overflow`).
    ("i64_add_ovf", Lowered),
    ("i64_sub_ovf", Lowered),
    ("i64_mul_ovf", Lowered),
    ("i64_neg_ovf", Lowered),
    // ── Comparison ──────────────────────────────────────────────────────────
    ("cmp_eq", Lowered),
    ("cmp_ne", Lowered),
    ("cmp_lt", Lowered),
    ("cmp_le", Lowered),
    ("cmp_gt", Lowered),
    ("cmp_ge", Lowered),
    // ── Float math ──────────────────────────────────────────────────────────
    ("f64_sqrt", Lowered),
    ("f64_sin", Lowered),
    ("f64_cos", Lowered),
    ("f64_ln", Lowered),
    ("f64_exp", Lowered),
    ("f64_atan", Lowered),
    ("f64_tan", Lowered),
    ("f64_pow", Lowered),
    // LANG83 PR6c — BEAM floats are always finite, so the arithmetic cannot
    // produce ±Infinity or NaN; only the sign-bit test is lowered.
    ("f64_add", Refused(NO_IEEE_SPECIALS)),
    ("f64_sub", Refused(NO_IEEE_SPECIALS)),
    ("f64_mul", Refused(NO_IEEE_SPECIALS)),
    ("f64_div", Refused(NO_IEEE_SPECIALS)),
    ("f64_neg", Refused(NO_IEEE_SPECIALS)),
    ("f64_signbit", Lowered),
    // LANG83 PR7b — all three lower: `f64_class` is two exact compares with
    // ±0.0 (a BEAM float is finite, so only classes 0 and 1 occur);
    // `f64_digits` / `f64_exp10` call module-local helpers sharing the PR6a
    // `float_to_list(F, [short])` parse.
    ("f64_class", Lowered),
    ("f64_digits", Lowered),
    ("f64_exp10", Lowered),
    // ── Conversions ─────────────────────────────────────────────────────────
    ("int_to_real", Lowered),
    ("real_to_int_trunc", Lowered),
    ("real_to_int_floor", Lowered),
    // ── Dynamic values (LANG83 PR7f) ────────────────────────────────────────
    // This backend's dynamic values are structural (lang-aot lowers pairs to
    // `alloc`/`field_*` before it runs); it has no tagged-word runtime.
    ("dyn_box_int", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_unbox_int", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_tag", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_pair_new", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_pair_first", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_pair_rest", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_is_pair", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_is_nil", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_nil", Refused(NO_TAGGED_WORD_RUNTIME)),
    ("dyn_symbol", Refused(NO_TAGGED_WORD_RUNTIME)),
    // ── Errors ──────────────────────────────────────────────────────────────
    ("trap", Lowered),
    // ── Host byte I/O (LANG83 A3) ───────────────────────────────────────────
    ("host_read_byte", Lowered),
    ("host_write_byte", Lowered),
];

/// What this backend does with the standard operation `name` (LANG83).
///
/// A name the table does not declare (never a registry entry — the
/// declaration test guarantees that) is refused.
pub fn op_support(name: &str) -> OpSupport {
    support_from_table(OP_SUPPORT, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::op_registry::{check_op_support_table, OpKind, STANDARD_OPS};

    #[test]
    fn every_standard_op_is_declared() {
        check_op_support_table(OP_SUPPORT).unwrap();
    }

    #[test]
    fn pr1b_ops_are_lowered() {
        for spec in STANDARD_OPS
            .iter()
            // The rich output forms never reach a back end (LANG108).
            .filter(|s| s.is_pr1b() && !interpreter_ir::core_prelude::RICH_IO_FORMS.contains(&s.name)) {
            assert_eq!(op_support(spec.name), Lowered, "{}", spec.name);
        }
        assert!(!op_support("not_a_standard_op").is_lowered());
    }

    #[test]
    fn builtin_rows_agree_with_the_builtin_table() {
        for spec in STANDARD_OPS.iter().filter(|s| s.kind == OpKind::Builtin) {
            let in_table = crate::validate::CALL_BUILTIN_SUPPORTED_NAMES.contains(&spec.name);
            assert_eq!(
                op_support(spec.name).is_lowered(),
                in_table,
                "{}: OP_SUPPORT and the backend's own builtin table disagree",
                spec.name
            );
        }
    }
}
