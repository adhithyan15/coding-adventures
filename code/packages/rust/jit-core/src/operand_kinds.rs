//! How the interpreter reads each operand: as a name, or as a value (#22950).
//!
//! An IIR operand says what it is (`Var`, `Str`, `Int`, …) and each vm-core
//! handler decides what to make of it. The lift to CIR keeps less: a `Str`
//! becomes a `Var` ([`CIROperand::from`](crate::cir::CIROperand)), the one
//! spelling a backend has for both a register and a name. So the two tiers
//! agree only where each operand is of the kind the interpreter expects there:
//!
//! ```text
//!   jmp_if_true Str("c"), L      interpreter: the string "c" -> truthy
//!                                compiled:    register c     -> maybe not
//!   trap Var("Trap.Bounds")      interpreter: malformed trap (Custom error)
//!                                compiled:    a real Trap.Bounds
//! ```
//!
//! `JITCore` compiles a function only if every instruction passes
//! [`operand_kind_mismatch`]:
//!
//! | The interpreter reads the position | with | `Var` | `Str` | `Int`/`Bool`/`Float` |
//! |---|---|---|---|---|
//! | as a value ([`Read::Value`]) | `resolve_operand` | ok | **no** (a string value) | ok |
//! | as a `Var` name ([`Read::VarName`]) | `as_var` | ok | **no** | **no** |
//! | as a string name or literal ([`Read::StrName`]) | `Operand::Str` | **no** | ok | **no** |
//! | not at all | | ok | **no** | ok |
//!
//! It fails closed: for an op the table does not list, no `Str` is accepted.
//! (`Bytes` literals are refused before this, as `RawByteLiteral`.)

use interpreter_ir::instr::{IIRInstr, Operand};

/// How a vm-core handler reads one operand position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// `resolve_operand` (dispatch.rs:169): a register or an immediate.
    Value,
    /// `Operand::as_var` only: a name written as a variable.
    VarName,
    /// `Operand::Str` only: a name written as a string.
    StrName,
    /// `Operand::as_lit_bytes`: a string literal, `Str` or `Bytes`.
    StrLit,
}

/// One row of the table: the leading positions, then how any further
/// (variadic) argument is read.
type Reads = (&'static [Read], Option<Read>);

/// The operand reads of `op`, from vm-core's `lookup_standard`
/// (dispatch.rs:2466) and `call`. Line numbers are
/// `vm-core/src/dispatch.rs`, the handler for each row.
fn reads(op: &str) -> Option<Reads> {
    use Read::{StrLit, StrName, Value as V, VarName};
    let fixed: &'static [Read] = match op {
        // 281 handle_const, 825 handle_mov
        "const" | "mov" => &[V],
        // 292 binary_arith_handler, 318 handle_div, 345 handle_mod
        // (both operands through float_srcs 250 / int_srcs 222)
        "add" | "sub" | "mul" | "div" | "mod" => &[V, V],
        // 512 handle_neg, 508 handle_i64_neg_ovf
        "neg" | "i64_neg_ovf" => &[V],
        // 402, 418, 493-503 (checked_i64_op 468)
        "i64_div_floor" | "i64_mod_floor" | "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" => {
            &[V, V]
        }
        // 437 handle_trap: the kind, as `Operand::Str`
        "trap" => &[StrName],
        // 536 binary_bitwise_handler, 575 handle_shl, 593 handle_shr
        "and" | "or" | "xor" | "shl" | "shr" => &[V, V],
        // 559 handle_not
        "not" => &[V],
        // 612 int_cmp_handler, 637 handle_cmp_eq, 649 handle_cmp_ne
        "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => &[V, V],
        // 668 handle_label, 687 handle_jmp
        "label" | "jmp" => &[VarName],
        // 711 handle_jmp_if_true, 745 handle_jmp_if_false
        "jmp_if_true" | "jmp_if_false" => &[V, VarName],
        // 779 handle_ret (the operand is optional)
        "ret" => &[V],
        // 799, 1900, 1912: no operands. 1157 handle_alloc_bytes reads none
        // either (its size is advisory).
        "ret_void" | "safepoint" | "gc_collect" | "alloc_bytes" => &[],
        // 837 handle_load_reg, 870 handle_load_mem, 2103 handle_io_in
        "load_reg" | "load_mem" | "io_in" => &[V],
        // 852 handle_store_reg, 882 handle_store_mem, 2115 handle_io_out
        "store_reg" | "store_mem" | "io_out" => &[V, V],
        // 1171 handle_load_byte, 1190 handle_store_byte
        "load_byte" => &[V, V],
        "store_byte" => &[V, V, V],
        // 919 handle_global_load, 928 handle_global_store (global_name 910)
        "global_load" => &[StrName],
        "global_store" => &[StrName, V],
        // 994 handle_str_const: a literal (`as_lit_bytes`), never a register
        "str_const" => &[StrLit],
        // 1009-1128: string_src (983) resolves a value and requires a string
        "str_len" | "print_str" => &[V],
        "str_index" | "str_concat" | "str_eq" | "str_cmp" => &[V, V],
        "str_slice" => &[V, V, V],
        // 1222 handle_alloc_array, 1918, 1933, 1951
        "alloc_array" | "array_len" => &[V],
        "array_get" => &[V, V],
        "array_set" => &[V, V, V],
        // 1411 handle_gc_alloc (the size is optional), 1659, 1697
        "alloc" | "gc_alloc" => &[V],
        "field_load" | "gc_field_load" => &[V, V],
        "field_store" | "gc_field_store" => &[V, V, V],
        // 1302 handle_is_null, 1329 handle_box (also `unbox`)
        "is_null" | "box" | "unbox" => &[V],
        // 1996 handle_call, 2081 handle_call_builtin: srcs[0] is `as_var`,
        // every argument goes through resolve_operand.
        "call" | "call_builtin" => return Some((&[VarName], Some(V))),
        // 2134 handle_cast, 2159 handle_type_assert: the type is `as_var`,
        // and anything else there is silently replaced by the type hint.
        "cast" | "type_assert" => &[V, VarName],
        // 2226-2455 and the LANG83 float ops: every operand is a value
        "int_to_real" | "real_to_int_trunc" | "real_to_int_floor" | "f64_sqrt" | "f64_sin"
        | "f64_cos" | "f64_ln" | "f64_exp" | "f64_atan" | "f64_tan" | "f64_neg"
        | "f64_signbit" | "f64_class" | "f64_digits" | "f64_exp10" => &[V],
        "f64_pow" | "f64_add" | "f64_sub" | "f64_mul" | "f64_div" => &[V, V],
        _ => return None,
    };
    Some((fixed, None))
}

