//! `CIROptimizer` — constant folding + dead-code elimination over CIR.
//!
//! This module is a Rust port of the Python `codegen_core.optimizer.cir_optimizer`
//! module.  It runs two lightweight passes over the `Vec<CIRInstr>` produced by
//! the specialisation pass:
//!
//! # Pass 1 — Constant folding
//!
//! If **both** source operands of a typed arithmetic or comparison instruction are
//! literal values (`CIROperand::Int`, `Float`, or `Bool`), the result is computed
//! at compile time and the instruction is replaced with a `const_<type>` instruction.
//!
//! For example:
//! ```text
//! v0 = add_u8 5, 3  [u8]   →   v0 = const_u8 8  [u8]
//! v1 = cmp_lt_u8 2, 10  [bool]   →   v1 = const_bool true  [bool]
//! ```
//!
//! An expression that would **trap** is never folded (LANG108 OP13): integer
//! folds go through [`vm_core::int_ops`], and when that reports overflow or a
//! zero divisor the instruction stays, so it traps when it runs. Folding it to
//! a wrapped value would turn a trapping program into a wrong answer (#22868).
//!
//! # Pass 2 — Dead-code elimination (DCE)
//!
//! An instruction is **dead** when:
//! - it has a `dest` register, AND
//! - that register is never read by any later instruction's `srcs`, AND
//! - the instruction has no observable side effects (is `pure`).
//!
//! Only the ops [`CIRInstr::is_pure`] lists (constants, moves, a few ops
//! that cannot fail, and integer arithmetic on literals that provably fits)
//! are ever removed.  Stores, calls, control flow and every op that can trap
//! or raise are kept, even when their result is unread.  So is every op that
//! **may trap** ([`CIRInstr::may_trap`], LANG108 OP12): a trap is observable
//! even when the result is not.
//!
//! # Usage
//!
//! ```
//! use jit_core::optimizer::CIROptimizer;
//! use jit_core::cir::{CIRInstr, CIROperand};
//!
//! let cir = vec![
//!     CIRInstr::new("const_u8", Some("x"), vec![CIROperand::Int(5)], "u8"),
//!     CIRInstr::new("const_u8", Some("y"), vec![CIROperand::Int(3)], "u8"),
//!     CIRInstr::new("add_u8",   Some("z"), vec![
//!         CIROperand::Var("x".into()),
//!         CIROperand::Var("y".into()),
//!     ], "u8"),
//!     CIRInstr::new("ret_u8",   None::<&str>, vec![CIROperand::Var("z".into())], "u8"),
//! ];
//!
//! let opt = CIROptimizer::new().run(cir);
//! // After optimisation the const instr is folded and dead loads removed.
//! assert!(opt.len() <= 4);
//! ```
//!
//! # Complexity
//!
//! Both passes are O(n) — linear in the number of instructions.  They are
//! idempotent: running twice produces the same result as running once.

use std::collections::{HashMap, HashSet};
use crate::cir::{int_op_of, split_type_suffix, CIRInstr, CIROperand};
use vm_core::int_ops;

// ---------------------------------------------------------------------------
// Foldable operations
// ---------------------------------------------------------------------------

/// Operations whose result can be constant-folded when both sources are literals.
///
/// The map value is the base op name stripped of the `_{type}` suffix
/// (e.g. `"add"` covers `"add_u8"`, `"add_u16"`, `"add_f64"`, …).
const FOLDABLE_OPS: &[&str] = &[
    "add", "sub", "mul", "div", "mod",
    "and", "or", "xor", "shl", "shr",
    "cmp_eq", "cmp_ne", "cmp_lt", "cmp_le", "cmp_gt", "cmp_ge",
];

fn base_op(op: &str) -> &str {
    split_type_suffix(op).0
}

fn is_foldable(op: &str) -> bool {
    let base = base_op(op);
    FOLDABLE_OPS.contains(&base)
}

/// True for ops that begin or end a basic block: a `label` (a join point that
/// a backward edge may reach) or any jump/branch (a block terminator).  The
/// linear constant-propagation table is cleared at these so a constant never
/// leaks across a control-flow edge into code where the register has changed.
fn is_block_boundary(op: &str) -> bool {
    matches!(op, "label" | "jmp" | "jmp_if_true" | "jmp_if_false") || op.starts_with("br_")
}

