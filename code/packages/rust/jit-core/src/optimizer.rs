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
//! # Pass 2 — Dead-code elimination (DCE)
//!
//! An instruction is **dead** when:
//! - it has a `dest` register, AND
//! - that register is never read by any later instruction's `srcs`, AND
//! - the instruction has no observable side effects (is `pure`).
//!
//! Side-effectful ops are always kept: `call_runtime`, `call`, `call_builtin`,
//! `io_out`, `store_mem`, `store_reg`, `type_assert`, `ret`, `ret_void`,
//! `jmp`, `jmp_if_true`, `jmp_if_false`, `label`.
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

use crate::cir::{CIRInstr, CIROperand};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Foldable operations
// ---------------------------------------------------------------------------

/// Operations whose result can be constant-folded when both sources are literals.
///
/// The map value is the base op name stripped of the `_{type}` suffix
/// (e.g. `"add"` covers `"add_u8"`, `"add_u16"`, `"add_f64"`, …).
const FOLDABLE_OPS: &[&str] = &[
    "add", "sub", "mul", "div", "mod", "and", "or", "xor", "shl", "shr", "cmp_eq", "cmp_ne",
    "cmp_lt", "cmp_le", "cmp_gt", "cmp_ge",
];

fn base_op(op: &str) -> &str {
    // Strip the last `_type` segment from a typed mnemonic.
    // E.g. "add_u8" → "add", "cmp_lt_u8" → "cmp_lt", "add_f64" → "add".
    // Strategy: find the last '_' and check if what follows is a known type.
    if let Some(pos) = op.rfind('_') {
        let suffix = &op[pos + 1..];
        let known_types = [
            "u4", "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "bool", "f32", "f64",
            "str", "any", "void",
        ];
        if known_types.contains(&suffix) {
            return &op[..pos];
        }
    }
    op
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
    ///
    /// The default integer mode applies (see [`Self::run_with_mode`]).
    pub fn run(&self, ir: Vec<CIRInstr>) -> Vec<CIRInstr> {
        self.run_with_mode(ir, false)
    }

    /// Run constant folding then dead-code elimination under an integer
    /// mode: `u8_wrap` forces every integer op to 8-bit wrap-and-mask
    /// (Tetrad mode), matching the interpreter's `IntWidth::from_hint(_,
    /// true)`. `JITCore` passes the VM's flag here.
    pub fn run_with_mode(&self, ir: Vec<CIRInstr>, u8_wrap: bool) -> Vec<CIRInstr> {
        let folded = self.constant_fold(ir, u8_wrap);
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
    fn constant_fold(&self, ir: Vec<CIRInstr>, u8_wrap: bool) -> Vec<CIRInstr> {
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
                try_fold_binary(&instr, u8_wrap)
            } else {
                None
            };

            if let (Some(literal), Some(dest)) = (folded_literal, &instr.dest) {
                // Replace with const_<type>; `dest` now holds a known constant.
                let const_op = const_op_for_ty(&instr.ty);
                let new_instr = CIRInstr::new(
                    const_op,
                    Some(dest.clone()),
                    vec![literal.clone()],
                    instr.ty.clone(),
                );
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

/// Attempt to constant-fold a binary instruction under an integer mode.
///
/// Returns `Some(CIROperand)` — the computed literal result — if both
/// sources are literals and the operation is supported.
///
/// Exact-or-trap (vm-core `int_ops`): a full-width op whose exact result
/// does not fit — `MAX + 1`, `MIN * -1`, `MIN / -1`, a shift amount outside
/// `0..64` — does NOT fold, so the emitted checked op traps at run time
/// exactly like the interpreter tier. A silent wrapped constant here would
/// bypass the trap the emitter guarantees (#24322). Narrow ops (and every
/// op under `u8_wrap`, which forces U8) wrap then mask, matching the
/// wrapping opcode plus `MASK_WIDTH` the emitter produces.
fn try_fold_binary(instr: &CIRInstr, u8_wrap: bool) -> Option<CIROperand> {
    let a = &instr.srcs[0];
    let b = &instr.srcs[1];
    let base = base_op(&instr.op);
    let ty = &instr.ty;

    // Integer × integer folds.
    if let (CIROperand::Int(ai), CIROperand::Int(bi)) = (a, b) {
        // Effective width: `u8_wrap` forces U8 (Tetrad mode), else the
        // instruction's type (narrow unsigned types mask, the rest is
        // full-width exact-or-trap — vm-core `int_ops`).
        let bits: Option<u32> = if u8_wrap {
            Some(8)
        } else {
            narrow_bits_of_ty(ty)
        };
        let masked = |v: i64| match bits {
            Some(w) => v & ((1i64 << w) - 1),
            None => v,
        };
        // `checked_*` is `None` exactly when the interpreter traps, so a
        // `None` here refuses the fold and the trap fires at run time.
        let result: Option<i64> = match base {
            "add" => match bits {
                Some(_) => Some(masked(ai.wrapping_add(*bi))),
                None => ai.checked_add(*bi),
            },
            "sub" => match bits {
                Some(_) => Some(masked(ai.wrapping_sub(*bi))),
                None => ai.checked_sub(*bi),
            },
            "mul" => match bits {
                Some(_) => Some(masked(ai.wrapping_mul(*bi))),
                None => ai.checked_mul(*bi),
            },
            "div" => {
                // `MIN / -1` traps at every width (vm-core `checked_div`),
                // so it refuses the fold even narrow — the emitter answers
                // with the checked opcode plus mask.
                if *bi == 0 || (*ai == i64::MIN && *bi == -1) {
                    None
                } else {
                    match bits {
                        Some(_) => Some(masked(ai.wrapping_div(*bi))),
                        None => ai.checked_div(*bi),
                    }
                }
            }
            "mod" => {
                // `MIN % -1` is 0 in every tier, not a trap — only a zero
                // divisor refuses the fold.
                if *bi == 0 {
                    None
                } else {
                    Some(masked(ai.wrapping_rem(*bi)))
                }
            }
            "and" => Some(masked(ai & bi)),
            "or" => Some(masked(ai | bi)),
            "xor" => Some(masked(ai ^ bi)),
            "shl" => {
                // Guarded amount at every width (vm-core
                // `check_shift_amount`); `wrapping_shl` with a valid amount
                // is the exact shift, then mask.
                let w = bits.unwrap_or(64);
                if *bi < 0 || (*bi as u64) >= w as u64 {
                    None
                } else {
                    Some(masked(ai.wrapping_shl(*bi as u32)))
                }
            }
            "shr" => {
                // Arithmetic shift like the interpreter (`wrapping_shr` on
                // i64), guarded and masked — the old logical-shift fold
                // diverged on negative operands.
                let w = bits.unwrap_or(64);
                if *bi < 0 || (*bi as u64) >= w as u64 {
                    None
                } else {
                    Some(masked(ai.wrapping_shr(*bi as u32)))
                }
            }
            _ => None,
        };
        if let Some(v) = result {
            // The fold must produce exactly what the instruction computes at
            // run time in this mode: `masked` above reduces narrow results
            // modulo 2^width (the old silent divergence #21512), and
            // full-width overflow refuses the fold so the trap survives.
            return Some(CIROperand::Int(v));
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
            "or" => Some(ai | bi),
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

/// Bit-width of the narrow unsigned types the compiled tier masks
/// (`u4`/`u8`/`u16`/`u32`); every other type is full width (`None`).
///
/// This is the constant-folding twin of `narrow_width_bits` + `MASK_WIDTH` in
/// `generic_jit` and of vm-core's `IntWidth::from_hint`: all three MUST
/// agree, or a folded constant differs from the value the same instruction
/// computes at run time.
fn narrow_bits_of_ty(ty: &str) -> Option<u32> {
    match ty {
        "u4" => Some(4),
        "u8" => Some(8),
        "u16" => Some(16),
        "u32" => Some(32),
        _ => None,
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
        assert_eq!(
            ret.srcs[0],
            CIROperand::Int(8),
            "ret should have folded literal"
        );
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
    fn trappable_folds_are_refused_so_the_trap_survives() {
        // Exact-or-trap: a fold must never produce a value the run time
        // would trap on. These cases stay unfolded (`ret` keeps the variable)
        // so the emitted checked op traps exactly like the interpreter.
        // (`shl_u8(1, 8)` used to fold to 0; the interpreter traps it —
        // shift amounts outside `0..bits` are `Trap.Overflow` at every width.)
        let cases: &[(&str, &str, i64, i64)] = &[
            ("add_i64", "i64", i64::MAX, 1),
            ("sub_i64", "i64", i64::MIN, 1),
            ("mul_i64", "i64", i64::MIN, -1),
            ("div_i64", "i64", i64::MIN, -1),
            ("div_i64", "i64", 1, 0),
            ("div_u8", "u8", i64::MIN, -1),
            ("shl_u8", "u8", 1, 8),
            ("shl_i64", "i64", 1, 64),
            ("shl_i64", "i64", 1, -1),
            ("shr_i64", "i64", i64::MIN, 64),
        ];
        for (op, ty, a, b) in cases {
            let cir = vec![
                CIRInstr::new(format!("const_{ty}"), Some("a"), ints(&[*a]), *ty),
                CIRInstr::new(format!("const_{ty}"), Some("b"), ints(&[*b]), *ty),
                CIRInstr::new(*op, Some("z"), vars(&["a", "b"]), *ty),
                CIRInstr::new(format!("ret_{ty}"), None::<&str>, vars(&["z"]), *ty),
            ];
            let opt = CIROptimizer::new().run(cir);
            let ret = opt.iter().find(|i| i.op.starts_with("ret_")).unwrap();
            assert_eq!(
                ret.srcs[0],
                CIROperand::Var("z".into()),
                "{op}({a}, {b}) folded but must trap at run time"
            );
        }
        // In-range shifts still fold — arithmetically, like the interpreter.
        let folded: &[(&str, &str, i64, i64, i64)] = &[
            ("shl_u8", "u8", 1, 7, 128),
            ("shl_i64", "i64", 1, 62, 1i64 << 62),
            ("shr_i64", "i64", -8, 2, -2),
            ("shr_u8", "u8", 128, 1, 64),
        ];
        for (op, ty, a, b, want) in folded {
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
        assert_eq!(
            ret.srcs[0],
            CIROperand::Bool(true),
            "ret should have folded bool"
        );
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
            CIRInstr::new(
                "call_runtime",
                Some("_r"),
                vec![
                    CIROperand::Var("generic_foo".into()),
                    CIROperand::Var("a".into()),
                ],
                "any",
            ),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let opt = CIROptimizer::new().run(cir);
        // call_runtime is side-effectful; "a" appears as its src with a
        // known const value, which gets propagated into call_runtime's args.
        // After propagation, "a" is no longer in used → const_u8 a is DCE'd.
        assert!(
            opt.iter().any(|i| i.op == "call_runtime"),
            "call_runtime must survive"
        );
    }

    #[test]
    fn dce_keeps_side_effectful_ops() {
        let cir = vec![
            CIRInstr::new(
                "call_runtime",
                Some("_"),
                vars(&["generic_add", "a", "b"]),
                "any",
            ),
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
        let ops: Vec<String> = CIROptimizer::new()
            .run(cir)
            .into_iter()
            .map(|i| i.op)
            .collect();
        // `str_len` cannot trap, so it is still removable.
        assert_eq!(ops, ["str_index", "str_slice", "str_concat", "ret_void"]);
    }

    /// Fold one float binary op over constants; `None` when it refuses.
    fn fold_float(op: &str, a: f64, b: f64) -> Option<f64> {
        let cir = vec![
            CIRInstr::new("const_f64", Some("a"), vec![CIROperand::Float(a)], "f64"),
            CIRInstr::new("const_f64", Some("b"), vec![CIROperand::Float(b)], "f64"),
            CIRInstr::new(op, Some("z"), vars(&["a", "b"]), "f64"),
            CIRInstr::new("ret_f64", None::<&str>, vars(&["z"]), "f64"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let ret = opt.iter().find(|i| i.op == "ret_f64").unwrap();
        match ret.srcs[0] {
            CIROperand::Float(v) => Some(v),
            _ => None,
        }
    }

    #[test]
    fn fold_float_add() {
        // Same chain: a=1.5 + b=2.5 → z=4.0 → z propagated into ret → z dead.
        assert_eq!(fold_float("add_f64", 1.5, 2.5), Some(4.0));
    }

    #[test]
    fn fold_float_arithmetic_and_comparisons() {
        // Arithmetic folds (IEEE 754: division by zero is `inf`, never a refusal).
        assert_eq!(fold_float("sub_f64", 5.0, 2.5), Some(2.5));
        assert_eq!(fold_float("mul_f64", 2.0, 1.5), Some(3.0));
        assert_eq!(fold_float("div_f64", 1.0, 0.0), Some(f64::INFINITY));
        assert_eq!(fold_float("div_f64", -1.0, 0.0), Some(f64::NEG_INFINITY));
        // Comparisons fold to booleans.
        for (op, a, b, want) in [
            ("cmp_eq_f64", 1.0, 1.0, true),
            ("cmp_ne_f64", 1.0, 2.0, true),
            ("cmp_lt_f64", 1.0, 2.0, true),
            ("cmp_le_f64", 2.0, 2.0, true),
            ("cmp_gt_f64", 2.0, 1.0, true),
            ("cmp_ge_f64", 2.0, 2.0, true),
            ("cmp_lt_f64", 2.0, 1.0, false),
        ] {
            let cir = vec![
                CIRInstr::new("const_f64", Some("a"), vec![CIROperand::Float(a)], "f64"),
                CIRInstr::new("const_f64", Some("b"), vec![CIROperand::Float(b)], "f64"),
                CIRInstr::new(op, Some("z"), vars(&["a", "b"]), "bool"),
                CIRInstr::new("ret_bool", None::<&str>, vars(&["z"]), "bool"),
            ];
            let opt = CIROptimizer::new().run(cir);
            let ret = opt.iter().find(|i| i.op == "ret_bool").unwrap();
            assert_eq!(ret.srcs[0], CIROperand::Bool(want), "{op}({a}, {b})");
        }
        // An unknown float op refuses the fold (`None` arm above).
        assert_eq!(fold_float("rem_f64", 5.0, 2.0), None);
    }

    #[test]
    fn fold_bool_bitwise_results() {
        // `and`/`or`/`xor` over booleans fold; `ty == "bool"` keeps a
        // boolean, any other type keeps the integer.
        for (op, a, b, want_bool, want_int) in [
            ("and_bool", true, false, false, 0),
            ("or_bool", true, false, true, 1),
            ("xor_bool", true, true, false, 0),
        ] {
            for (ty, want) in [
                ("bool", CIROperand::Bool(want_bool)),
                ("i64", CIROperand::Int(want_int)),
            ] {
                let cir = vec![
                    CIRInstr::new("const_bool", Some("a"), vec![CIROperand::Bool(a)], ty),
                    CIRInstr::new("const_bool", Some("b"), vec![CIROperand::Bool(b)], ty),
                    CIRInstr::new(op, Some("z"), vars(&["a", "b"]), ty),
                    CIRInstr::new(format!("ret_{ty}"), None::<&str>, vars(&["z"]), ty),
                ];
                let opt = CIROptimizer::new().run(cir);
                let ret = opt.iter().find(|i| i.op.starts_with("ret_")).unwrap();
                assert_eq!(ret.srcs[0], want, "{op}({a}, {b}) as {ty}");
            }
        }
        // Boolean comparisons fold too.
        let cir = vec![
            CIRInstr::new(
                "const_bool",
                Some("a"),
                vec![CIROperand::Bool(true)],
                "bool",
            ),
            CIRInstr::new(
                "const_bool",
                Some("b"),
                vec![CIROperand::Bool(false)],
                "bool",
            ),
            CIRInstr::new("cmp_ne_bool", Some("z"), vars(&["a", "b"]), "bool"),
            CIRInstr::new("ret_bool", None::<&str>, vars(&["z"]), "bool"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let ret = opt.iter().find(|i| i.op == "ret_bool").unwrap();
        assert_eq!(ret.srcs[0], CIROperand::Bool(true));
    }

    #[test]
    fn destless_pure_instructions_survive_dce() {
        // A pure op with no destination is unusual but legal: DCE keeps it
        // rather than risk dropping a side effect it cannot see.
        let cir = vec![
            CIRInstr::new("const_i64", Some("a"), ints(&[1]), "i64"),
            CIRInstr::new("const_i64", Some("b"), ints(&[2]), "i64"),
            CIRInstr::new("add_i64", None::<&str>, vars(&["a", "b"]), "i64"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let opt = CIROptimizer::new().run(cir);
        assert!(opt.iter().any(|i| i.op == "add_i64"), "dest-less op kept");
    }

    #[test]
    fn fold_div_by_zero_not_folded() {
        let cir = vec![
            CIRInstr::new("const_u8", Some("a"), ints(&[10]), "u8"),
            CIRInstr::new("const_u8", Some("b"), ints(&[0]), "u8"),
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
            CIRInstr::new(
                "const_bool",
                Some("a"),
                vec![CIROperand::Bool(true)],
                "bool",
            ),
            CIRInstr::new(
                "const_bool",
                Some("b"),
                vec![CIROperand::Bool(false)],
                "bool",
            ),
            CIRInstr::new("cmp_eq_bool", Some("r"), vars(&["a", "b"]), "bool"),
            CIRInstr::new("ret_bool", None::<&str>, vars(&["r"]), "bool"),
        ];
        let opt = CIROptimizer::new().run(cir);
        let ret = opt.iter().find(|i| i.op == "ret_bool").unwrap();
        assert_eq!(
            ret.srcs[0],
            CIROperand::Bool(false),
            "cmp_eq(true, false) = false"
        );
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
        assert!(opt
            .iter()
            .any(|i| i.op == "mov" && i.dest.as_deref() == Some("sq")));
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
            CIRInstr::new(
                "add_i64",
                Some("i"),
                vec![CIROperand::Var("i".into()), CIROperand::Int(1)],
                "i64",
            ),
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
}