/// The position of the first operand of `instr` whose kind is not the one the
/// interpreter reads there, if any.
pub(crate) fn operand_kind_mismatch(instr: &IIRInstr) -> Option<usize> {
    let row = reads(&instr.op);
    instr.srcs.iter().enumerate().position(|(index, operand)| {
        let read = row.and_then(|(fixed, rest)| fixed.get(index).copied().or(rest));
        match read {
            Some(Read::Value) => matches!(operand, Operand::Str(_)),
            Some(Read::VarName) => !matches!(operand, Operand::Var(_)),
            Some(Read::StrName) => !matches!(operand, Operand::Str(_)),
            Some(Read::StrLit) => !matches!(operand, Operand::Str(_) | Operand::Bytes(_)),
            // Not read, or an op this table does not know: fail closed.
            None => matches!(operand, Operand::Str(_)),
        }
    })
}

/// Is `op` one the interpreter has a handler for (without any registered by a
/// language)? Anything else is `UnknownOpcode` when it is reached.
pub(crate) fn is_standard_op(op: &str) -> bool {
    reads(op).is_some()
}

/// How many operands `op` takes: the fewest and, unless variadic, the most.
///
/// Every position is required except these, which vm-core treats as optional:
///
/// | op | optional | handler |
/// |---|---|---|
/// | `ret` | `srcs[0]` (none: returns `Null`) | `handle_ret` |
/// | `alloc`, `gc_alloc` | `srcs[0]` (none: 16 bytes) | `handle_gc_alloc` |
/// | `alloc_bytes` | `srcs[0]` (never read) | `handle_alloc_bytes` |
/// | `cast`, `type_assert` | `srcs[1]` (none: the type hint) | `handle_cast`, `handle_type_assert` |
///
/// An operand past the most is one vm-core ignores. It is refused too: the
/// backend is a trait, and one that read it would not agree.
fn arity(op: &str) -> Option<(usize, Option<usize>)> {
    let (fixed, rest) = reads(op)?;
    let n = fixed.len();
    Some(match op {
        "ret" | "alloc" | "gc_alloc" => (0, Some(1)),
        "alloc_bytes" => (0, Some(1)),
        "cast" | "type_assert" => (1, Some(2)),
        _ => (n, rest.is_none().then_some(n)),
    })
}

/// `(expected, got)` when `instr` has fewer operands than its handler needs,
/// or more than it reads. `expected` is the bound that was missed.
pub(crate) fn operand_count_mismatch(instr: &IIRInstr) -> Option<(usize, usize)> {
    let (min, max) = arity(&instr.op)?;
    let got = instr.srcs.len();
    if got < min {
        Some((min, got))
    } else {
        max.filter(|&max| got > max).map(|max| (max, got))
    }
}

