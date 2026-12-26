//! LANG83 backend declaration: which standard operations the CLR (CIL) backend lowers.
//!
//! Every backend crate answers the same question for every entry of
//! [`interpreter_ir::op_registry::STANDARD_OPS`]: *do you lower this operation,
//! or do you refuse it, and why?* The answer is the [`OP_SUPPORT`] table below;
//! `lang-aot`'s `check_module_for` consults it to refuse an unsupported
//! operation **at compile time** with a typed error, instead of letting it reach
//! a lowering arm that might miscompile it.
//!
//! **What "Lowered" means here.** The **textual** `emit_il` path — the one real
//! `ilasm` + CoreCLR run, and the one `lang-aot`'s CLR column uses — emits CIL
//! for the operation. The binary `lower_iir_to_cil` path targets the 32-bit
//! in-repo `clr-simulator` and is deliberately narrower (no strings, `f64` math
//! or conversions); it is not what this table describes.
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
    // LANG83 PR6c — IEEE-754 binary64 arithmetic that never traps.
    ("f64_add", Lowered),
    ("f64_sub", Lowered),
    ("f64_mul", Lowered),
    ("f64_div", Lowered),
    ("f64_neg", Lowered),
    ("f64_signbit", Lowered),
    // LANG83 PR7b — `f64_class` inline (three `cgt.un`s on the bits);
    // `f64_digits` / `f64_exp10` call the class's synthetic helpers, which
    // share the PR6a `"R"` digit parse (textual IL path only).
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

/// Why the binary CIL path refuses the host byte ops.
const NO_BINARY_HOST_STREAMS: &str =
    "the binary CIL path (clr-simulator) has no byte streams; only the textual IL path lowers it";

/// What the **binary** `lower_iir_to_cil` path does with `name`. It differs
/// from [`op_support`] (the textual path's table) for the host byte ops only;
/// its other gaps are still reported by the lowering itself.
pub fn binary_op_support(name: &str) -> OpSupport {
    match name {
        "host_read_byte" | "host_write_byte" => Refused(NO_BINARY_HOST_STREAMS),
        other => op_support(other),
    }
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
    fn the_binary_path_refuses_the_host_byte_ops() {
        for name in ["host_read_byte", "host_write_byte"] {
            assert!(op_support(name).is_lowered(), "{name}");
            assert!(!binary_op_support(name).is_lowered(), "{name}");
        }
        assert_eq!(binary_op_support("add"), Lowered);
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