// ---------------------------------------------------------------------------
// CIROptimizer
// ---------------------------------------------------------------------------

/// Constant-folding + dead-code elimination over a CIR stream.
///
/// Construct with [`CIROptimizer::new`] and call [`CIROptimizer::run`] to
/// get the optimised list.
#[derive(Debug, Default)]
pub struct CIROptimizer;

impl CIROptimizer {
    /// Create a new `CIROptimizer`.
    pub fn new() -> Self {
        CIROptimizer
    }

    /// Run constant folding then dead-code elimination.
    ///
    /// Returns the optimised CIR.  The input `ir` is consumed.
    pub fn run(&self, ir: Vec<CIRInstr>) -> Vec<CIRInstr> {
        let folded = self.constant_fold(ir);
        self.dead_code_eliminate(folded)
    }

    // ------------------------------------------------------------------
    // Pass 1: constant folding
    // ------------------------------------------------------------------

    /// Walk `ir` and replace foldable instructions that have two literal
    /// sources with a `const_<type>` instruction.
    ///
    /// The fold is only performed when:
    /// 1. `is_foldable(instr.op)` is `true`, AND
    /// 2. `instr.srcs.len() >= 2`, AND
    /// 3. Both `srcs[0]` and `srcs[1]` are literals (not variables).
    fn constant_fold(&self, ir: Vec<CIRInstr>) -> Vec<CIRInstr> {
        // We keep a "known constant" map: register name → CIROperand literal.
        // Every `const_<t>` with a single literal source is added here so
        // subsequent instructions can propagate the constant.
        //
        // Two soundness rules govern the lifetime of an entry:
        //
        //   1. **Reassignment kills.**  When an instruction *writes* a register
        //      (has it as `dest`) without re-establishing a constant value for
        //      it, any previously-known constant for that register is now
        //      stale and MUST be dropped.  Without this, a sequence like
        //
        //          const sq = 0      ; known[sq] = 0
        //          mul   t  = x, x
        //          mov   sq = t      ; sq is reassigned — but known still says 0
        //          ret   sq          ; ← 0 wrongly propagated; sq is really t
        //
        //      mis-propagates the dead initial `0` into the `ret`, silently
        //      miscompiling any procedure whose result slot is seeded then
        //      overwritten (exactly how ALGOL function procedures lower).
        //
        //   2. **Block boundaries kill everything.**  This is a single linear
        //      pass with no control-flow graph, so a constant is only valid
        //      within its basic block.  At a `label` (a join point reachable
        //      by a backward edge) or a branch/jump (a block terminator) we
        //      clear the whole map — otherwise a constant defined before a loop
        //      would be propagated into iterations where the register has since
        //      changed.
        let mut known: HashMap<String, CIROperand> = HashMap::new();
        let mut out = Vec::with_capacity(ir.len());

        for mut instr in ir {
            // Propagate known constants into the instruction's sources.  This
            // happens first, so a branch condition / jump still sees constants
            // live within the current block before we clear at the boundary.
            for src in &mut instr.srcs {
                if let CIROperand::Var(name) = src {
                    if let Some(literal) = known.get(name) {
                        *src = literal.clone();
                    }
                }
            }

            // Try to fold if the instruction is foldable and has two literal srcs.
            let folded_literal = if is_foldable(&instr.op) && instr.srcs.len() >= 2 {
                try_fold_binary(&instr)
            } else {
                None
            };

            if let (Some(literal), Some(dest)) = (folded_literal, &instr.dest) {
                // Replace with const_<type>; `dest` now holds a known constant.
                let const_op = const_op_for_ty(&instr.ty);
                let new_instr = CIRInstr::new(const_op, Some(dest.clone()), vec![literal.clone()], instr.ty.clone());
                known.insert(dest.clone(), literal);
                out.push(new_instr);
            } else if instr.op.starts_with("const_")
                && instr.srcs.len() == 1
                && instr.srcs[0].is_literal()
            {
                // A `const_<t>` with a single literal src — record it (rule 1's
                // re-establish case: overwrites any prior binding for `dest`).
                if let Some(dest) = &instr.dest {
                    known.insert(dest.clone(), instr.srcs[0].clone());
                }
                out.push(instr);
            } else {
                // Any other write to `dest` makes a prior constant stale (rule 1).
                if let Some(dest) = &instr.dest {
                    known.remove(dest);
                }
                out.push(instr);
            }

            // Rule 2: a basic-block boundary invalidates all known constants.
            if is_block_boundary(out.last().map(|i| i.op.as_str()).unwrap_or("")) {
                known.clear();
            }
        }

        out
    }