/// The variables `instr` reads from registers.
pub(crate) fn value_reads(instr: &IIRInstr) -> impl Iterator<Item = &str> {
    let row = reads(&instr.op);
    instr.srcs.iter().enumerate().filter_map(move |(index, operand)| {
        let read = row.and_then(|(fixed, rest)| fixed.get(index).copied().or(rest));
        match read {
            Some(Read::Value) => operand.as_var(),
            _ => None,
        }
    })
}

/// The variable `instr` writes when it completes, if any.
///
/// A `dest` on an op whose handler assigns nothing (`label`, `jmp`, a store,
/// `type_assert`, …) defines no register in the interpreter.
pub(crate) fn assigns(instr: &IIRInstr) -> Option<&str> {
    match instr.op.as_str() {
        "trap" | "label" | "jmp" | "jmp_if_true" | "jmp_if_false" | "ret" | "ret_void"
        | "store_reg" | "store_mem" | "store_byte" | "io_out" | "global_store" | "print_str"
        | "array_set" | "field_store" | "gc_field_store" | "safepoint" | "gc_collect"
        | "type_assert" => None,
        _ => instr.dest.as_deref(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(op: &str, srcs: Vec<Operand>) -> Option<usize> {
        operand_kind_mismatch(&IIRInstr::new(op, None, srcs, "any"))
    }

    fn var() -> Operand {
        Operand::Var("x".into())
    }

    fn text() -> Operand {
        Operand::Str("x".into())
    }

    #[test]
    fn a_value_position_takes_no_string() {
        assert_eq!(at("add", vec![var(), Operand::Int(1)]), None);
        assert_eq!(at("add", vec![var(), text()]), Some(1));
        assert_eq!(at("jmp_if_true", vec![text(), var()]), Some(0));
        assert_eq!(at("call", vec![var(), var(), text()]), Some(2));
        assert_eq!(at("call_builtin", vec![var(), text()]), Some(1));
    }

    #[test]
    fn a_name_position_takes_only_its_own_kind() {
        for op in ["call", "call_builtin"] {
            assert_eq!(at(op, vec![var()]), None, "{op}");
            assert_eq!(at(op, vec![text()]), Some(0), "{op}");
            assert_eq!(at(op, vec![Operand::Int(1)]), Some(0), "{op}");
        }
        for op in ["cast", "type_assert"] {
            assert_eq!(at(op, vec![var(), var()]), None, "{op}");
            assert_eq!(at(op, vec![var(), text()]), Some(1), "{op}");
        }
        for op in ["trap", "global_load", "global_store", "str_const"] {
            assert_eq!(at(op, vec![text()]), None, "{op}");
            assert_eq!(at(op, vec![var()]), Some(0), "{op}");
        }
    }

    #[test]
    fn only_a_literal_position_takes_raw_bytes() {
        let bytes = || Operand::Bytes(vec![1]);
        assert_eq!(at("str_const", vec![bytes()]), None);
        for op in ["trap", "global_load", "global_store"] {
            assert_eq!(at(op, vec![bytes()]), Some(0), "{op}");
        }
    }

    #[test]
    fn operand_counts_have_only_the_interpreters_optional_positions() {
        let count = |op: &str, n: usize| {
            operand_count_mismatch(&IIRInstr::new(op, None, vec![var(); n], "any"))
        };
        for (op, min, max) in [
            ("const", 1, 1),
            ("add", 2, 2),
            ("ret", 0, 1),
            ("alloc", 0, 1),
            ("gc_alloc", 0, 1),
            ("alloc_bytes", 0, 1),
            ("cast", 1, 2),
            ("type_assert", 1, 2),
        ] {
            for n in min..=max {
                assert_eq!(count(op, n), None, "{op} {n}");
            }
            if min > 0 {
                assert_eq!(count(op, min - 1), Some((min, min - 1)), "{op}");
            }
            assert_eq!(count(op, max + 1), Some((max, max + 1)), "{op}");
        }
        assert_eq!(count("call", 0), Some((1, 0)));
        assert_eq!(count("call_builtin", 9), None);
    }

    /// [`reads`] is a hand-written copy of what vm-core's handlers do. An op
    /// added there with no row here fails this test, instead of compiling as
    /// `UnsupportedOp` until someone notices.
    #[test]
    fn every_interpreter_op_has_a_row() {
        let missing: Vec<&str> = vm_core::dispatch::STANDARD_OPCODES
            .iter()
            .copied()
            .filter(|op| reads(op).is_none())
            .collect();
        assert!(missing.is_empty(), "no operand table row for {missing:?}");
    }

    #[test]
    fn an_unlisted_op_or_position_takes_no_string() {
        assert_eq!(at("no_such_op", vec![var(), Operand::Int(1)]), None);
        assert_eq!(at("no_such_op", vec![var(), text()]), Some(1));
        assert_eq!(at("ret_void", vec![text()]), Some(0));
        assert_eq!(at("mov", vec![var(), text()]), Some(1));
    }
}