    // ------------------------------------------------------------------
    // Pass 2: dead-code elimination
    // ------------------------------------------------------------------

    /// Remove instructions whose `dest` is never read by any later instruction.
    ///
    /// Side-effectful instructions are always kept.  The pass makes one
    /// backwards scan to build the live set, then one forwards scan to emit
    /// surviving instructions.
    fn dead_code_eliminate(&self, ir: Vec<CIRInstr>) -> Vec<CIRInstr> {
        // Build the set of all variable names that appear as a source
        // in any instruction.  A dest register is "live" if it appears
        // in this set.
        //
        // We collect into a HashSet<String> (owned) first so that the
        // subsequent `ir.into_iter()` does not create a borrow conflict.
        let used: HashSet<String> = ir
            .iter()
            .flat_map(|instr| {
                instr.srcs.iter().filter_map(|src| {
                    if let CIROperand::Var(name) = src {
                        Some(name.clone())
                    } else {
                        None
                    }
                })
            })
            .collect();

        // Emit: keep all impure instructions, and all instructions whose
        // dest is in `used`.
        ir.into_iter()
            .filter(|instr| {
                if !instr.is_pure() {
                    return true; // always keep side-effectful instructions
                }
                match &instr.dest {
                    None => true, // no dest: keep (unusual for pure; play safe)
                    Some(dest) => used.contains(dest.as_str()),
                }
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Attempt to constant-fold a binary instruction.
///
/// Returns `Some(CIROperand)` — the computed literal result — if both
/// sources are literals and the operation is supported.
fn try_fold_binary(instr: &CIRInstr) -> Option<CIROperand> {
    let a = &instr.srcs[0];
    let b = &instr.srcs[1];
    let base = base_op(&instr.op);
    let ty = &instr.ty;

    // Integer × integer folds.
    if let (CIROperand::Int(ai), CIROperand::Int(bi)) = (a, b) {
        // Arithmetic and shifts: the folded value is exactly what the compiled
        // instruction computes, because both ask `int_ops`. The width comes
        // from the mnemonic's suffix, as it does in `generic_jit`. A fault
        // (overflow, zero divisor) means "do not fold".
        if let Some(int_op) = int_op_of(base) {
            let suffix = split_type_suffix(&instr.op).1;
            // An f64-typed op over integer literals computes in floating
            // point; the integer rules do not describe it.
            if matches!(suffix, "f32" | "f64") {
                return None;
            }
            return int_ops::apply(int_op, int_ops::int_rule(suffix), *ai, *bi)
                .ok()
                .map(CIROperand::Int);
        }
        let bitwise: Option<i64> = match base {
            "and" => Some(ai & bi),
            "or"  => Some(ai | bi),
            "xor" => Some(ai ^ bi),
            _ => None,
        };
        if let Some(v) = bitwise {
            // Narrow results are reduced modulo 2^width, as at run time.
            return Some(CIROperand::Int(wrap_to_width(v, ty)));
        }
        // Boolean comparisons over integers.
        let bool_result: Option<bool> = match base {
            "cmp_eq" => Some(ai == bi),
            "cmp_ne" => Some(ai != bi),
            "cmp_lt" => Some(ai < bi),
            "cmp_le" => Some(ai <= bi),
            "cmp_gt" => Some(ai > bi),
            "cmp_ge" => Some(ai >= bi),
            _ => None,
        };
        if let Some(v) = bool_result {
            return Some(CIROperand::Bool(v));
        }
    }

    // Float × float folds.
    if let (CIROperand::Float(af), CIROperand::Float(bf)) = (a, b) {
        let result: Option<f64> = match base {
            "add" => Some(af + bf),
            "sub" => Some(af - bf),
            "mul" => Some(af * bf),
            "div" => Some(af / bf), // IEEE 754 defines x/0.0 = ±inf
            _ => None,
        };
        if let Some(v) = result {
            return Some(CIROperand::Float(v));
        }
        let bool_result: Option<bool> = match base {
            "cmp_eq" => Some(af == bf),
            "cmp_ne" => Some(af != bf),
            "cmp_lt" => Some(af < bf),
            "cmp_le" => Some(af <= bf),
            "cmp_gt" => Some(af > bf),
            "cmp_ge" => Some(af >= bf),
            _ => None,
        };
        if let Some(v) = bool_result {
            return Some(CIROperand::Bool(v));
        }
    }

    // Bool × bool for logical ops.
    if let (CIROperand::Bool(ab), CIROperand::Bool(bb)) = (a, b) {
        // Treat booleans as 0/1 for and/or/xor.
        let ai = *ab as i64;
        let bi = *bb as i64;
        let result: Option<i64> = match base {
            "and" => Some(ai & bi),
            "or"  => Some(ai | bi),
            "xor" => Some(ai ^ bi),
            _ => None,
        };
        if let Some(v) = result {
            return Some(if ty == "bool" {
                CIROperand::Bool(v != 0)
            } else {
                CIROperand::Int(v)
            });
        }
        let bool_result: Option<bool> = match base {
            "cmp_eq" => Some(ab == bb),
            "cmp_ne" => Some(ab != bb),
            _ => None,
        };
        if let Some(v) = bool_result {
            return Some(CIROperand::Bool(v));
        }
    }

    None
}

/// Reduce a bitwise result modulo 2^width for the narrow unsigned types the
/// compiled tier masks (`u4`/`u8`/`u16`/`u32`); every other type keeps full
/// machine width.
fn wrap_to_width(v: i64, ty: &str) -> i64 {
    match int_ops::int_rule(ty) {
        int_ops::IntRule::Wrap { mask } => v & mask,
        int_ops::IntRule::Checked { .. } => v,
    }
}

/// Return the `const_<type>` mnemonic for a given type string.
fn const_op_for_ty(ty: &str) -> String {
    format!("const_{ty}")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cir::{CIRInstr, CIROperand};

    fn vars(names: &[&str]) -> Vec<CIROperand> {
        names.iter().map(|n| CIROperand::Var((*n).into())).collect()
    }
    fn ints(vals: &[i64]) -> Vec<CIROperand> {
        vals.iter().map(|v| CIROperand::Int(*v)).collect()
    }

    #[test]
    fn fold_add_int_literals() {
        // After constant propagation, add_u8(a=5, b=3) is folded to const_u8 z=8.
        // Then z=8 is propagated into ret_u8 → ret_u8(8).
        // DCE then removes the const_u8 z=8 instruction because z is no longer read.
        // Expected output: just [ret_u8 _ 8].
        let cir = vec![
            CIRInstr::new("const_u8", Some("a"), ints(&[5]), "u8"),
            CIRInstr::new("const_u8", Some("b"), ints(&[3]), "u8"),
            CIRInstr::new("add_u8", Some("z"), vars(&["a", "b"]), "u8"),
            CIRInstr::new("ret_u8", None::<&str>, vars(&["z"]), "u8"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // All const instructions should be DCE'd; only the ret survives.
        assert!(opt.len() < 4, "unused constants should be eliminated");
        let ret = opt.iter().find(|i| i.op == "ret_u8").unwrap();
        // The ret's src should be the folded literal 8.
        assert_eq!(ret.srcs[0], CIROperand::Int(8), "ret should have folded literal");
    }

    #[test]
    fn folded_narrow_results_wrap_modulo_the_width() {
        // #21512: the folder used full i64 arithmetic, so `200u8 + 100u8`
        // became 300 and `0u8 - 1` became -1 in the constant pool even though
        // the same instruction, compiled, masks to 44 / 255.
        let cases: &[(&str, &str, i64, i64, i64)] = &[
            ("add_u8", "u8", 200, 100, 44),
            ("sub_u8", "u8", 0, 1, 255),
            ("mul_u8", "u8", 16, 17, 16),
            ("shl_u8", "u8", 1, 8, 0),
            ("add_u4", "u4", 15, 3, 2),
            ("sub_u4", "u4", 3, 5, 14),
            ("add_u16", "u16", 65535, 2, 1),
            // Full-width types keep full width.
            ("add_i64", "i64", 200, 100, 300),
            ("sub_i64", "i64", 0, 1, -1),
        ];
        for (op, ty, a, b, want) in cases {
            let cir = vec![
                CIRInstr::new(format!("const_{ty}"), Some("a"), ints(&[*a]), *ty),
                CIRInstr::new(format!("const_{ty}"), Some("b"), ints(&[*b]), *ty),
                CIRInstr::new(*op, Some("z"), vars(&["a", "b"]), *ty),
                CIRInstr::new(format!("ret_{ty}"), None::<&str>, vars(&["z"]), *ty),
            ];
            let opt = CIROptimizer::new().run(cir);
            let ret = opt.iter().find(|i| i.op.starts_with("ret_")).unwrap();
            assert_eq!(ret.srcs[0], CIROperand::Int(*want), "{op}({a}, {b})");
        }
    }

    #[test]
    fn fold_cmp_lt_to_bool() {
        // Same propagation chain: cmp_lt_u8(a=2, b=10) → const_bool r=true
        // → r propagated into ret → r dead → removed.
        let cir = vec![
            CIRInstr::new("const_u8", Some("a"), ints(&[2]), "u8"),
            CIRInstr::new("const_u8", Some("b"), ints(&[10]), "u8"),
            CIRInstr::new("cmp_lt_u8", Some("r"), vars(&["a", "b"]), "bool"),
            CIRInstr::new("ret_bool", None::<&str>, vars(&["r"]), "bool"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // Only ret_bool should survive; it should have the folded literal.
        let ret = opt.iter().find(|i| i.op == "ret_bool").unwrap();
        assert_eq!(ret.srcs[0], CIROperand::Bool(true), "ret should have folded bool");
    }

    #[test]
    fn no_fold_variable_srcs() {
        let cir = vec![
            CIRInstr::new("add_u8", Some("z"), vars(&["a", "b"]), "u8"),
            CIRInstr::new("ret_u8", None::<&str>, vars(&["z"]), "u8"),
        ];
        let opt = CIROptimizer::new().run(cir.clone());
        // Nothing to fold — a and b are variables, not constants.
        let z = opt.iter().find(|i| i.dest.as_deref() == Some("z")).unwrap();
        assert_eq!(z.op, "add_u8");
    }

    #[test]
    fn dce_removes_unused_const() {
        // "dead" is never read.  "live" IS read by ret_u8, but constant
        // propagation substitutes `live=1` into ret_u8, making live also
        // dead after DCE.  Only the ret instruction survives.
        let cir = vec![
            CIRInstr::new("const_u8", Some("dead"), ints(&[99]), "u8"),
            CIRInstr::new("const_u8", Some("live"), ints(&[1]), "u8"),
            CIRInstr::new("ret_u8", None::<&str>, vars(&["live"]), "u8"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // Both "dead" and "live" are eliminated by propagation + DCE.
        assert!(opt.iter().all(|i| i.dest.as_deref() != Some("dead")));
        assert!(opt.iter().all(|i| i.dest.as_deref() != Some("live")));
        // The ret instruction remains with its propagated literal.
        let ret = opt.iter().find(|i| i.op == "ret_u8").unwrap();
        assert_eq!(ret.srcs[0], CIROperand::Int(1));
    }

    #[test]
    fn dce_keeps_live_variable_read_by_non_const_instr() {
        // When a variable is consumed by a non-const, non-ret instruction,
        // the DCE should keep it.
        let cir = vec![
            CIRInstr::new("const_u8", Some("a"), ints(&[5]), "u8"),
            // Use a call_runtime with "a" as a variable src — call_runtime is
            // side-effectful so it won't be propagated away.
            CIRInstr::new("call_runtime", Some("_r"), vec![
                CIROperand::Var("generic_foo".into()),
                CIROperand::Var("a".into()),
            ], "any"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // call_runtime is side-effectful; "a" appears as its src with a
        // known const value, which gets propagated into call_runtime's args.
        // After propagation, "a" is no longer in used → const_u8 a is DCE'd.
        assert!(opt.iter().any(|i| i.op == "call_runtime"), "call_runtime must survive");
    }

    #[test]
    fn dce_keeps_side_effectful_ops() {
        let cir = vec![
            CIRInstr::new("call_runtime", Some("_"), vars(&["generic_add", "a", "b"]), "any"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // call_runtime is impure — kept even though `_` is never read.
        assert_eq!(opt.len(), 2);
    }

    /// LANG83 PR5a: an unused string read may still trap (`Trap.Bounds` out of
    /// range, `Trap.Overflow` past the ceiling), so DCE keeps it. Before PR5a
    /// all three were pure and this stream shrank to the `ret_void`.
    #[test]
    fn dce_keeps_unused_trapping_string_ops() {
        let cir = vec![
            CIRInstr::new("str_index", Some("b"), vars(&["s", "i"]), "i64"),
            CIRInstr::new("str_slice", Some("t"), vars(&["s", "i", "j"]), "str"),
            CIRInstr::new("str_concat", Some("u"), vars(&["s", "s"]), "str"),
            CIRInstr::new("str_len", Some("n"), vars(&["s"]), "i64"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let ops: Vec<String> = CIROptimizer::new().run(cir).into_iter().map(|i| i.op).collect();
        // `str_len` cannot trap, but raises on a non-string, so it stays too.
        assert_eq!(ops, ["str_index", "str_slice", "str_concat", "str_len", "ret_void"]);
    }

    #[test]
    fn fold_float_add() {
        // Same chain: a=1.5 + b=2.5 → z=4.0 → z propagated into ret → z dead.
        let cir = vec![
            CIRInstr::new("const_f64", Some("a"), vec![CIROperand::Float(1.5)], "f64"),
            CIRInstr::new("const_f64", Some("b"), vec![CIROperand::Float(2.5)], "f64"),
            CIRInstr::new("add_f64", Some("z"), vars(&["a", "b"]), "f64"),
            CIRInstr::new("ret_f64", None::<&str>, vars(&["z"]), "f64"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // Only ret_f64 should survive; src should be the folded float literal.
        let ret = opt.iter().find(|i| i.op == "ret_f64").unwrap();
        if let CIROperand::Float(v) = ret.srcs[0] {
            assert!((v - 4.0).abs() < 1e-9, "folded float should be 4.0, got {v}");
        } else {
            panic!("expected Float operand in ret, got {:?}", ret.srcs[0]);
        }
    }

    #[test]
    fn fold_div_by_zero_not_folded() {
        let cir = vec![
            CIRInstr::new("const_u8", Some("a"), ints(&[10]), "u8"),
            CIRInstr::new("const_u8", Some("b"), ints(&[0]),  "u8"),
            CIRInstr::new("div_u8", Some("z"), vars(&["a", "b"]), "u8"),
            CIRInstr::new("ret_u8", None::<&str>, vars(&["z"]), "u8"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // Div by zero: not folded — keep the original div instruction.
        let z = opt.iter().find(|i| i.dest.as_deref() == Some("z")).unwrap();
        assert_eq!(z.op, "div_u8");
    }

    #[test]
    fn fold_bool_eq() {
        // cmp_eq_bool(true, false) → false; r=false propagated into ret → r dead.
        let cir = vec![
            CIRInstr::new("const_bool", Some("a"), vec![CIROperand::Bool(true)], "bool"),
            CIRInstr::new("const_bool", Some("b"), vec![CIROperand::Bool(false)], "bool"),
            CIRInstr::new("cmp_eq_bool", Some("r"), vars(&["a", "b"]), "bool"),
            CIRInstr::new("ret_bool", None::<&str>, vars(&["r"]), "bool"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let ret = opt.iter().find(|i| i.op == "ret_bool").unwrap();
        assert_eq!(ret.srcs[0], CIROperand::Bool(false), "cmp_eq(true, false) = false");
    }

    #[test]
    fn idempotent_second_run() {
        let cir = vec![
            CIRInstr::new("const_u8", Some("a"), ints(&[4]), "u8"),
            CIRInstr::new("const_u8", Some("b"), ints(&[6]), "u8"),
            CIRInstr::new("add_u8", Some("z"), vars(&["a", "b"]), "u8"),
            CIRInstr::new("ret_u8", None::<&str>, vars(&["z"]), "u8"),
        ];
        let opt1 = CIROptimizer::new().run(cir.clone());
        let opt2 = CIROptimizer::new().run(opt1.clone());
        assert_eq!(opt1.len(), opt2.len(), "second run should be a no-op");
    }

    #[test]
    fn base_op_strips_type_suffix() {
        assert_eq!(base_op("add_u8"), "add");
        assert_eq!(base_op("cmp_lt_u32"), "cmp_lt");
        assert_eq!(base_op("add_f64"), "add");
        assert_eq!(base_op("label"), "label");
    }

    #[test]
    fn empty_cir_ok() {
        let opt = CIROptimizer::new().run(vec![]);
        assert!(opt.is_empty());
    }

    #[test]
    fn reassignment_kills_stale_constant() {
        // Regression: a result slot seeded with a constant and then overwritten
        // must NOT propagate the dead seed.  This is exactly how an ALGOL
        // function procedure lowers — `const sq = 0; …; mov sq = t; ret sq` —
        // and the stale-constant bug silently returned 0 instead of the result.
        let cir = vec![
            CIRInstr::new("const_i64", Some("sq"), ints(&[0]), "i64"),
            CIRInstr::new("mul_i64", Some("t"), vars(&["x", "x"]), "i64"),
            CIRInstr::new("mov", Some("sq"), vars(&["t"]), "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vars(&["sq"]), "i64"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let ret = opt.iter().find(|i| i.op == "ret_i64").unwrap();
        // The ret must read the register `sq` (now holding `t`), NOT the dead 0.
        assert_eq!(
            ret.srcs[0],
            CIROperand::Var("sq".into()),
            "ret must not propagate the overwritten constant"
        );
        // The `mov` writing the live value must survive.
        assert!(opt.iter().any(|i| i.op == "mov" && i.dest.as_deref() == Some("sq")));
    }

    #[test]
    fn constants_do_not_cross_a_label() {
        // A constant defined before a loop header must not be propagated past
        // the `label` (a backward-edge join point): inside the loop the
        // register may already hold a different value.
        let cir = vec![
            CIRInstr::new("const_i64", Some("i"), ints(&[0]), "i64"),
            CIRInstr::new("label", None::<&str>, vars(&["loop_top"]), "any"),
            // First use of `i` inside the block must stay a Var, not 0.
            CIRInstr::new("add_i64", Some("i"), vec![
                CIROperand::Var("i".into()),
                CIROperand::Int(1),
            ], "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vars(&["i"]), "i64"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let add = opt.iter().find(|i| i.op == "add_i64").unwrap();
        assert_eq!(
            add.srcs[0],
            CIROperand::Var("i".into()),
            "constant must not leak across the label into the loop body"
        );
    }

    #[test]
    fn straight_line_constant_still_propagates_within_block() {
        // The boundary/reassignment rules must not over-clear: a plain
        // straight-line constant still folds and propagates.
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), ints(&[6]), "i64"),
            CIRInstr::new("const_i64", Some("b"), ints(&[7]), "i64"),
            CIRInstr::new("mul_i64", Some("z"), vars(&["a", "b"]), "i64"),
            CIRInstr::new("ret_i64", None::<&str>, vars(&["z"]), "i64"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let ret = opt.iter().find(|i| i.op == "ret_i64").unwrap();
        assert_eq!(ret.srcs[0], CIROperand::Int(42), "6 * 7 should fold to 42");
    }

    // ── LANG108 OP12 / OP13: trapping ops are neither folded nor deleted ───

    /// `z = op(literals…)` at `ty`, with the result returned or ignored.
    fn literal_program(op: &str, ty: &str, operands: &[i64], used: bool) -> Vec<CIRInstr> {
        let ret = if used { vars(&["z"]) } else { ints(&[0]) };
        vec![
            CIRInstr::new(format!("{op}_{ty}"), Some("z"), ints(operands), ty),
            CIRInstr::new(format!("ret_{ty}"), None::<&str>, ret, ty),
        ]
    }

    #[test]
    fn an_expression_that_would_trap_is_not_folded_and_not_deleted() {
        let (min, max) = (i64::MIN, i64::MAX);
        let cases: &[(&str, &str, &[i64])] = &[
            ("add", "i64", &[max, 1]),
            ("add", "i8", &[127, 1]),
            ("sub", "i64", &[min, 1]),
            ("sub", "i16", &[-32768, 1]),
            ("mul", "i64", &[max, 2]),
            ("mul", "i32", &[65536, 65536]),
            ("neg", "i64", &[min]),
            ("neg", "i8", &[-128]),
            ("div", "i64", &[min, -1]),
            ("div", "i64", &[1, 0]),
            ("div", "u8", &[1, 0]),
            ("mod", "i64", &[1, 0]),
            ("shl", "i64", &[1, 63]),
            ("shl", "i64", &[1, 64]),
            ("shr", "i64", &[1, -1]),
        ];
        for &(op, ty, operands) in cases {
            for used in [true, false] {
                let out = CIROptimizer::new().run(literal_program(op, ty, operands, used));
                assert_eq!(out[0].op, format!("{op}_{ty}"), "{op}_{ty} {operands:?} used={used}");
                assert_eq!(out.len(), 2, "{op}_{ty} {operands:?} used={used}");
            }
        }
    }

    #[test]
    fn an_expression_that_cannot_trap_is_still_folded_or_deleted() {
        for (op, ty, a, b, want) in [
            ("add", "i64", i64::MAX - 1, 1, i64::MAX),
            ("div", "i64", i64::MIN, 1, i64::MIN),
            ("mod", "i64", i64::MIN, -1, 0),
            ("shl", "i64", -1, 63, i64::MIN),
            // `shr` is arithmetic, as in the interpreter (it used to fold as
            // a logical shift).
            ("shr", "i64", -8, 1, -4),
        ] {
            let out = CIROptimizer::new().run(literal_program(op, ty, &[a, b], true));
            assert_eq!(out.len(), 1, "{op}: folded then dead");
            assert_eq!(out[0].srcs[0], CIROperand::Int(want), "{op}");
        }
        // Unused `neg` of a literal that fits: proven safe, so deleted.
        let out = CIROptimizer::new().run(literal_program("neg", "i64", &[5], false));
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn an_unused_op_on_variables_is_kept_even_when_it_cannot_trap() {
        // The wrapping, float and ordered-compare forms cannot trap, but
        // `vm-core` raises on a wrong operand type, so they stay too.
        for (op, ty) in [
            ("add_i64", "i64"),
            ("sub_i32", "i32"),
            ("mul_u64", "u64"),
            ("neg_i64", "i64"),
            ("div_u8", "u8"),
            ("mod_i64", "i64"),
            ("shl_i64", "i64"),
            ("add_u8", "u8"),
            ("neg_u32", "u32"),
            ("add_f64", "f64"),
            ("div_f64", "f64"),
            ("cmp_lt_i64", "bool"),
        ] {
            let out = CIROptimizer::new().run(vec![
                CIRInstr::new(op, Some("z"), vars(&["a", "b"]), ty),
                CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
            ]);
            assert_eq!(out.len(), 2, "{op} must not be deleted");
        }
    }

    /// #22868: each of these can trap, so an unused one must survive.
    #[test]
    fn unused_trapping_memory_and_conversion_ops_are_kept() {
        for (op, has_dest) in [
            ("array_get", true),
            ("array_set", false),
            ("alloc_array", true),
            ("alloc_bytes", true),
            ("load_byte", true),
            ("store_byte", false),
            ("real_to_int_trunc", true),
            ("real_to_int_floor", true),
            ("array_len", true),
            ("field_load", true),
        ] {
            let dest = has_dest.then_some("z");
            let out = CIROptimizer::new().run(vec![
                CIRInstr::new(op, dest, vars(&["a", "i"]), "i64"),
                CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
            ]);
            assert_eq!(out.len(), 2, "{op} must not be deleted");
        }
    }
}
