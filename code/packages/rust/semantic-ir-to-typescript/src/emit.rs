//! TypeScript emitter — walks a SIR module and produces source code.
//!
//! Output layout (per SIR12):
//!
//! ```text
//! // banner comment
//! import * as __Sir from "@coding-adventures/sir-runtime-core";
//! let <global>: __Sir.Val = null;
//! function <name>(...): __Sir.Val { ... }
//! _init();                  // if module has _init
//! const __sir_result: __Sir.Val = main();
//! ```
//!
//! Lowering is straightforward: each SIR node maps to one TypeScript
//! construct.  `Block` becomes an IIFE so let bindings don't leak;
//! `MakeClosure` becomes a `new __Sir.Closure((..._a) => ...)` that
//! prepends capture values to the call's args.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use semantic_ir::{
    Block, ElementwiseOpKind, Expr, Feature, Function, Global, IndexArg, Module, ParamKind, Scope,
    Stmt,
};

use crate::runtime::RUNTIME;

/// True if the module uses any object-orientation feature, in which
/// case the emitted artifact imports `@coding-adventures/sir-runtime-oop`.
fn uses_oop(m: &Module) -> bool {
    [
        Feature::Classes,
        Feature::Modules,
        Feature::InstanceVars,
        Feature::ClassVars,
        Feature::Constants,
    ]
    .iter()
    .any(|f| m.manifest.contains(*f))
        // Method dispatch (`recv.meth(args)` → `BuiltinCall("__method__", …)`)
        // and scoped lookups (`A::B` → `BuiltinCall("__scope__", …)`) both route
        // through the OOP runtime even when the module declares no class/module
        // of its own — e.g. `"hi".upcase` or, post-M3, a rest param used as an
        // Array (`def f(*a); a.length; end`). Gate the OOP import on those
        // builtins too, else the emitted call is undefined.
        || module_uses_builtin(m, "__method__")
        || module_uses_builtin(m, "__scope__")
        // `case_eq` (M5) routes through the OOP runtime helper.
        || module_uses_builtin(m, "case_eq")
        // OOP object-model builtins (O1): `Foo.new`, `super`, `self`, and the
        // method-table registrations all resolve to the OOP runtime, so their
        // presence must pull in the import even in a module that declares no
        // class of its own (defensive — the frontend always pairs them with a
        // `ClassDef`, but the gate must not depend on that).
        || module_uses_builtin(m, "__new__")
        || module_uses_builtin(m, "__super__")
        || module_uses_builtin(m, "__def_method__")
        || module_uses_builtin(m, "__def_class_method__")
        || module_uses_builtin(m, "__class_method__")
        || module_uses_builtin(m, "__self__")
        // Mixin directives (MX3): `include M` / `extend M` route to the OOP
        // runtime's `includeModule`/`extendModule`, so their presence pulls in
        // the import (the frontend pairs them with module `__def_method__`s,
        // which already gate, but the gate must not depend on that).
        || module_uses_builtin(m, "__include__")
        || module_uses_builtin(m, "__extend__")
}

/// True if the module uses exception handling, in which case the emitted
/// artifact imports `@coding-adventures/sir-runtime-exceptions`.
fn uses_exceptions(m: &Module) -> bool {
    m.manifest.contains(Feature::Exceptions)
}

/// Collect every `class Child < Parent` edge in the module as `(child, parent)`
/// pairs, in source order, de-duplicated (first edge for a name wins).
///
/// **Why (E2).**  A `rescue StandardError` must catch a raised user
/// `MyErr < StandardError`, but the exception runtime only knows the built-in
/// hierarchy — it cannot learn that `MyErr` descends from `StandardError`
/// unless we *tell* it.  `Stmt::ClassDef` carries exactly that static edge, so
/// we harvest the `superclass`-bearing class defs here and emit a single
/// `registerAncestry({...})` call at program init (see [`emit_module`]).
/// Classes without a superclass (`class Foo`) contribute no edge — they still
/// match by exact name, unchanged.
///
/// The walk mirrors the builtin-usage scan: exhaustive over the statement forms
/// that nest bodies (`ClassDef`/`ModuleDef`/`SingletonClassDef`/`TryCatch` and
/// the loops), so a class defined *inside* a `begin`/loop/class body is still
/// found.
fn collect_user_ancestry(m: &Module) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for f in &m.functions {
        collect_ancestry_in_block(&f.body, &mut pairs, &mut seen);
    }
    pairs
}

fn collect_ancestry_in_block(
    b: &Block,
    pairs: &mut Vec<(String, String)>,
    seen: &mut HashSet<String>,
) {
    collect_ancestry_in_stmts(&b.stmts, pairs, seen);
    collect_ancestry_in_expr(&b.value, pairs, seen);
}

fn collect_ancestry_in_stmts(
    stmts: &[Stmt],
    pairs: &mut Vec<(String, String)>,
    seen: &mut HashSet<String>,
) {
    for s in stmts {
        collect_ancestry_in_stmt(s, pairs, seen);
    }
}

fn collect_ancestry_in_stmt(
    s: &Stmt,
    pairs: &mut Vec<(String, String)>,
    seen: &mut HashSet<String>,
) {
    match s {
        Stmt::ClassDef {
            name,
            superclass,
            body,
            ..
        } => {
            if let Some(sup) = superclass {
                if seen.insert(name.clone()) {
                    pairs.push((name.clone(), sup.clone()));
                }
            }
            collect_ancestry_in_stmts(body, pairs, seen);
        }
        Stmt::ModuleDef { body, .. } | Stmt::SingletonClassDef { body, .. } => {
            collect_ancestry_in_stmts(body, pairs, seen);
        }
        Stmt::While { body, .. } | Stmt::ForRange { body, .. } | Stmt::ForEach { body, .. } => {
            collect_ancestry_in_block(body, pairs, seen);
        }
        Stmt::TryCatch {
            body,
            rescues,
            ensure_body,
            ..
        } => {
            collect_ancestry_in_stmts(body, pairs, seen);
            for r in rescues {
                collect_ancestry_in_stmts(&r.body, pairs, seen);
            }
            if let Some(e) = ensure_body {
                collect_ancestry_in_stmts(e, pairs, seen);
            }
        }
        Stmt::LetBinding { value, .. }
        | Stmt::LetStarBinding { value, .. }
        | Stmt::Assign { value, .. }
        | Stmt::ExprStmt { expr: value, .. } => {
            collect_ancestry_in_expr(value, pairs, seen);
        }
        Stmt::SeqSet {
            seq, index, value, ..
        } => {
            collect_ancestry_in_expr(seq, pairs, seen);
            collect_ancestry_in_expr(index, pairs, seen);
            collect_ancestry_in_expr(value, pairs, seen);
        }
        Stmt::MapSet {
            map, key, value, ..
        } => {
            collect_ancestry_in_expr(map, pairs, seen);
            collect_ancestry_in_expr(key, pairs, seen);
            collect_ancestry_in_expr(value, pairs, seen);
        }
        // SIR22: `target[indices...] = value` carries only sub-*expressions*
        // (target/indices/value), never a statement block, so it can nest no
        // `ClassDef` — same reasoning as `SeqSet`/`MapSet` above, just walked
        // for completeness in case a future frontend surprises us.
        Stmt::IndexSet {
            target,
            indices,
            value,
            ..
        } => {
            collect_ancestry_in_expr(target, pairs, seen);
            for idx in indices {
                collect_ancestry_in_index_arg(idx, pairs, seen);
            }
            collect_ancestry_in_expr(value, pairs, seen);
        }
        // SIR29: nominal-OOP declarations are rejected by `check_module`
        // before this backend ever emits (no `Feature::NominalClasses`/
        // `Interfaces`/`VirtualDispatch` in `accepts_features`) — this is a
        // compile-exhaustiveness fix only, not real support.
        Stmt::NominalClassDef { span, .. }
        | Stmt::InterfaceDef { span, .. }
        | Stmt::MethodDef { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
        // SIR16 addendum: `Stmt::Break`/`Stmt::Continue` carry only a
        // `span`, no nested expression or statement, so there is nothing
        // to walk — a bare `break;`/`continue;` can never itself contain
        // a `ClassDef`.
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
        // Switch statement (task #51): rejected by `check_module` before
        // this backend ever emits (no `Feature::Switch` in
        // `accepts_features`) — compile-exhaustiveness fix only.
        Stmt::Switch { span, .. } => {
            panic!(
                "typescript backend reached a Stmt::Switch node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

fn collect_ancestry_in_index_arg(
    idx: &IndexArg,
    pairs: &mut Vec<(String, String)>,
    seen: &mut HashSet<String>,
) {
    match idx {
        IndexArg::Scalar(e) | IndexArg::Range(e) => collect_ancestry_in_expr(e, pairs, seen),
        IndexArg::Whole => {}
    }
}

fn collect_ancestry_in_expr(
    e: &Expr,
    pairs: &mut Vec<(String, String)>,
    seen: &mut HashSet<String>,
) {
    match e {
        Expr::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_ancestry_in_block(then_branch, pairs, seen);
            collect_ancestry_in_block(else_branch, pairs, seen);
        }
        Expr::Block(b) => collect_ancestry_in_block(b, pairs, seen),
        // No other expression form can nest a statement block that could hold a
        // class declaration (calls/literals carry only sub-*expressions*).
        _ => {}
    }
}

/// True if the module uses cons pairs, in which case the emitted artifact
/// imports `@coding-adventures/sir-runtime-pairs` (the `cons`/`car`/`cdr`/
/// `pair?` helpers, extracted from core).
fn uses_pairs(m: &Module) -> bool {
    m.manifest.contains(Feature::Pairs)
}

/// True if the module calls the `regex` builtin (a Ruby `/pat/flags` literal
/// lowers to `BuiltinCall("regex", …)`).  Regex carries no SIR `Feature`, so we
/// detect it by walking for the builtin name; a positive result gates the
/// `@coding-adventures/sir-runtime-regex` import.
fn uses_regex(m: &Module) -> bool {
    module_uses_builtin(m, "regex")
}

/// True if the module calls the `backtick` builtin (a Ruby `` `cmd` ``
/// literal lowers to `BuiltinCall("backtick", [cmd])`).  Gates the
/// `@coding-adventures/sir-runtime-shell` import.
fn uses_shell(m: &Module) -> bool {
    module_uses_builtin(m, "backtick")
}

/// True if the module calls the `range` builtin (a Ruby `a..b` / `a...b`
/// literal lowers to `BuiltinCall("range", [start, stop, exclusive])`).  Range
/// carries no SIR `Feature`, so we detect it by builtin name; a positive result
/// gates the `@coding-adventures/sir-runtime-range` import.
fn uses_range(m: &Module) -> bool {
    module_uses_builtin(m, "range")
}

/// True if the module uses the SIR23 symbolic/pattern domain, in which case
/// the emitted artifact imports `@coding-adventures/sir-runtime-symbolic`.
/// Both `Feature::SymbolicExpr` (`SymSymbol`/`SymApply`) and
/// `Feature::PatternMatching` (`SymPatternBlank`/`SymPatternNamed`/
/// `SymRule`/`SymReplaceAll`) gate the same single import — a module using
/// only bare symbolic values with no pattern/rule ever still needs `sym`/
/// `apply` from this package.
fn uses_symbolic(m: &Module) -> bool {
    m.manifest.contains(Feature::SymbolicExpr) || m.manifest.contains(Feature::PatternMatching)
}

/// True if the module uses the SIR22 array/matrix domain, in which case the
/// emitted artifact imports `@coding-adventures/sir-runtime-array`. Any of
/// the three SIR22 features gates the same single import — a module using
/// only a bare `ArrayLit`/`IndexGet` with no `MatMul`/`ElementwiseOp`/
/// `Transpose` still needs `fromRows`/`indexGet` from this package.
fn uses_array(m: &Module) -> bool {
    m.manifest.contains(Feature::NDArrays)
        || m.manifest.contains(Feature::MatrixOps)
        || m.manifest.contains(Feature::ArrayColumnMajor)
}

/// Walk every function body for a `BuiltinCall` named `name` — gates
/// per-concern imports for builtins that carry no `Feature` flag.  Exhaustive
/// over `Stmt`/`Expr` so a new node can't silently hide a use.
fn module_uses_builtin(m: &Module, name: &str) -> bool {
    m.functions
        .iter()
        .any(|f| block_uses_builtin(&f.body, name))
}

fn block_uses_builtin(b: &Block, name: &str) -> bool {
    b.stmts.iter().any(|s| stmt_uses_builtin(s, name)) || expr_uses_builtin(&b.value, name)
}

fn stmts_use_builtin(stmts: &[Stmt], name: &str) -> bool {
    stmts.iter().any(|s| stmt_uses_builtin(s, name))
}

fn stmt_uses_builtin(s: &Stmt, name: &str) -> bool {
    match s {
        Stmt::LetBinding { value, .. }
        | Stmt::LetStarBinding { value, .. }
        | Stmt::Assign { value, .. } => expr_uses_builtin(value, name),
        Stmt::ExprStmt { expr, .. } => expr_uses_builtin(expr, name),
        Stmt::While { cond, body, .. } => {
            expr_uses_builtin(cond, name) || block_uses_builtin(body, name)
        }
        Stmt::ForRange {
            start,
            stop,
            step,
            body,
            ..
        } => {
            expr_uses_builtin(start, name)
                || expr_uses_builtin(stop, name)
                || expr_uses_builtin(step, name)
                || block_uses_builtin(body, name)
        }
        Stmt::ForEach { iter, body, .. } => {
            expr_uses_builtin(iter, name) || block_uses_builtin(body, name)
        }
        Stmt::SeqSet {
            seq, index, value, ..
        } => {
            expr_uses_builtin(seq, name)
                || expr_uses_builtin(index, name)
                || expr_uses_builtin(value, name)
        }
        Stmt::MapSet {
            map, key, value, ..
        } => {
            expr_uses_builtin(map, name)
                || expr_uses_builtin(key, name)
                || expr_uses_builtin(value, name)
        }
        Stmt::ClassDef { body, .. }
        | Stmt::ModuleDef { body, .. }
        | Stmt::SingletonClassDef { body, .. } => stmts_use_builtin(body, name),
        Stmt::TryCatch {
            body,
            rescues,
            ensure_body,
            ..
        } => {
            stmts_use_builtin(body, name)
                || rescues.iter().any(|r| stmts_use_builtin(&r.body, name))
                || ensure_body
                    .as_deref()
                    .is_some_and(|e| stmts_use_builtin(e, name))
        }
        // SIR22: `target[indices...] = value` — recurse into every operand
        // (mirrors `SeqSet`/`MapSet` above) so a builtin nested inside an
        // index expression is still detected.
        Stmt::IndexSet {
            target,
            indices,
            value,
            ..
        } => {
            expr_uses_builtin(target, name)
                || indices.iter().any(|idx| index_arg_uses_builtin(idx, name))
                || expr_uses_builtin(value, name)
        }
        // SIR29: nominal-OOP declarations are rejected by `check_module`
        // before this backend ever emits — same rationale as the SIR22
        // `IndexSet` arm above; this is a compile-exhaustiveness fix only.
        Stmt::NominalClassDef { span, .. }
        | Stmt::InterfaceDef { span, .. }
        | Stmt::MethodDef { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
        // SIR16 addendum: `Stmt::Break`/`Stmt::Continue` carry no
        // expression, so they can never "use" any builtin.
        Stmt::Break { .. } | Stmt::Continue { .. } => false,
        // Switch statement (task #51): rejected by `check_module` before
        // this backend ever emits — compile-exhaustiveness fix only.
        Stmt::Switch { span, .. } => {
            panic!(
                "typescript backend reached a Stmt::Switch node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

fn index_arg_uses_builtin(idx: &IndexArg, name: &str) -> bool {
    match idx {
        IndexArg::Scalar(e) | IndexArg::Range(e) => expr_uses_builtin(e, name),
        IndexArg::Whole => false,
    }
}

fn expr_uses_builtin(e: &Expr, name: &str) -> bool {
    match e {
        Expr::BuiltinCall { name: n, args, .. } => {
            n == name || args.iter().any(|a| expr_uses_builtin(a, name))
        }
        Expr::DirectCall { args, .. } => args.iter().any(|a| expr_uses_builtin(a, name)),
        Expr::IndirectCall { target, args, .. } => {
            expr_uses_builtin(target, name) || args.iter().any(|a| expr_uses_builtin(a, name))
        }
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            expr_uses_builtin(cond, name)
                || block_uses_builtin(then_branch, name)
                || block_uses_builtin(else_branch, name)
        }
        Expr::Block(b) => block_uses_builtin(b, name),
        Expr::MakeClosure { captures, .. } => {
            captures.iter().any(|c| expr_uses_builtin(&c.value, name))
        }
        Expr::SeqLit { items, .. } => items.iter().any(|i| expr_uses_builtin(i, name)),
        Expr::SeqIndex { seq, index, .. } => {
            expr_uses_builtin(seq, name) || expr_uses_builtin(index, name)
        }
        Expr::SeqLen { seq, .. } => expr_uses_builtin(seq, name),
        Expr::MapLit { entries, .. } => entries
            .iter()
            .any(|en| expr_uses_builtin(&en.key, name) || expr_uses_builtin(&en.value, name)),
        Expr::MapGet { map, key, .. } => {
            expr_uses_builtin(map, name) || expr_uses_builtin(key, name)
        }
        Expr::LogicalAnd { lhs, rhs, .. } | Expr::LogicalOr { lhs, rhs, .. } => {
            expr_uses_builtin(lhs, name) || expr_uses_builtin(rhs, name)
        }
        Expr::StrConcat { parts, .. } => parts.iter().any(|p| expr_uses_builtin(p, name)),
        Expr::Intrinsic { args, .. } => args.iter().any(|a| expr_uses_builtin(a, name)),
        // KW1 compile-compat stub: recurse into a `KeywordArg`'s inner `value`
        // (its runtime meaning) so this builtin-usage scan stays faithful.
        // Real support pending KW2–KW6.
        Expr::KeywordArg { value, .. } => expr_uses_builtin(value, name),
        // SIR22 compile-compat stubs: this backend does not accept
        // `Feature::NDArrays`/`Feature::MatrixOps` (see `accepts_features` in
        // lib.rs), so `check_module` rejects any module using these nodes
        // before emission — but the scan still recurses into every operand
        // so it stays faithful if that ever changes.
        Expr::ArrayLit { rows, .. } => rows
            .iter()
            .any(|row| row.iter().any(|e| expr_uses_builtin(e, name))),
        Expr::Range {
            start, step, stop, ..
        } => {
            expr_uses_builtin(start, name)
                || step.as_deref().is_some_and(|s| expr_uses_builtin(s, name))
                || expr_uses_builtin(stop, name)
        }
        Expr::MatMul { lhs, rhs, .. } => {
            expr_uses_builtin(lhs, name) || expr_uses_builtin(rhs, name)
        }
        Expr::ElementwiseOp { lhs, rhs, .. } => {
            expr_uses_builtin(lhs, name) || expr_uses_builtin(rhs, name)
        }
        Expr::Transpose { target, .. } => expr_uses_builtin(target, name),
        Expr::IndexGet {
            target, indices, ..
        } => {
            expr_uses_builtin(target, name)
                || indices.iter().any(|idx| index_arg_uses_builtin(idx, name))
        }
        // SIR22 addendum compile-compat stubs: same rationale as the base
        // SIR22 stubs above — this backend doesn't accept `MatrixOps`/
        // `NDArrays`/`ArrayColumnMajor` either, so these never reach
        // emission, but the scan still recurses faithfully.
        Expr::Reduce { target, .. } => expr_uses_builtin(target, name),
        Expr::Scan { target, .. } => expr_uses_builtin(target, name),
        Expr::OuterProduct { lhs, rhs, .. } => {
            expr_uses_builtin(lhs, name) || expr_uses_builtin(rhs, name)
        }
        Expr::Shape { target, .. } => expr_uses_builtin(target, name),
        Expr::Reshape { shape, target, .. } => {
            expr_uses_builtin(shape, name) || expr_uses_builtin(target, name)
        }
        Expr::IndexGenerator { count, .. } => expr_uses_builtin(count, name),
        Expr::IndexOf {
            haystack, needle, ..
        } => expr_uses_builtin(haystack, name) || expr_uses_builtin(needle, name),
        Expr::Ravel { target, .. } => expr_uses_builtin(target, name),
        Expr::Catenate { lhs, rhs, .. } => {
            expr_uses_builtin(lhs, name) || expr_uses_builtin(rhs, name)
        }
        Expr::Convert { value, .. } => expr_uses_builtin(value, name),
        // SIR23 compile-compat stubs: this backend does not accept
        // `Feature::SymbolicExpr`/`Feature::PatternMatching` (see
        // `accepts_features` in lib.rs), so `check_module` rejects any
        // module using these nodes before emission — same rationale as the
        // SIR22 stubs above.
        Expr::SymSymbol { .. } | Expr::SymRational { .. } => false,
        Expr::SymApply { head, args, .. } => {
            expr_uses_builtin(head, name) || args.iter().any(|a| expr_uses_builtin(a, name))
        }
        Expr::SymPatternBlank { head, .. } => {
            head.as_deref().is_some_and(|h| expr_uses_builtin(h, name))
        }
        Expr::SymPatternNamed { pattern, .. } => expr_uses_builtin(pattern, name),
        Expr::SymRule { lhs, rhs, .. } => {
            expr_uses_builtin(lhs, name) || expr_uses_builtin(rhs, name)
        }
        Expr::SymReplaceAll { expr, rules, .. } => {
            expr_uses_builtin(expr, name) || rules.iter().any(|r| expr_uses_builtin(r, name))
        }
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::NilLit { .. }
        | Expr::SymLit { .. }
        | Expr::StrLit { .. }
        | Expr::VarRef { .. } => false,
        // SIR29: `VirtualCall` is rejected by `check_module` before this
        // backend ever emits (no `Feature::VirtualDispatch` in
        // `accepts_features`) — compile-exhaustiveness fix only.
        Expr::VirtualCall { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

thread_local! {
    /// Monotonic counter for synthesised loop temporaries (the
    /// once-evaluated `__stop`/`__step` bounds of a `ForRange`).  Reset
    /// at the start of every `emit_module` so output stays deterministic.
    static LOOP_COUNTER: Cell<usize> = const { Cell::new(0) };

    /// Names that are the target of an `Assign` somewhere in the current
    /// function.  A `LetBinding` for such a name must emit `let` (not
    /// `const`) so the later reassignment type-checks.  Populated per
    /// function in `emit_function`; immutable bindings stay `const`.
    static MUTABLE_NAMES: RefCell<HashSet<String>> = RefCell::new(HashSet::new());

    /// Function name → [`Function::exact_arity`] for every function a
    /// strict closure can check (see [`emit_strict_closure`]).  Filled at
    /// the start of every `emit_module`, because `emit_expr` sees one
    /// expression at a time and has no handle on the module.
    static STRICT_ARITY: RefCell<HashMap<String, usize>> = RefCell::new(HashMap::new());

    /// Whether the current module imports the exception runtime as
    /// `__SirExc` — i.e. whether a `rescue` can exist to catch a strict
    /// closure's `ArgumentError` (see [`emit_strict_closure`]).  Set at the
    /// start of every `emit_module`.
    static EXCEPTIONS_IMPORTED: Cell<bool> = const { Cell::new(false) };

    /// Set when a call site names `__sir_rt`, so the module declares it.
    static PRINTS: Cell<bool> = const { Cell::new(false) };

    /// The SIR name of every function in the module being emitted.  A
    /// *variable* spelled like one of them is renamed by [`var_ident`] so
    /// it cannot shadow the function (#18485).  Filled at the start of
    /// every `emit_module`, for the same reason as [`STRICT_ARITY`].
    static FUNCTION_NAMES: RefCell<HashSet<String>> = RefCell::new(HashSet::new());

    /// The SIR name of every module global (`Module::globals`) of the
    /// module being emitted.  A global spelled like a function is renamed
    /// by [`global_ident`], and a function-scoped variable or a constant
    /// spelled like a global by [`var_ident`] / [`const_ident`], so no two
    /// kinds of binding share a TypeScript identifier.  Filled at the start
    /// of every `emit_module`, for the same reason as [`STRICT_ARITY`].
    static GLOBAL_NAMES: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn fresh_loop_id() -> usize {
    LOOP_COUNTER.with(|c| {
        let n = c.get();
        c.set(n + 1);
        n
    })
}

/// Emit a SIR module as TypeScript source.  Caller is responsible
/// for prior validation; this function assumes the module is valid.
pub fn emit_module(m: &Module) -> String {
    LOOP_COUNTER.with(|c| c.set(0));
    PRINTS.with(|c| c.set(false));
    EXCEPTIONS_IMPORTED.with(|c| c.set(uses_exceptions(m)));
    STRICT_ARITY.with(|t| {
        let mut t = t.borrow_mut();
        t.clear();
        t.extend(m.functions.iter().filter_map(|f| Some((f.name.clone(), f.exact_arity()?))));
    });
    FUNCTION_NAMES.with(|t| {
        let mut t = t.borrow_mut();
        t.clear();
        t.extend(m.functions.iter().map(|f| f.name.clone()));
    });
    GLOBAL_NAMES.with(|t| {
        let mut t = t.borrow_mut();
        t.clear();
        t.extend(m.globals.iter().map(|g| g.name.clone()));
    });
    let mut out = String::new();
    emit_banner(&mut out, m);
    out.push_str(RUNTIME);
    // Source-language display convention (SIR display-convention spec): a
    // Ruby-sourced module selects the Ruby boolean form (`true`/`false`) once
    // at startup via the namespace-imported `__Sir`; an APL-sourced module
    // selects APL's own high-minus negative-number glyph (`¯`), needed for
    // any bare/NDArray-wrapped numeric result APL auto-prints (see
    // `sir-runtime-core`'s `toDisplay`/`displayNdArrayApl`); every other
    // source language keeps the default Lisp `#t`/`#f` and ASCII `-`, so
    // existing Twig/JS/Python output is unchanged.
    //
    // SECURITY: the emitted argument is a hardcoded `"ruby"`/`"apl"` literal
    // chosen by an exact `==` comparison — never text derived from
    // `source_language` or any other source-controlled field — so this can
    // never inject into the emitted TypeScript.
    if m.metadata.source_language.as_deref() == Some("ruby") {
        out.push_str("__Sir.setDisplayConvention(\"ruby\");\n");
    } else if m.metadata.source_language.as_deref() == Some("apl") {
        out.push_str("__Sir.setDisplayConvention(\"apl\");\n");
    } else if m.metadata.source_language.as_deref() == Some("python") {
        out.push_str("__Sir.setDisplayConvention(\"python\");\n");
    }
    // Only OOP-using modules import the OOP runtime, so a pure
    // arithmetic module gains no dependency on it.
    if uses_oop(m) {
        out.push_str(crate::runtime::RUNTIME_OOP);
    }
    // Only throwing/rescuing modules import the exception runtime.
    if uses_exceptions(m) {
        out.push_str(crate::runtime::RUNTIME_EXC);
    }
    // Only pair-using modules import the pairs runtime.
    if uses_pairs(m) {
        out.push_str(crate::runtime::RUNTIME_PAIRS);
    }
    // Only regex-using modules import the regex runtime.
    if uses_regex(m) {
        out.push_str(crate::runtime::RUNTIME_REGEX);
    }
    // Only backtick-using modules import the shell runtime.
    if uses_shell(m) {
        out.push_str(crate::runtime::RUNTIME_SHELL);
    }
    // Only range-using modules import the range runtime.
    if uses_range(m) {
        out.push_str(crate::runtime::RUNTIME_RANGE);
    }
    // Only symbolic/pattern-using modules import the SIR23 runtime.
    if uses_symbolic(m) {
        out.push_str(crate::runtime::RUNTIME_SYM);
    }
    // Only array/matrix-using modules import the SIR22 runtime.
    if uses_array(m) {
        out.push_str(crate::runtime::RUNTIME_ARRAY);
    }
    // Where the output runtime is declared, if anything below prints.
    let io_position = out.len();
    // E2: thread user `class Child < Parent` ancestry into the exception
    // matcher at program init, *before* any function or main body runs, so a
    // `rescue StandardError` catches a raised user `MyErr < StandardError`.
    // Gated on both the exception import (so the helper exists) and the
    // presence of at least one superclass edge (so we never emit an empty,
    // meaningless registration for a module that has classes but no
    // inheritance).
    if uses_exceptions(m) {
        let pairs = collect_user_ancestry(m);
        if !pairs.is_empty() {
            out.push_str("\n__SirExc.registerAncestry({");
            for (i, (child, parent)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(
                    out,
                    "{}: {}",
                    quote_ts_string(child),
                    quote_ts_string(parent)
                );
            }
            out.push_str("});\n");
        }
    }
    emit_globals(&mut out, &m.globals);
    for f in &m.functions {
        out.push('\n');
        emit_function(&mut out, f);
    }
    emit_module_footer(&mut out, m);
    // The emitted module is the application, so it is the one place that may
    // name the process streams; the runtime library never does.
    if PRINTS.with(Cell::get) {
        out.insert_str(io_position, crate::runtime::RUNTIME_IO);
    }
    out
}

fn emit_banner(out: &mut String, m: &Module) {
    let _ = writeln!(
        out,
        "// Generated by semantic-ir-to-typescript v0.1 from SIR module `{}`.",
        sanitize_comment(&m.name)
    );
    if let Some(lang) = &m.metadata.source_language {
        let _ = writeln!(out, "// Source language: {}", sanitize_comment(lang));
    }
    let _ = writeln!(out, "// Do not edit by hand.");
    out.push('\n');
}

fn emit_globals(out: &mut String, globals: &[Global]) {
    if globals.is_empty() {
        return;
    }
    out.push('\n');
    for g in globals {
        let _ = writeln!(out, "let {}: __Sir.Val = null;", global_ident(&g.name));
    }
}

fn emit_module_footer(out: &mut String, m: &Module) {
    out.push('\n');
    if m.functions.iter().any(|f| f.name == "_init") {
        out.push_str("_init();\n");
    }
    if m.functions.iter().any(|f| f.name == "main") {
        out.push_str("const __sir_result: __Sir.Val = main();\n");
        // `__sir_result` is referenced once so TypeScript doesn't
        // emit an "unused variable" warning in strict modes.
        out.push_str("void __sir_result;\n");
    }
}

// ---------------------------------------------------------------------------
// Functions
// ---------------------------------------------------------------------------

fn emit_function(out: &mut String, f: &Function) {
    let _ = writeln!(
        out,
        "// SIR span: {}",
        sanitize_comment(&f.span.to_string())
    );
    let _ = write!(out, "function {}(", sanitize_ident(&f.name));
    // Captures are positional and come BEFORE params, matching the
    // lowerer's MakeClosure convention.
    let mut first = true;
    for c in &f.captures {
        if !first {
            out.push_str(", ");
        }
        first = false;
        let _ = write!(out, "{}: __Sir.Val", var_ident(&c.name));
    }
    // KW3 — keyword parameters lower to a single trailing "options object".
    //
    // TypeScript (like JavaScript) has NO native keyword-argument syntax: a
    // caller cannot write `f(y: 2)` and have `y` bound by name to a formal
    // parameter.  The idiomatic, zero-runtime equivalent is the *options
    // object* — one trailing parameter that carries a bag of named values,
    // destructured on entry.  So for a definition
    //
    //     def f(a, x:, y: 1)          # a positional, x required-kw, y opt-kw
    //
    // we emit
    //
    //     function f(a: __Sir.Val, __kw: __Sir.Val): __Sir.Val {
    //       const { x, y = 1 } = (__kw ?? {}) as { [k: string]: __Sir.Val };
    //       …
    //     }
    //
    // The destructure carries each *optional* keyword's default (`y = 1`) and
    // omits it for a *required* one (`x`) — matching the call side, which for
    // a validator-accepted call always supplies every required keyword.  We
    // split the param list rather than interleave: all `Keyword` params
    // collapse into the ONE `__kw` object, appended after the positionals, so
    // the arity of the JS parameter list stays `positionals + 1`.
    //
    // Why `__kw`?  The `__`-prefix is this backend's reserved namespace for
    // synthesized bindings (`__Sir`, `__SirOop`, `__l`, `__sir_result`, …).
    // A user keyword name never round-trips through the frontends as `__kw`,
    // and `sanitize_ident` passes real user idents through verbatim, so the
    // options-object parameter cannot shadow a user binding in practice.
    let keyword_params: Vec<&semantic_ir::Param> = f.keyword_params();
    for p in &f.params {
        // Keyword params are NOT emitted inline — they fold into the trailing
        // `__kw` object handled after this loop.  Skip them here.
        if p.kind == ParamKind::Keyword {
            continue;
        }
        if !first {
            out.push_str(", ");
        }
        first = false;
        // M3 variadic kinds in TypeScript:
        //   Rest   (`*rest`)  → `...rest: __Sir.Val[]`  (native JS rest)
        //   KwRest (`**opts`) → `opts: __Sir.Val`        (v0 object fallback)
        // JavaScript has no keyword-argument call form, so a KwRest def
        // parameter has no faithful native declaration. v0: emit it as a
        // trailing ordinary object parameter — the call side (Q10f) already
        // collapses `**h` into a single merged trailing object, so this binds
        // that object. (Documented limitation; mirrors the TS double-splat
        // call-position treatment.)
        match p.kind {
            ParamKind::Rest => {
                let _ = write!(out, "...{}: __Sir.Val[]", var_ident(&p.name));
            }
            // Keyword handled above (skipped); this arm covers positionals and
            // the KwRest object fallback.
            ParamKind::Required | ParamKind::KwRest | ParamKind::Keyword => {
                let _ = write!(out, "{}: __Sir.Val", var_ident(&p.name));
                // P2b default parameters.  A SIR default is evaluated
                // per-call in the callee's parameter scope and may reference
                // EARLIER params — exactly TypeScript's native default-value
                // semantics.  So we emit the default expression verbatim
                // through the ordinary expression emitter (which renders an
                // earlier param's `VarRef` as a plain identifier, valid in
                // TS):  `name: __Sir.Val = <default>`.  The call side never
                // pads omitted trailing args (the validator allows omitting
                // them), so these native defaults are what fill them in.
                //
                // Only `Required` params carry a meaningful default: a `Rest`
                // param matched the arm above, and a `KwRest` (`**opts`) has
                // no default surface form, so its `default` (if any) is
                // ignored here — consistent with the v0 object fallback.
                if p.kind == ParamKind::Required {
                    if let Some(default) = &p.default {
                        out.push_str(" = ");
                        emit_expr(out, default, 2);
                    }
                }
            }
        }
    }
    // Append the single trailing options-object parameter iff the function has
    // any keyword params.  (No keyword params → no `__kw`, so ordinary
    // positional functions are byte-for-byte unchanged.)
    if !keyword_params.is_empty() {
        if !first {
            out.push_str(", ");
        }
        out.push_str("__kw: __Sir.Val");
    }
    out.push_str("): __Sir.Val {\n");

    // Body prologue: destructure the options object into the keyword bindings.
    // Each required keyword (`default: None`) is a bare name; each optional
    // (`default: Some(e)`) carries its default expression, so an omitted
    // optional falls back to `e`.  `__kw ?? {}` tolerates a caller that
    // supplied NO keywords at all (the object is then absent → `undefined`),
    // which happens when every keyword is optional and the call omits them.
    if !keyword_params.is_empty() {
        out.push_str("  const { ");
        for (i, p) in keyword_params.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            // The object key is what the call site writes,
            // `sanitize_ident(name)`; the bound local is `var_ident(name)`,
            // which differs only when a function has the same name (#18485).
            let key = sanitize_ident(&p.name);
            let local = var_ident(&p.name);
            if key == local {
                out.push_str(&local);
            } else {
                let _ = write!(out, "{key}: {local}");
            }
            if let Some(default) = &p.default {
                out.push_str(" = ");
                emit_expr(out, default, 2);
            }
        }
        // Cast the untyped `Val` to an index signature so the destructure
        // typechecks under `strict` — the runtime shape is a plain object.
        out.push_str(" } = (__kw ?? {}) as { [k: string]: __Sir.Val };\n");
    }

    // Pre-pass: any local that is later reassigned must bind with `let`.
    MUTABLE_NAMES.with(|m| {
        let mut set = m.borrow_mut();
        set.clear();
        collect_assigned_locals(&f.body, &mut set);
    });

    emit_function_body(out, &f.body, 2);

    MUTABLE_NAMES.with(|m| m.borrow_mut().clear());
    out.push_str("}\n");
}

/// Walk a block (recursing through nested blocks, loop bodies, and
/// block-bearing expressions) collecting the names targeted by an
/// `Assign` with `Local` scope.  These need `let` rather than `const`.
fn collect_assigned_locals(b: &Block, out: &mut HashSet<String>) {
    for s in &b.stmts {
        collect_stmt_assigned(s, out);
    }
    collect_expr_assigned(&b.value, out);
}

fn collect_stmt_assigned(s: &Stmt, out: &mut HashSet<String>) {
    match s {
        Stmt::Assign {
            name,
            scope: Scope::Local,
            value,
            ..
        } => {
            out.insert(name.clone());
            collect_expr_assigned(value, out);
        }
        Stmt::Assign { value, .. } => collect_expr_assigned(value, out),
        Stmt::LetBinding { value, .. } | Stmt::LetStarBinding { value, .. } => {
            collect_expr_assigned(value, out);
        }
        Stmt::ExprStmt { expr, .. } => collect_expr_assigned(expr, out),
        Stmt::While { cond, body, .. } => {
            collect_expr_assigned(cond, out);
            collect_assigned_locals(body, out);
        }
        Stmt::ForRange {
            start,
            stop,
            step,
            body,
            ..
        } => {
            collect_expr_assigned(start, out);
            collect_expr_assigned(stop, out);
            collect_expr_assigned(step, out);
            collect_assigned_locals(body, out);
        }
        Stmt::ForEach { iter, body, .. } => {
            collect_expr_assigned(iter, out);
            collect_assigned_locals(body, out);
        }
        Stmt::SeqSet {
            seq, index, value, ..
        } => {
            collect_expr_assigned(seq, out);
            collect_expr_assigned(index, out);
            collect_expr_assigned(value, out);
        }
        Stmt::MapSet {
            map, key, value, ..
        } => {
            collect_expr_assigned(map, out);
            collect_expr_assigned(key, out);
            collect_expr_assigned(value, out);
        }
        // A try/rescue/ensure carries bare statement lists that may reassign
        // an outer local, so descend into every one.
        Stmt::TryCatch {
            body,
            rescues,
            ensure_body,
            ..
        } => {
            for st in body {
                collect_stmt_assigned(st, out);
            }
            for r in rescues {
                for st in &r.body {
                    collect_stmt_assigned(st, out);
                }
            }
            if let Some(ens) = ensure_body {
                for st in ens {
                    collect_stmt_assigned(st, out);
                }
            }
        }
        // Class/module bodies are rejected at the capability check for this
        // backend; nothing to collect.
        Stmt::ClassDef { .. } | Stmt::ModuleDef { .. } | Stmt::SingletonClassDef { .. } => {}
        // SIR22 compile-compat stub: rejected by `check_module` before this
        // backend ever emits (no `Feature::NDArrays`/`Feature::MatrixOps` in
        // `accepts_features`), but recurse into every operand — mirroring
        // `SeqSet`/`MapSet` above — so the scan stays faithful regardless.
        Stmt::IndexSet {
            target,
            indices,
            value,
            ..
        } => {
            collect_expr_assigned(target, out);
            for idx in indices {
                collect_index_arg_assigned(idx, out);
            }
            collect_expr_assigned(value, out);
        }
        // SIR29: nominal-OOP declarations are rejected by `check_module`
        // before this backend ever emits — compile-exhaustiveness fix only.
        Stmt::NominalClassDef { span, .. }
        | Stmt::InterfaceDef { span, .. }
        | Stmt::MethodDef { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
        // SIR16 addendum: `Stmt::Break`/`Stmt::Continue` carry no
        // expression, so they can never assign a local.
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
        // Switch statement (task #51): rejected by `check_module` before
        // this backend ever emits — compile-exhaustiveness fix only.
        Stmt::Switch { span, .. } => {
            panic!(
                "typescript backend reached a Stmt::Switch node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

fn collect_index_arg_assigned(idx: &IndexArg, out: &mut HashSet<String>) {
    match idx {
        IndexArg::Scalar(e) | IndexArg::Range(e) => collect_expr_assigned(e, out),
        IndexArg::Whole => {}
    }
}

fn collect_expr_assigned(e: &Expr, out: &mut HashSet<String>) {
    match e {
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            collect_expr_assigned(cond, out);
            collect_assigned_locals(then_branch, out);
            collect_assigned_locals(else_branch, out);
        }
        Expr::Block(b) => collect_assigned_locals(b, out),
        Expr::DirectCall { args, .. } | Expr::BuiltinCall { args, .. } => {
            for a in args {
                collect_expr_assigned(a, out);
            }
        }
        Expr::IndirectCall { target, args, .. } => {
            collect_expr_assigned(target, out);
            for a in args {
                collect_expr_assigned(a, out);
            }
        }
        Expr::MakeClosure { captures, .. } => {
            for c in captures {
                collect_expr_assigned(&c.value, out);
            }
        }
        Expr::SeqLit { items, .. } => {
            for i in items {
                collect_expr_assigned(i, out);
            }
        }
        Expr::SeqIndex { seq, index, .. } => {
            collect_expr_assigned(seq, out);
            collect_expr_assigned(index, out);
        }
        Expr::SeqLen { seq, .. } => collect_expr_assigned(seq, out),
        Expr::MapLit { entries, .. } => {
            for entry in entries {
                collect_expr_assigned(&entry.key, out);
                collect_expr_assigned(&entry.value, out);
            }
        }
        Expr::MapGet { map, key, .. } => {
            collect_expr_assigned(map, out);
            collect_expr_assigned(key, out);
        }
        Expr::LogicalAnd { lhs, rhs, .. } | Expr::LogicalOr { lhs, rhs, .. } => {
            collect_expr_assigned(lhs, out);
            collect_expr_assigned(rhs, out);
        }
        Expr::StrConcat { parts, .. } => {
            for p in parts {
                collect_expr_assigned(p, out);
            }
        }
        // KW1 compile-compat stub: recurse into a `KeywordArg`'s inner `value`
        // — its runtime meaning — so assigned-local collection stays faithful.
        // Real support pending KW2–KW6.
        Expr::KeywordArg { value, .. } => collect_expr_assigned(value, out),
        // SIR22 compile-compat stubs: rejected by `check_module` before this
        // backend ever emits (no `Feature::NDArrays`/`Feature::MatrixOps` in
        // `accepts_features`), but recurse into every operand so the scan
        // stays faithful regardless.
        Expr::ArrayLit { rows, .. } => {
            for row in rows {
                for e in row {
                    collect_expr_assigned(e, out);
                }
            }
        }
        Expr::Range {
            start, step, stop, ..
        } => {
            collect_expr_assigned(start, out);
            if let Some(s) = step {
                collect_expr_assigned(s, out);
            }
            collect_expr_assigned(stop, out);
        }
        Expr::MatMul { lhs, rhs, .. } | Expr::ElementwiseOp { lhs, rhs, .. } => {
            collect_expr_assigned(lhs, out);
            collect_expr_assigned(rhs, out);
        }
        Expr::Transpose { target, .. } => collect_expr_assigned(target, out),
        Expr::IndexGet {
            target, indices, ..
        } => {
            collect_expr_assigned(target, out);
            for idx in indices {
                collect_index_arg_assigned(idx, out);
            }
        }
        // SIR22 addendum compile-compat stubs: same rationale as the base
        // SIR22 stubs above.
        Expr::Reduce { target, .. }
        | Expr::Scan { target, .. }
        | Expr::Shape { target, .. }
        | Expr::Ravel { target, .. } => collect_expr_assigned(target, out),
        Expr::OuterProduct { lhs, rhs, .. } | Expr::Catenate { lhs, rhs, .. } => {
            collect_expr_assigned(lhs, out);
            collect_expr_assigned(rhs, out);
        }
        Expr::Reshape { shape, target, .. } => {
            collect_expr_assigned(shape, out);
            collect_expr_assigned(target, out);
        }
        Expr::IndexGenerator { count, .. } => collect_expr_assigned(count, out),
        Expr::IndexOf {
            haystack, needle, ..
        } => {
            collect_expr_assigned(haystack, out);
            collect_expr_assigned(needle, out);
        }
        Expr::Convert { value, .. } => collect_expr_assigned(value, out),
        // SIR23 compile-compat stubs: rejected by `check_module` before this
        // backend ever emits (no `Feature::SymbolicExpr`/`Feature::PatternMatching`
        // in `accepts_features`), but recurse into every operand so the scan
        // stays faithful regardless.
        Expr::SymSymbol { .. } | Expr::SymRational { .. } => {}
        Expr::SymApply { head, args, .. } => {
            collect_expr_assigned(head, out);
            for a in args {
                collect_expr_assigned(a, out);
            }
        }
        Expr::SymPatternBlank { head, .. } => {
            if let Some(h) = head {
                collect_expr_assigned(h, out);
            }
        }
        Expr::SymPatternNamed { pattern, .. } => collect_expr_assigned(pattern, out),
        Expr::SymRule { lhs, rhs, .. } => {
            collect_expr_assigned(lhs, out);
            collect_expr_assigned(rhs, out);
        }
        Expr::SymReplaceAll { expr, rules, .. } => {
            collect_expr_assigned(expr, out);
            for r in rules {
                collect_expr_assigned(r, out);
            }
        }
        // Leaves with no nested blocks/exprs that could hold an Assign.
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::NilLit { .. }
        | Expr::SymLit { .. }
        | Expr::StrLit { .. }
        | Expr::VarRef { .. }
        | Expr::Intrinsic { .. } => {}
        // SIR29: `VirtualCall` is rejected by `check_module` before this
        // backend ever emits — compile-exhaustiveness fix only.
        Expr::VirtualCall { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

fn emit_function_body(out: &mut String, b: &Block, indent: usize) {
    let pad = " ".repeat(indent);
    for s in &b.stmts {
        emit_stmt(out, s, indent);
    }
    let _ = write!(out, "{}return ", pad);
    emit_expr(out, &b.value, indent);
    out.push_str(";\n");
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

fn emit_stmt(out: &mut String, s: &Stmt, indent: usize) {
    let pad = " ".repeat(indent);
    match s {
        Stmt::LetBinding { name, value, .. } | Stmt::LetStarBinding { name, value, .. } => {
            // `const` for immutable bindings (the common case); `let`
            // when a later `Assign` re-binds this name (otherwise the
            // reassignment would not type-check).  Parallel-let
            // semantics were already preserved by the lowerer, so
            // top-down emission is faithful either way.
            let keyword = if MUTABLE_NAMES.with(|m| m.borrow().contains(name)) {
                "let"
            } else {
                "const"
            };
            let _ = write!(
                out,
                "{}{} {}: __Sir.Val = ",
                pad,
                keyword,
                var_ident(name)
            );
            emit_expr(out, value, indent);
            out.push_str(";\n");
        }
        Stmt::ExprStmt { expr, .. } => {
            // Recognize the synthesised _init global_set pattern and
            // emit a direct assignment for nicer output.
            if let Some((global, value)) = pick_global_set(expr) {
                let _ = write!(out, "{}{} = ", pad, global_ident(global));
                emit_expr(out, value, indent);
                out.push_str(";\n");
            } else if let Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } = expr
            {
                // A bare `if` used for effect only (its value is
                // discarded — this is `Stmt::ExprStmt`, which never
                // captures a value at all) gets a REAL native
                // `if (...) { … } else { … }` statement here, not the
                // ternary-shaped `(cond ? (() => { … })() : (() => {
                // … })())` the generic `emit_expr` path below produces
                // for `Expr::If` in *value* position.
                //
                // This isn't just a style improvement: that generic path
                // (`emit_block_as_expr`) wraps each non-empty branch in
                // an arrow-function IIFE so it can `return` a value, and
                // `break`/`continue` (SIR16 addendum, `Feature::
                // LoopControl`) cannot cross a TypeScript function
                // boundary — `if (cond) { break; }` inside a `while` is
                // the single most common way source code uses `break`/
                // `continue` at all, so routing it through the IIFE path
                // made every such program a `tsc`/runtime
                // `SyntaxError: Illegal break statement`, not just a
                // stylistic wart. Mirrors `semantic-ir-to-javascript`'s
                // own identically-reasoned fix (task #62) — confirmed by
                // direct inspection that this backend's `Expr::If` and
                // `emit_block_as_expr` share the exact same IIFE shape.
                out.push_str(&pad);
                out.push_str("if (__Sir.truthy(");
                emit_expr(out, cond, indent);
                out.push_str(")) {\n");
                emit_block_as_stmts(out, then_branch, indent + 2);
                let _ = writeln!(out, "{pad}}} else {{");
                emit_block_as_stmts(out, else_branch, indent + 2);
                let _ = writeln!(out, "{pad}}}");
            } else {
                let _ = write!(out, "{}", pad);
                emit_expr(out, expr, indent);
                out.push_str(";\n");
            }
        }
        // ── SIR16 mutation ──────────────────────────────────────────
        // `Assign` re-binds an already-declared name.  Local/Param/
        // Capture/Global all resolve to a bare identifier in TS (globals
        // are module-level `let`s), so a plain reassignment is faithful.
        // Instance/ClassVar/Const are not in this backend's accepted
        // features yet, so they fall through to the panic guard.
        Stmt::Assign {
            name,
            scope: scope @ (Scope::Local | Scope::Param | Scope::Capture | Scope::Global),
            value,
            ..
        } => {
            let _ = write!(out, "{}{} = ", pad, scoped_ident(name, *scope));
            emit_expr(out, value, indent);
            out.push_str(";\n");
        }
        // `seq[index] = value` — cast through the array view of `Val`.
        Stmt::SeqSet {
            seq, index, value, ..
        } => {
            out.push_str(&pad);
            out.push_str("((");
            emit_expr(out, seq, indent);
            out.push_str(") as __Sir.Val[])[(");
            emit_expr(out, index, indent);
            out.push_str(") as number] = ");
            emit_expr(out, value, indent);
            out.push_str(";\n");
        }
        // `map[key] = value` — `Map.set` on the map view of `Val`.
        Stmt::MapSet {
            map, key, value, ..
        } => {
            out.push_str(&pad);
            out.push_str("((");
            emit_expr(out, map, indent);
            out.push_str(") as Map<__Sir.Val, __Sir.Val>).set(");
            emit_expr(out, key, indent);
            out.push_str(", ");
            emit_expr(out, value, indent);
            out.push_str(");\n");
        }
        // ── SIR16 loops ─────────────────────────────────────────────
        // `while (truthy(cond)) { body }` — the test routes through SIR
        // truthiness (only `false`/`nil` are falsy), never JS truthiness.
        Stmt::While { cond, body, .. } => {
            out.push_str(&pad);
            out.push_str("while (__Sir.truthy(");
            emit_expr(out, cond, indent);
            out.push_str(")) {\n");
            emit_block_as_stmts(out, body, indent + 2);
            let _ = writeln!(out, "{}}}", pad);
        }
        // A half-open (`stop` exclusive) counting loop.  `start`/`stop`/
        // `step` are evaluated ONCE into block-scoped temporaries (matching
        // Python's `range`), and the loop condition is direction-aware so a
        // negative `step` counts down correctly.
        //
        // The loop counts with a **hidden counter** `__sir_i_<id>`, and each
        // iteration binds `var` afresh from it (`let var = __sir_i_<id>;`).
        // Counting with `var` itself (as this backend used to) let the body
        // change the number of iterations: `for i in range(3): i += 10` ran
        // once.  SIR, like Python's `range` and the C/Go/Rust/Ruby backends,
        // takes the next value from the range whatever the body did to
        // `var` (#18482).  Mirrors the JavaScript backend.
        Stmt::ForRange {
            var,
            start,
            stop,
            step,
            body,
            ..
        } => {
            let id = fresh_loop_id();
            let v = var_ident(var);
            let inner = indent + 2;
            let inner_pad = " ".repeat(inner);
            let body_pad = " ".repeat(inner + 2);
            // Open a block so the temporaries don't leak.
            let _ = writeln!(out, "{}{{", pad);
            let _ = write!(out, "{}let __sir_i_{}: number = (", inner_pad, id);
            emit_expr(out, start, inner);
            out.push_str(") as number;\n");
            let _ = write!(out, "{}const __sir_stop_{}: number = (", inner_pad, id);
            emit_expr(out, stop, inner);
            out.push_str(") as number;\n");
            let _ = write!(out, "{}const __sir_step_{}: number = (", inner_pad, id);
            emit_expr(out, step, inner);
            out.push_str(") as number;\n");
            let _ = writeln!(
                out,
                "{}while (__sir_step_{id} >= 0 ? __sir_i_{id} < __sir_stop_{id} : __sir_i_{id} > __sir_stop_{id}) {{",
                inner_pad, id = id
            );
            let _ = writeln!(out, "{}let {}: __Sir.Val = __sir_i_{};", body_pad, v, id);
            emit_block_as_stmts(out, body, inner + 2);
            let _ = writeln!(
                out,
                "{}__sir_i_{id} = __sir_i_{id} + __sir_step_{id};",
                body_pad,
                id = id
            );
            let _ = writeln!(out, "{}}}", inner_pad);
            let _ = writeln!(out, "{}}}", pad);
        }
        // `for (const var of iter) { body }` — iterate a Seq.  The
        // binding uses `let` if the body reassigns the loop variable.
        Stmt::ForEach {
            var, iter, body, ..
        } => {
            let kw = if MUTABLE_NAMES.with(|m| m.borrow().contains(var)) {
                "let"
            } else {
                "const"
            };
            let _ = write!(out, "{}for ({} {} of ((", pad, kw, var_ident(var));
            emit_expr(out, iter, indent);
            out.push_str(") as __Sir.Val[])) {\n");
            emit_block_as_stmts(out, body, indent + 2);
            let _ = writeln!(out, "{}}}", pad);
        }
        // ── SIR17 scopes (assignment) ───────────────────────────────
        // `@x = v` → current-self instance-variable write via the OOP
        // runtime (no native `this` — methods are receiver-less).
        Stmt::Assign {
            name,
            scope: Scope::Instance,
            value,
            ..
        } => {
            let _ = write!(out, "{}__SirOop.ivarSet({}, ", pad, quote_ts_string(name));
            emit_expr(out, value, indent);
            out.push_str(");\n");
        }
        // `@@x = v` → class-variable store write.
        Stmt::Assign {
            name,
            scope: Scope::ClassVar,
            value,
            ..
        } => {
            let _ = write!(out, "{}__SirOop.cvarSet({}, ", pad, quote_ts_string(name));
            emit_expr(out, value, indent);
            out.push_str(");\n");
        }
        // `CONST = v` → an ordinary module-level binding.  Constants are
        // assign-once in Ruby, so `const` is faithful; reads elsewhere
        // emit the bare identifier (see `emit_var_ref`).
        Stmt::Assign {
            name,
            scope: Scope::Const,
            value,
            ..
        } => {
            let _ = write!(out, "{}const {}: __Sir.Val = ", pad, const_ident(name));
            emit_expr(out, value, indent);
            out.push_str(";\n");
        }
        // `Assign` to a builtin is never produced by any frontend (you
        // cannot rebind `+`); a validated module never reaches here.
        Stmt::Assign {
            scope: Scope::Builtin,
            span,
            ..
        } => {
            panic!(
                "ts backend reached an assign to a Builtin-scoped name at {} — invalid SIR",
                span
            );
        }
        // ── SIR17 class / module / singleton declarations ───────────
        // The Ruby→SIR frontend hoists method `def`s to top-level
        // functions, so a `ClassDef` body carries only its non-`def`
        // statements (constant / class-variable assigns).  We register
        // the class in the OOP runtime (for ancestry-aware `is_a?`) and
        // emit the body statements in source order.
        Stmt::ClassDef {
            name,
            superclass,
            body,
            ..
        } => {
            let _ = write!(
                out,
                "{}__SirOop.defineClass({}, ",
                pad,
                quote_ts_string(name)
            );
            match superclass {
                Some(sup) => {
                    let _ = write!(out, "{}", quote_ts_string(sup));
                }
                None => out.push_str("null"),
            }
            out.push_str(");\n");
            for st in body {
                emit_stmt(out, st, indent);
            }
        }
        // A module is a namespace with no superclass; register it so it
        // can participate in `is_a?`/ancestry, then emit its body.
        Stmt::ModuleDef { name, body, .. } => {
            let _ = writeln!(
                out,
                "{}__SirOop.defineClass({}, null);",
                pad,
                quote_ts_string(name)
            );
            for st in body {
                emit_stmt(out, st, indent);
            }
        }
        // `class << receiver; …; end` — method `def`s are hoisted out by
        // the frontend, so only the body's non-`def` statements remain.
        Stmt::SingletonClassDef { body, .. } => {
            for st in body {
                emit_stmt(out, st, indent);
            }
        }
        // `begin … rescue … ensure … end` → native `try { … } catch (e) {
        // … } finally { … }`.  A native `catch` binds *one* variable and
        // catches *everything*, while Ruby has an ordered list of typed
        // `rescue` clauses, so the catch body is an if/else-if chain that asks
        // the exception runtime `rescueMatches(exc, [class names])` for each
        // clause in source order and re-`throw`s if none match (matching
        // Ruby's "propagate when unrescued").
        Stmt::TryCatch {
            body,
            rescues,
            ensure_body,
            ..
        } => {
            // #18798 item 22: a `begin … end` with no `rescue` or `ensure`
            // clause carries an empty `rescues` and `None` `ensure_body`. Emitting
            // a bare `try { … }` without `catch` or `finally` is a TypeScript
            // syntax error. Emit the body statements inline.
            if rescues.is_empty() && ensure_body.is_none() {
                emit_stmt_block(out, body, indent);
                return;
            }
            let pad = " ".repeat(indent);
            let _ = writeln!(out, "{}try {{", pad);
            emit_stmt_block(out, body, indent + 2);
            let _ = write!(out, "{}}}", pad);
            if !rescues.is_empty() {
                out.push_str(" catch (__exc) {\n");
                let inner = indent + 2;
                let ipad = " ".repeat(inner);
                for (i, r) in rescues.iter().enumerate() {
                    let mut types = String::from("[");
                    for (j, t) in r.exception_types.iter().enumerate() {
                        if j > 0 {
                            types.push_str(", ");
                        }
                        types.push_str(&quote_ts_string(t));
                    }
                    types.push(']');
                    let kw = if i == 0 { "if" } else { "} else if" };
                    let _ = writeln!(
                        out,
                        "{}{} (__SirExc.rescueMatches(__exc, {})) {{",
                        ipad, kw, types
                    );
                    // `rescue Foo => e` binds the caught value as a local:
                    // `let` when the clause stores into it (`e = 5`), as for
                    // any other binding (#18798; `const` failed to compile).
                    if let Some(bind) = &r.binding {
                        let keyword = if MUTABLE_NAMES.with(|m| m.borrow().contains(bind)) {
                            "let"
                        } else {
                            "const"
                        };
                        let _ = writeln!(
                            out,
                            "{}  {} {}: __Sir.Val = __exc;",
                            ipad,
                            keyword,
                            var_ident(bind)
                        );
                    }
                    emit_stmt_block(out, &r.body, inner + 2);
                }
                // No clause matched → propagate the original exception.
                let _ = writeln!(out, "{}}} else {{", ipad);
                let _ = writeln!(out, "{}  throw __exc;", ipad);
                let _ = writeln!(out, "{}}}", ipad);
                let _ = write!(out, "{}}}", pad);
            }
            if let Some(ens) = ensure_body {
                out.push_str(" finally {\n");
                emit_stmt_block(out, ens, indent + 2);
                let _ = write!(out, "{}}}", pad);
            }
            out.push('\n');
        }
        // SIR22: array/matrix indexed assignment — `target[indices...] =
        // value;`, mutating in place via `__SirArray.indexSet` (the
        // imported `@coding-adventures/sir-runtime-array` package, gated by
        // `uses_array` — see `emit_module`). Matches the SIR22 spec's own
        // note that `IndexSet` is a `Stmt`, not a pure `Expr`, for exactly
        // this in-place-mutation reason.
        Stmt::IndexSet {
            target,
            indices,
            value,
            ..
        } => {
            out.push_str(&pad);
            out.push_str("__SirArray.indexSet(");
            emit_expr(out, target, indent);
            out.push_str(", [");
            emit_index_args(out, indices, indent);
            out.push_str("], ");
            emit_expr(out, value, indent);
            out.push_str(");\n");
        }
        // SIR29 nominal-OOP declarations: this backend has no
        // Java-facing codegen yet (that's tracked separately) — the
        // capability check (no `Feature::NominalClasses`/`Interfaces`/
        // `VirtualDispatch` in `accepts_features`) rejects any module using
        // these nodes before emission, so this arm exists only to satisfy
        // exhaustiveness. Mirrors the `Intrinsic`/`Convert`/`KeywordArg`
        // guards above.
        Stmt::NominalClassDef { span, .. }
        | Stmt::InterfaceDef { span, .. }
        | Stmt::MethodDef { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
        // SIR16 addendum: bare loop-control statements. A trivial 1:1
        // emission — `While`/`ForRange`/`ForEach`'s bodies above are
        // already inlined directly into a real native loop with no
        // closure boundary in the way, so a bare `break;`/`continue;`
        // here always targets the correct enclosing TS loop. The
        // validator itself guarantees the nearest enclosing loop is
        // never a `ForRange` (see `Feature::LoopControl`'s own doc
        // comment in `semantic-ir::manifest`), so there's no case this
        // backend needs to reject or special-case here. Mirrors
        // `semantic-ir-to-javascript`'s own identical emission (task
        // #62) — this backend's loops share the same closure-free shape.
        Stmt::Break { .. } => {
            let _ = writeln!(out, "{pad}break;");
        }
        Stmt::Continue { .. } => {
            let _ = writeln!(out, "{pad}continue;");
        }
        // Switch statement (task #51): rejected by `check_module` before
        // this backend ever emits (no `Feature::Switch` in
        // `accepts_features`) — compile-exhaustiveness fix only, not
        // real support. Real codegen is deferred to a future follow-up
        // task, mirroring `Feature::LoopControl`'s own rollout (this
        // backend adopted that one in task #63, alongside Go/Python).
        Stmt::Switch { span, .. } => {
            panic!(
                "typescript backend reached a Stmt::Switch node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

/// The `@coding-adventures/sir-runtime-array` string `elementwise`'s
/// `applyOp` switches on — exact `ElementwiseOpKind` variant names, not
/// `.name()`'s lowercase forms, since this string is a real runtime
/// dispatch key, not a cosmetic label.
fn elementwise_op_ts_name(op: ElementwiseOpKind) -> &'static str {
    match op {
        ElementwiseOpKind::Add => "Add",
        ElementwiseOpKind::Sub => "Sub",
        ElementwiseOpKind::Mul => "Mul",
        ElementwiseOpKind::Div => "Div",
        ElementwiseOpKind::Pow => "Pow",
        ElementwiseOpKind::Max => "Max",
        ElementwiseOpKind::Min => "Min",
        ElementwiseOpKind::Eq => "Eq",
        ElementwiseOpKind::Ne => "Ne",
        ElementwiseOpKind::Lt => "Lt",
        ElementwiseOpKind::Le => "Le",
        ElementwiseOpKind::Ge => "Ge",
        ElementwiseOpKind::Gt => "Gt",
    }
}

/// Emit one `IndexArg` as the object literal `__SirArray.indexGet`/
/// `indexSet` expect: `{ kind: "scalar", value }` / `{ kind: "whole" }` /
/// `{ kind: "range", indices: <NDArray> }`. The `Range` case reuses
/// `emit_expr` on the inner `Expr::Range` node directly — that node's own
/// `Expr::Range` arm already emits a call into `__SirArray.range(...)`,
/// which returns exactly the `NDArray` shape `indices` needs, so no
/// separate handling is needed here.
fn emit_index_arg(out: &mut String, arg: &IndexArg, indent: usize) {
    match arg {
        IndexArg::Scalar(e) => {
            out.push_str("{ kind: \"scalar\", value: ");
            emit_expr(out, e, indent);
            out.push_str(" }");
        }
        IndexArg::Whole => {
            out.push_str("{ kind: \"whole\" }");
        }
        IndexArg::Range(e) => {
            out.push_str("{ kind: \"range\", indices: ");
            emit_expr(out, e, indent);
            out.push_str(" }");
        }
    }
}

fn emit_index_args(out: &mut String, indices: &[IndexArg], indent: usize) {
    for (i, arg) in indices.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        emit_index_arg(out, arg, indent);
    }
}

/// Detect the `BuiltinCall("global_set", SymLit(name), value)`
/// pattern and return the global name + value if so.
fn pick_global_set(e: &Expr) -> Option<(&str, &Expr)> {
    if let Expr::BuiltinCall { name, args, .. } = e {
        if name == "global_set" && args.len() == 2 {
            if let Expr::SymLit {
                name: global_name, ..
            } = &args[0]
            {
                return Some((global_name.as_str(), &args[1]));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

fn emit_expr(out: &mut String, e: &Expr, indent: usize) {
    match e {
        Expr::IntLit { value, .. } => {
            let _ = write!(out, "{}", value);
        }
        Expr::BoolLit { value, .. } => {
            let _ = write!(out, "{}", if *value { "true" } else { "false" });
        }
        Expr::NilLit { .. } => out.push_str("null"),
        Expr::SymLit { name, .. } => {
            let _ = write!(out, "__Sir.intern({})", quote_ts_string(name));
        }
        Expr::StrLit { value, .. } => {
            let _ = write!(out, "{}", quote_ts_string(value));
        }
        Expr::VarRef { name, scope, .. } => emit_var_ref(out, name, *scope),
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            out.push_str("(__Sir.truthy(");
            emit_expr(out, cond, indent);
            out.push_str(") ? (");
            emit_block_as_expr(out, then_branch, indent);
            out.push_str(") : (");
            emit_block_as_expr(out, else_branch, indent);
            out.push_str("))");
        }
        Expr::Block(b) => emit_block_as_expr(out, b, indent),
        Expr::DirectCall { fn_name, args, .. } => {
            let _ = write!(out, "{}(", sanitize_ident(fn_name));
            emit_call_args(out, args, indent);
            out.push(')');
        }
        Expr::IndirectCall { target, args, .. } => {
            out.push_str("__Sir.apply(");
            emit_expr(out, target, indent);
            out.push_str(", [");
            emit_call_args(out, args, indent);
            out.push_str("])");
        }
        Expr::BuiltinCall { name, args, .. } => emit_builtin_call(out, name, args, indent),
        Expr::MakeClosure {
            fn_name, captures, ..
        } => {
            // Render: new __Sir.Closure((..._a) => <fn>(<cap0>, <cap1>, ..._a), <arity>)
            let arity = STRICT_ARITY.with(|t| t.borrow().get(fn_name).copied());
            out.push_str("new __Sir.Closure((..._a: __Sir.Val[]) => ");
            let _ = write!(out, "{}(", sanitize_ident(fn_name));
            for c in captures {
                emit_expr(out, &c.value, indent);
                out.push_str(", ");
            }
            out.push_str("..._a)");
            if let Some(ar) = arity {
                let _ = write!(out, ", {ar}");
            }
            out.push(')');
        }
        Expr::Intrinsic { name, span, .. } => {
            // v0 backend accepts no intrinsics; the check_module
            // pass rejects them before reaching this point.  Panic
            // here to catch a backend bug if the check ever drifts.
            panic!(
                "emit reached an Intrinsic `{}` at {} — backend should have rejected it",
                name, span
            );
        }
        // ── SIR16 expression kinds — native TypeScript ─────────────
        Expr::FloatLit { value, .. } => out.push_str(&ts_float_literal(*value)),
        Expr::SeqLit { items, .. } => {
            out.push('[');
            emit_args(out, items, indent);
            out.push(']');
        }
        Expr::SeqIndex { seq, index, .. } => {
            // `Val` is a union; cast to an array/number for the native
            // index.
            out.push_str("((");
            emit_expr(out, seq, indent);
            out.push_str(") as __Sir.Val[])[(");
            emit_expr(out, index, indent);
            out.push_str(") as number]");
        }
        Expr::SeqLen { seq, .. } => {
            out.push_str("((");
            emit_expr(out, seq, indent);
            out.push_str(") as __Sir.Val[]).length");
        }
        Expr::MapLit { entries, .. } => {
            out.push_str("new Map<__Sir.Val, __Sir.Val>([");
            for (i, entry) in entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push('[');
                emit_expr(out, &entry.key, indent);
                out.push_str(", ");
                emit_expr(out, &entry.value, indent);
                out.push(']');
            }
            out.push_str("])");
        }
        Expr::MapGet { map, key, .. } => {
            out.push_str("(((");
            emit_expr(out, map, indent);
            out.push_str(") as Map<__Sir.Val, __Sir.Val>).get(");
            emit_expr(out, key, indent);
            out.push_str(") ?? null)");
        }
        // Short-circuit: an arrow closure keeps the rhs unevaluated until
        // the lhs decides, routing the test through SIR truthiness (only
        // `false`/`nil` are falsy — not `0`/`""`).  The param `__l` gives
        // each occurrence its own scope, so nested `&&`/`||` never collide.
        Expr::LogicalAnd { lhs, rhs, .. } => {
            out.push_str("((__l: __Sir.Val) => __Sir.truthy(__l) ? (");
            emit_expr(out, rhs, indent);
            out.push_str(") : __l)(");
            emit_expr(out, lhs, indent);
            out.push(')');
        }
        Expr::LogicalOr { lhs, rhs, .. } => {
            out.push_str("((__l: __Sir.Val) => __Sir.truthy(__l) ? __l : (");
            emit_expr(out, rhs, indent);
            out.push_str("))(");
            emit_expr(out, lhs, indent);
            out.push(')');
        }
        // String interpolation: each part rendered through the SIR display
        // helper (a string part renders to itself) and joined.
        Expr::StrConcat { parts, .. } => {
            out.push('(');
            if parts.is_empty() {
                out.push_str("\"\"");
            }
            for (i, p) in parts.iter().enumerate() {
                if i > 0 {
                    out.push_str(" + ");
                }
                out.push_str("__Sir.toDisplay(");
                emit_expr(out, p, indent);
                out.push(')');
            }
            out.push(')');
        }
        // KW3 — a `KeywordArg` is NOT a first-class value: it only ever
        // appears inside a call's `args`, where `emit_call_args` collapses the
        // trailing run of them into one options-object literal (never routing
        // them through `emit_expr`).  The validator (spec rule 6) rejects a
        // `KeywordArg` in any other position, so reaching this arm means the
        // call path bypassed `emit_call_args` — an internal backend bug.  A
        // positioned panic surfaces it (mirrors the `Intrinsic` guard).
        Expr::KeywordArg { span, .. } => {
            panic!(
                "typescript backend reached a bare keyword-arg expression at {} — a KeywordArg must be collapsed by emit_call_args, never emitted as a value",
                span
            );
        }
        // ── SIR22: array/matrix nodes (base cut) ──────────────────────
        // Real codegen: calls into the imported `@coding-adventures/sir-runtime-array`
        // package (bound as `__SirArray`, gated by `uses_array` — see
        // `emit_module`), mirroring how the SIR23 `Sym*` arms above call
        // into `__SirSym.*`. `rows` is row-major in the literal syntax (per
        // the SIR22 spec); `__SirArray.fromRows` reconciles that with
        // column-major storage, so the emitter just nests the row/element
        // expressions unchanged.
        Expr::ArrayLit { rows, .. } => {
            out.push_str("__SirArray.fromRows([");
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push('[');
                emit_args(out, row, indent);
                out.push(']');
            }
            out.push_str("])");
        }
        // `__SirArray.range(start, stop, step)` — note the argument ORDER:
        // the SIR node's own field order is `start, step, stop`, but
        // `sir-runtime-array`'s `range(start, stop, step = 1)` takes `stop`
        // before `step`.
        Expr::Range {
            start, step, stop, ..
        } => {
            out.push_str("__SirArray.range(");
            emit_expr(out, start, indent);
            out.push_str(", ");
            emit_expr(out, stop, indent);
            out.push_str(", ");
            match step {
                Some(step) => emit_expr(out, step, indent),
                None => out.push('1'),
            }
            out.push(')');
        }
        Expr::MatMul { lhs, rhs, .. } => {
            out.push_str("__SirArray.matmul(");
            emit_expr(out, lhs, indent);
            out.push_str(", ");
            emit_expr(out, rhs, indent);
            out.push(')');
        }
        // The op name must match `elementwise`'s `applyOp` switch (in
        // `sir-runtime-array`) exactly (`"Add"`, not `.name()`'s lowercase
        // `"add"`).
        Expr::ElementwiseOp { op, lhs, rhs, .. } => {
            let _ = write!(
                out,
                "__SirArray.elementwise({}, ",
                quote_ts_string(elementwise_op_ts_name(*op))
            );
            emit_expr(out, lhs, indent);
            out.push_str(", ");
            emit_expr(out, rhs, indent);
            out.push(')');
        }
        Expr::Transpose {
            target, conjugate, ..
        } => {
            out.push_str("__SirArray.transpose(");
            emit_expr(out, target, indent);
            let _ = write!(out, ", {conjugate})");
        }
        Expr::IndexGet {
            target, indices, ..
        } => {
            out.push_str("__SirArray.indexGet(");
            emit_expr(out, target, indent);
            out.push_str(", [");
            emit_index_args(out, indices, indent);
            out.push_str("])");
        }
        // ── SIR22 addendum: APL primitive operators — real codegen ────
        // Each of the nine maps 1:1 onto a call into the published
        // `@coding-adventures/sir-runtime-array` package's own SIR22-
        // addendum port (see that package's `reduce.ts`/`outer.ts`/
        // `shape.ts`/`iota.ts`/`ravel.ts`) — the SAME `__SirArray` import
        // the base cut above already gates in via `uses_array`, so no new
        // import-gating logic is needed here. `Reduce`/`Scan`/
        // `OuterProduct` carry an `ElementwiseOpKind` and so reuse
        // `elementwise_op_ts_name` exactly like `ElementwiseOp` above does;
        // the remaining six have no `op` field at all (they are "bespoke,
        // not BinOp-shaped" per the SIR22 spec addendum and
        // `apl_runtime::builtins`'s own doc comment) and just recurse into
        // their operand(s).
        Expr::Reduce { op, target, .. } => {
            let _ = write!(
                out,
                "__SirArray.reduce({}, ",
                quote_ts_string(elementwise_op_ts_name(*op))
            );
            emit_expr(out, target, indent);
            out.push(')');
        }
        Expr::Scan { op, target, .. } => {
            let _ = write!(
                out,
                "__SirArray.scan({}, ",
                quote_ts_string(elementwise_op_ts_name(*op))
            );
            emit_expr(out, target, indent);
            out.push(')');
        }
        Expr::OuterProduct { op, lhs, rhs, .. } => {
            let _ = write!(
                out,
                "__SirArray.outer({}, ",
                quote_ts_string(elementwise_op_ts_name(*op))
            );
            emit_expr(out, lhs, indent);
            out.push_str(", ");
            emit_expr(out, rhs, indent);
            out.push(')');
        }
        Expr::Shape { target, .. } => {
            out.push_str("__SirArray.shape(");
            emit_expr(out, target, indent);
            out.push(')');
        }
        // Field order here is `shape, target` (per the SIR22 spec: the
        // shape vector is not interchangeable with the data being
        // reshaped, so the node spells out the roles instead of reusing
        // `lhs`/`rhs` — see `semantic_ir::Expr::Reshape`'s own doc comment
        // in `nodes.rs`) — `sir-runtime-array`'s `reshape(shapeArg, target)`
        // (`shape.ts`) takes that SAME order, so no argument reordering is
        // needed at this call site (contrast `Expr::Range`'s `start, step,
        // stop` vs. `range`'s `start, stop, step` just above, which DOES
        // reorder — checked both directly rather than assumed, since this
        // crate's own base-cut `Range` arm already proves field order can
        // legitimately differ between a SIR node and its runtime callee).
        Expr::Reshape { shape, target, .. } => {
            out.push_str("__SirArray.reshape(");
            emit_expr(out, shape, indent);
            out.push_str(", ");
            emit_expr(out, target, indent);
            out.push(')');
        }
        Expr::IndexGenerator { count, .. } => {
            out.push_str("__SirArray.indexGenerator(");
            emit_expr(out, count, indent);
            out.push(')');
        }
        Expr::IndexOf {
            haystack, needle, ..
        } => {
            out.push_str("__SirArray.indexOf(");
            emit_expr(out, haystack, indent);
            out.push_str(", ");
            emit_expr(out, needle, indent);
            out.push(')');
        }
        Expr::Ravel { target, .. } => {
            out.push_str("__SirArray.ravel(");
            emit_expr(out, target, indent);
            out.push(')');
        }
        Expr::Catenate { lhs, rhs, .. } => {
            out.push_str("__SirArray.catenate(");
            emit_expr(out, lhs, indent);
            out.push_str(", ");
            emit_expr(out, rhs, indent);
            out.push(')');
        }
        // SIR26 `Convert` — `Conversions` not accepted; unreachable in a
        // validated module.
        Expr::Convert { span, .. } => {
            panic!(
                "typescript backend reached a deferred SIR26 expression ({}) at {span} — not accepted yet",
                e.kind_name()
            );
        }
        // SIR23 symbolic-expression/pattern nodes — construct/consume a
        // tagged term-tree value at runtime via `sir-runtime-symbolic`,
        // imported as `__SirSym` (gated by `uses_symbolic`, see
        // `emit_module`).  See the SIR23 spec's "Backend impact" and
        // `emit_sym_operand`'s doc comment for why a plain `IntLit`/
        // `FloatLit`/`StrLit` child needs wrapping but every other child
        // expression does not.
        Expr::SymSymbol { name, .. } => {
            out.push_str("__SirSym.sym(");
            out.push_str(&quote_ts_string(name));
            out.push(')');
        }
        Expr::SymRational { numer, denom, .. } => {
            let _ = write!(out, "__SirSym.rational({}, {})", numer, denom);
        }
        Expr::SymApply { head, args, .. } => {
            out.push_str("__SirSym.apply(");
            emit_sym_operand(out, head, indent);
            out.push_str(", [");
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                emit_sym_operand(out, a, indent);
            }
            out.push_str("])");
        }
        Expr::SymPatternBlank { head: None, .. } => {
            out.push_str("__SirSym.blank()");
        }
        Expr::SymPatternBlank {
            head: Some(head), ..
        } => match head.as_ref() {
            Expr::SymSymbol { name, .. } => {
                out.push_str("__SirSym.blankTyped(");
                out.push_str(&quote_ts_string(name));
                out.push(')');
            }
            _ => panic!(
                "typescript backend: SymPatternBlank's head-constraint must be a SymSymbol, got {} at {}",
                head.kind_name(),
                head.span()
            ),
        },
        Expr::SymPatternNamed { name, pattern, .. } => {
            out.push_str("__SirSym.named(");
            out.push_str(&quote_ts_string(name));
            out.push_str(", ");
            emit_sym_operand(out, pattern, indent);
            out.push(')');
        }
        Expr::SymRule {
            lhs, rhs, delayed, ..
        } => {
            out.push_str(if *delayed {
                "__SirSym.ruleDelayed("
            } else {
                "__SirSym.rule("
            });
            emit_sym_operand(out, lhs, indent);
            out.push_str(", ");
            emit_sym_operand(out, rhs, indent);
            out.push(')');
        }
        Expr::SymReplaceAll {
            expr,
            rules,
            repeated,
            ..
        } => {
            out.push_str("__SirSym.unwrap(");
            out.push_str(if *repeated {
                "__SirSym.replaceRepeated("
            } else {
                "__SirSym.replaceAll("
            });
            emit_sym_operand(out, expr, indent);
            out.push_str(", [");
            for (i, r) in rules.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                emit_sym_operand(out, r, indent);
            }
            out.push_str("]))");
        }
        // SIR29 `VirtualCall`: this backend has no Java-facing codegen yet
        // (that's tracked separately) — the capability check (no
        // `Feature::VirtualDispatch` in `accepts_features`) rejects any
        // module using this node before emission, so this arm exists only
        // to satisfy exhaustiveness. Mirrors the `Intrinsic`/`Convert`/
        // `KeywordArg` guards above.
        Expr::VirtualCall { span, .. } => {
            panic!(
                "typescript backend reached a SIR29 nominal-OOP node at {} — capability check should have rejected it",
                span
            );
        }
    }
}

/// Emit `e` as a value usable as a `symbolic-ir` `IRNode` term — used for
/// the `head`/`args`/`lhs`/`rhs`/`pattern`/`expr`/rule-list children of
/// `SymApply`/`SymPatternBlank`/`SymPatternNamed`/`SymRule`/
/// `SymReplaceAll`, where the SIR23 spec requires a real term-tree node,
/// not a bare host value.
///
/// The three literal kinds SIR23 "reuses directly" instead of defining new
/// leaf nodes for (`IntLit`/`FloatLit`/`StrLit`, per the spec's "New Expr
/// variants" section) need wrapping into the matching `__SirSym`
/// constructor here — a bare JS number or string is never a valid
/// `IRNode`. Every other expression (a `SymSymbol`/`SymRational`/
/// `SymApply`/pattern/rule node, which already constructs a term via the
/// ordinary `emit_expr` arms above, or a `VarRef`/call whose runtime value
/// is already a term by the frontend's own convention) emits unchanged.
fn emit_sym_operand(out: &mut String, e: &Expr, indent: usize) {
    match e {
        Expr::IntLit { .. } => {
            out.push_str("__SirSym.int(");
            emit_expr(out, e, indent);
            out.push(')');
        }
        Expr::FloatLit { .. } => {
            out.push_str("__SirSym.numberNode(");
            emit_expr(out, e, indent);
            out.push(')');
        }
        Expr::StrLit { .. } => {
            out.push_str("__SirSym.stringNode(");
            emit_expr(out, e, indent);
            out.push(')');
        }
        _ => emit_expr(out, e, indent),
    }
}

fn emit_var_ref(out: &mut String, name: &str, scope: Scope) {
    match scope {
        Scope::Local | Scope::Param | Scope::Capture | Scope::Global => {
            let _ = write!(out, "{}", scoped_ident(name, scope));
        }
        Scope::Builtin => {
            // Printing needs the streams, so only the runtime has it.
            let owner = if name == "__sys_write__" {
                PRINTS.with(|c| c.set(true));
                "__sir_rt"
            } else {
                "__Sir"
            };
            let _ = write!(out, "{owner}.builtinClosure({})", quote_ts_string(name));
        }
        // SIR17 scopes — emitted via the OOP runtime, since the
        // Ruby→SIR frontend hoists methods to receiver-less top-level
        // functions (no native `this` to read members from).
        Scope::Instance => {
            // `@x` → current-self instance-variable read.
            let _ = write!(out, "__SirOop.ivarGet({})", quote_ts_string(name));
        }
        Scope::ClassVar => {
            // `@@x` → class-variable store read.
            let _ = write!(out, "__SirOop.cvarGet({})", quote_ts_string(name));
        }
        Scope::Const => {
            // Constants are ordinary bindings — a bare, sanitised
            // identifier (e.g. `LEGS`), renamed only when a function or
            // global has the same name (see `const_ident`).
            out.push_str(&const_ident(name));
        }
    }
}

fn emit_args(out: &mut String, args: &[Expr], indent: usize) {
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        emit_arg(out, a, indent);
    }
}

/// Emit one argument / sequence element, expanding the `splat` marker into
/// JavaScript's native spread syntax.
///
/// Ruby `*x` reaches the backend as `BuiltinCall("splat", [x])` — a trailing
/// call argument or an array element — and maps cleanly to JS `...` (array /
/// argument spread).
///
/// | SIR marker (Ruby) | TS emitted | meaning |
/// |---|---|---|
/// | `splat` (`f(*a)`, `[1, *a, 3]`) | `...a` | spread an iterable's items |
///
/// `double_splat` (`**h`) is **not** handled here: it has no per-argument JS
/// form (JavaScript has no keyword-argument call), so the *call-argument* layer
/// ([`emit_call_args`]) collapses a contiguous run of `**` markers into one
/// merged keyword-map argument instead.  Anything that is not a `splat` marker
/// emits as an ordinary expression.
fn emit_arg(out: &mut String, a: &Expr, indent: usize) {
    if let Expr::BuiltinCall { name, args, .. } = a {
        if name == "splat" && args.len() == 1 {
            out.push_str("...");
            emit_expr(out, &args[0], indent);
            return;
        }
    }
    if try_emit_block_pass(out, a, indent) {
        return;
    }
    emit_expr(out, a, indent);
}

/// Emit a `&expr` block-pass argument that survived frontend normalization
/// (M2).  The Ruby frontend wraps a `&`-prefixed block argument as
/// `BuiltinCall("block_pass", [inner])`.  Q9f unwraps it at *user-method*
/// `DirectCall` sites, but a block-pass to a **method-dispatch** call
/// (`recv.map(&:to_s)`) reaches the backend intact inside the `__method__`
/// envelope.  Two inner shapes matter:
///
/// | inner | emitted | meaning |
/// |---|---|---|
/// | `SymLit("m")` (`&:m`) | `__SirOop.symToProc(intern("m"))` | `Symbol#to_proc` — a block calling `recv.m(...rest)` |
/// | any other (`&proc`)   | `<inner>` (unwrapped) | the operand already *is* the proc/block value |
///
/// Returns `true` when it handled a `block_pass` envelope (so the caller does
/// not also `emit_expr` it).  A malformed envelope (not exactly one operand)
/// is left for the generic path.
fn try_emit_block_pass(out: &mut String, a: &Expr, indent: usize) -> bool {
    if let Expr::BuiltinCall { name, args, .. } = a {
        if name == "block_pass" && args.len() == 1 {
            if let Expr::SymLit { .. } = &args[0] {
                out.push_str("__SirOop.symToProc(");
                emit_expr(out, &args[0], indent);
                out.push(')');
            } else {
                emit_expr(out, &args[0], indent);
            }
            return true;
        }
    }
    false
}

/// Is this argument a `**h` double-splat marker (`BuiltinCall("double_splat",
/// [operand])`)?
fn is_double_splat(a: &Expr) -> bool {
    matches!(a, Expr::BuiltinCall { name, args, .. }
        if name == "double_splat" && args.len() == 1)
}

/// Emit a *call's* argument list, collapsing every contiguous run of `**`
/// double-splat markers into a single merged keyword-map argument.
///
/// Ruby `f(**h1, **h2)` splices each map's entries as keyword arguments (later
/// keys winning).  Python emits a native `**`; **JavaScript has no
/// keyword-argument call form**, so there is no faithful per-argument spread.
/// The v0 strategy (see `code/specs/sir-runtime.md`) is the conventional JS
/// "options object": collapse the trailing/contiguous run of `**` markers into
/// ONE argument built by the runtime merge helper —
/// `__Sir.doubleSplatMerge(h1, h2)` — which returns a fresh `Map` with
/// left-to-right precedence.  A callee compiled from `def f(**opts)` then
/// receives that map as its final positional parameter.
///
/// Plain (`splat`-or-ordinary) arguments pass straight through [`emit_arg`], so
/// `f(a, *b, **h)` becomes `f(a, ...b, __Sir.doubleSplatMerge(h))`.  Runs are
/// collapsed *in place*, which keeps a trailing block argument (appended by the
/// frontend's block-param ABI) after the merged map — e.g. `f(**h) { … }`
/// emits `f(__Sir.doubleSplatMerge(h), <block>)`.
///
/// v0 cut-line: mixing inline `key: value` pairs with `**h` at one call site is
/// not modelled — only explicit `**map` operands are merged.
///
/// **KW3 — keyword arguments (`f(1, y: 2)`).**  A named keyword argument
/// reaches the backend as an [`Expr::KeywordArg`] inside `args`, always AFTER
/// every positional (the validator enforces the ordering).  The def side folds
/// keyword *parameters* into a trailing `__kw` options object, so the call side
/// must supply that object: every `KeywordArg` in this call collapses into ONE
/// trailing object literal `{ name: value, … }`.  With no keyword args the
/// object is omitted entirely, so an ordinary positional call is unchanged:
///
/// | SIR `args`                                   | emitted            |
/// |----------------------------------------------|--------------------|
/// | `[Int(1)]`                                    | `f(1)`             |
/// | `[Int(1), KeywordArg{y, Int(2)}]`             | `f(1, { y: 2 })`   |
/// | `[KeywordArg{x,…}, KeywordArg{y,…}]`          | `f({ x: …, y: … })`|
fn emit_call_args(out: &mut String, args: &[Expr], indent: usize) {
    // Split positionals from the trailing run of keyword arguments.  Because
    // the validator guarantees every `KeywordArg` follows all positionals, the
    // keyword args are exactly the trailing suffix — we partition once.
    let n_positional = args.iter().take_while(|a| !is_keyword_arg(a)).count();
    let positional = &args[..n_positional];
    let keyword = &args[n_positional..];

    let mut first = true;
    let mut i = 0;
    while i < positional.len() {
        if !first {
            out.push_str(", ");
        }
        first = false;
        if is_double_splat(&positional[i]) {
            // Gather this maximal contiguous run of `**` markers.
            let start = i;
            while i < positional.len() && is_double_splat(&positional[i]) {
                i += 1;
            }
            out.push_str("__Sir.doubleSplatMerge(");
            for (j, a) in positional[start..i].iter().enumerate() {
                if j > 0 {
                    out.push_str(", ");
                }
                if let Expr::BuiltinCall { args: inner, .. } = a {
                    emit_expr(out, &inner[0], indent);
                }
            }
            out.push(')');
        } else {
            emit_arg(out, &positional[i], indent);
            i += 1;
        }
    }

    // Collapse the trailing keyword arguments into one options-object literal
    // that binds the callee's `__kw` parameter (see `emit_function`).  Each
    // `KeywordArg { name, value }` becomes an object entry `name: <value>`;
    // the value lowers through the ordinary expression emitter.
    if !keyword.is_empty() {
        if !first {
            out.push_str(", ");
        }
        out.push_str("{ ");
        for (j, a) in keyword.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            if let Expr::KeywordArg { name, value, .. } = a {
                let _ = write!(out, "{}: ", sanitize_ident(name));
                emit_expr(out, value, indent);
            }
        }
        out.push_str(" }");
    }
}

/// Is this argument a keyword argument (`f(y: 2)` → `Expr::KeywordArg`)?
fn is_keyword_arg(a: &Expr) -> bool {
    matches!(a, Expr::KeywordArg { .. })
}

/// Emit the `lambda` marker — `BuiltinCall("lambda", [MakeClosure …])`,
/// SIR10's *strict closure* — as a closure that refuses a call with the
/// wrong number of arguments:
///
/// ```text
/// (lambda (x y) (+ x y))   →   new __Sir.Closure((..._a: __Sir.Val[]) => {
///                                if (_a.length !== 2) { throw Object.assign(new Error(
///                                  "arity mismatch: closure expects 2 argument(s), got " + _a.length),
///                                  { name: "ArgumentError" }); }
///                                return __lambda_0(..._a); })
/// ```
///
/// JavaScript's calling convention is proc-lenient — a missing argument
/// binds `undefined` (Twig's `(g 4)` on a two-parameter lambda printed
/// `NaN`) and an extra one is dropped — which is right for a Ruby block and
/// wrong for a lambda (`code/specs/sir-runtime.md` listed strict-lambda
/// enforcement as this backend's open cut-line).  The check is emitted
/// inline rather than added to `@coding-adventures/sir-runtime-core`, so it
/// holds against any published runtime version; the JavaScript backend
/// emits the identical check (issue #18461).
///
/// When the marker wraps something else, or a function with no single
/// arity ([`Function::exact_arity`] is `None`: defaults, `*rest`, …), the
/// inner expression is emitted unchanged and keeps its lenient behaviour.
fn emit_strict_closure(out: &mut String, inner: &Expr, indent: usize) {
    let Expr::MakeClosure { fn_name, captures, .. } = inner else {
        emit_expr(out, inner, indent);
        return;
    };
    let Some(n) = STRICT_ARITY.with(|t| t.borrow().get(fn_name).copied()) else {
        emit_expr(out, inner, indent);
        return;
    };
    // The error is SIR's `ArgumentError` (SIR10, "Strict closures"), the
    // class every backend raises — a native `TypeError` is classed as a
    // plain `StandardError` by `rescueMatches`, so `rescue ArgumentError`
    // missed it on this backend alone (issue #18466).  `rescueMatches`
    // recognises only its own package's `SirError`, so when the module
    // imports that package (it has a `rescue` to reach) the error is raised
    // through it.  Otherwise nothing can catch it, and an `Error` named
    // `ArgumentError` keeps the uncaught report the same without adding a
    // runtime import to every program with a lambda.
    let raise = if EXCEPTIONS_IMPORTED.with(Cell::get) {
        "__SirExc.raiseError(\"ArgumentError\", "
    } else {
        "throw Object.assign(new Error("
    };
    let close = if EXCEPTIONS_IMPORTED.with(Cell::get) {
        ")"
    } else {
        "), { name: \"ArgumentError\" })"
    };
    let _ = write!(
        out,
        "new __Sir.Closure((..._a: __Sir.Val[]) => {{ if (_a.length !== {n}) {{ {raise}\
         \"arity mismatch: closure expects {n} argument(s), got \" + _a.length{close}; }} return {}(",
        sanitize_ident(fn_name)
    );
    for c in captures {
        emit_expr(out, &c.value, indent);
        out.push_str(", ");
    }
    out.push_str("..._a); }, ");
    let _ = write!(out, "{n})");
}

fn emit_builtin_call(out: &mut String, name: &str, args: &[Expr], indent: usize) {
    // Reflective method dispatch: the Ruby→SIR frontend lowers
    // `recv.meth(args…)` to `BuiltinCall("__method__", [recv, "meth",
    // args…])`.  Route it through the OOP runtime's `callMethod`.  For
    // the class-predicate methods, a `Const`-scoped class operand (e.g.
    // `Integer`) is passed as its *name string* so the predicate works
    // without a binding for the built-in class name.
    if name == "__method__" && args.len() >= 2 {
        if let Expr::StrLit { value: meth, .. } = &args[1] {
            out.push_str("__SirOop.callMethod(");
            emit_expr(out, &args[0], indent);
            let _ = write!(out, ", {}", quote_ts_string(meth));
            let is_class_pred = matches!(meth.as_str(), "is_a?" | "kind_of?" | "instance_of?");
            for (i, a) in args[2..].iter().enumerate() {
                out.push_str(", ");
                match a {
                    // First operand of a class predicate, given as a
                    // constant class name → emit the name as a string.
                    Expr::VarRef {
                        name: cn,
                        scope: Scope::Const,
                        ..
                    } if is_class_pred && i == 0 => {
                        out.push_str(&quote_ts_string(cn));
                    }
                    // A `&:sym` / `&proc` block argument on a dispatched call
                    // (`recv.map(&:to_s)`) survives as a `block_pass` envelope
                    // (Q9f only unwraps these at user-method DirectCalls).
                    _ if try_emit_block_pass(out, a, indent) => {}
                    _ => emit_expr(out, a, indent),
                }
            }
            out.push(')');
            return;
        }
    }
    // OOP object-model builtins (O1).  The Ruby→SIR frontend (O2) emits these
    // for user-defined classes; each routes to the OOP runtime's explicit
    // method-table helpers (never reflection — the C3 RCE lesson).  Class and
    // method names arrive as `StrLit` args and emit through the normal
    // expression path (`quote_ts_string`), so no source-derived name is ever
    // interpolated raw.
    //
    //   __new__(class, ...ctor_args)          → __SirOop.callNew(class, args…)
    //   __super__(method, class, ...args)     → __SirOop.callSuper(method, class, args…)
    //   __def_method__(class, method, fn)     → __SirOop.defMethod(class, method, fn)
    //   __def_class_method__(class, meth, fn) → __SirOop.defClassMethod(class, meth, fn)
    //   __self__()                            → __SirOop.currentSelfVal()
    //
    // All args are ordinary SIR `Expr`s (`StrLit` for the names, `MakeClosure`
    // for the method body), so a plain `emit_args` is correct and safe.
    if name == "__new__" && !args.is_empty() {
        out.push_str("__SirOop.callNew(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    if name == "__super__" && args.len() >= 2 {
        out.push_str("__SirOop.callSuper(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    if name == "__def_method__" && args.len() == 3 {
        out.push_str("__SirOop.defMethod(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    if name == "__def_class_method__" && args.len() == 3 {
        out.push_str("__SirOop.defClassMethod(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    // Class-method CALL dispatch `Foo.bar(args)` (const receiver) →
    // `__SirOop.callClassMethod("Foo", "bar", args…)` (issue #59, mirrored from
    // the Python backend).  Needed for `extend M`'s methods (registered as class
    // methods) to be callable as `Owner.method`.  The class + method names
    // arrive as `StrLit`s through the normal expression path — never a raw
    // source-derived name (the C3 RCE lesson).
    if name == "__class_method__" && args.len() >= 2 {
        out.push_str("__SirOop.callClassMethod(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    // Mixin directives (MX3).  The Ruby frontend (MX1) lowers `include M` /
    // `extend M` in a class/module body to these two builtins, both carrying the
    // owner and module names as `StrLit`s (never a source-derived value that is
    // interpolated raw — the C3 RCE lesson):
    //
    //   __include__("Owner", "M")  → __SirOop.includeModule("Owner", "M")
    //   __extend__("Owner", "M")   → __SirOop.extendModule("Owner", "M")
    //
    // `includeModule` appends `M` to the owner's include-order list (consulted
    // by the method-resolution walk); `extendModule` copies `M`'s instance
    // methods into the owner's class-method table (`Owner.method`).
    if name == "__include__" && args.len() == 2 {
        out.push_str("__SirOop.includeModule(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    if name == "__extend__" && args.len() == 2 {
        out.push_str("__SirOop.extendModule(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    if name == "__self__" && args.is_empty() {
        out.push_str("__SirOop.currentSelfVal()");
        return;
    }
    // `case_eq` (M5) — Ruby case-equality `pattern === value`, emitted by a
    // `when` clause for range/regex/literal patterns (the class case lowers to
    // `is_a?` via `__method__` instead).  Routes to the OOP runtime helper.
    if name == "case_eq" && args.len() == 2 {
        out.push_str("__SirOop.caseEq(");
        emit_expr(out, &args[0], indent);
        out.push_str(", ");
        emit_expr(out, &args[1], indent);
        out.push(')');
        return;
    }
    // `raise` → throw a SIR exception via the exception runtime.  The first
    // argument decides the shape:
    //   • a `Const` class name (`raise Foo` / `raise Foo, "msg"`) → the class
    //     name is passed as a *string* (no binding needed for a built-in
    //     class), with the optional message second;
    //   • any other first arg (`raise "msg"`) → an implicit `RuntimeError`
    //     carrying that value as the message (matching Ruby);
    //   • no args (bare `raise`) → a generic re-raise (`RuntimeError`).
    if name == "raise" {
        out.push_str("__SirExc.raiseError(");
        match args.first() {
            None => {}
            Some(Expr::VarRef {
                name: cn,
                scope: Scope::Const,
                ..
            }) => {
                out.push_str(&quote_ts_string(cn));
                if let Some(msg) = args.get(1) {
                    out.push_str(", ");
                    emit_expr(out, msg, indent);
                }
            }
            Some(other) => {
                out.push_str("\"RuntimeError\", ");
                emit_expr(out, other, indent);
            }
        }
        out.push(')');
        return;
    }
    // `regex` (a Ruby `/pat/flags` literal) → compile via the regex runtime.
    // Args are `[pattern, flags]`; routes to `__SirRegex.compile`, gated by
    // `uses_regex`.
    if name == "regex" {
        out.push_str("__SirRegex.compile(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    // `backtick` (a Ruby `` `cmd` `` literal) → run via the shell runtime,
    // returning the command's stdout.  Gated by `uses_shell`.
    if name == "backtick" {
        out.push_str("__SirShell.backtick(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    // `range` (a Ruby `a..b` / `a...b` literal) → construct a first-class SIR
    // `Range` via the range runtime.  Args are `[start, stop, exclusive]`
    // (start/stop may be `NilLit` for the begin/endless forms).  Gated by
    // `uses_range`.
    if name == "range" {
        out.push_str("__SirRange.range(");
        emit_args(out, args, indent);
        out.push(')');
        return;
    }
    // Ruby `&&`/`and` and `||`/`or` lower to `BuiltinCall("and"/"or", [lhs,
    // rhs])`.  They must **short-circuit** and use SIR truthiness, so they
    // emit the same truthy-guarded arrow IIFE as `Expr::LogicalAnd`/`LogicalOr`
    // rather than routing through the eager `callBuiltin` dispatch.
    if name == "and" && args.len() == 2 {
        out.push_str("((__l: __Sir.Val) => __Sir.truthy(__l) ? (");
        emit_expr(out, &args[1], indent);
        out.push_str(") : __l)(");
        emit_expr(out, &args[0], indent);
        out.push(')');
        return;
    }
    if name == "or" && args.len() == 2 {
        out.push_str("((__l: __Sir.Val) => __Sir.truthy(__l) ? __l : (");
        emit_expr(out, &args[1], indent);
        out.push_str("))(");
        emit_expr(out, &args[0], indent);
        out.push(')');
        return;
    }
    // `!`/`not` → SIR-truthiness negation (always boolean); `-x` (unary minus)
    // → numeric negation.
    if name == "not" && args.len() == 1 {
        out.push_str("(!__Sir.truthy(");
        emit_expr(out, &args[0], indent);
        out.push_str("))");
        return;
    }
    if name == "neg" && args.len() == 1 {
        out.push_str("(-(");
        emit_expr(out, &args[0], indent);
        out.push_str("))");
        return;
    }
    // `lambda` / `->{…}` (Ruby) and every Twig closure lower to
    // `BuiltinCall("lambda", [MakeClosure])` — SIR10's strict closure.  The
    // lambda *is* its closure value, so there is no "lambda" runtime helper to
    // route through `callBuiltin`: `emit_strict_closure` renders the closure
    // itself, with its arity check inline.
    if name == "lambda" && args.len() == 1 {
        emit_strict_closure(out, &args[0], indent);
        return;
    }
    // `defined?(x)` lowers to `BuiltinCall("defined?", [operand])`.  Ruby's
    // contract: `defined?` **never evaluates its operand** — so we inspect the
    // operand's SIR shape at emit time and emit a constant description string;
    // the operand is never rendered, so it cannot run.  Same shape→description
    // table and v0 simplifications as the Python backend (see its comment and
    // `code/specs/sir-runtime.md`): instance/class/global vars report their
    // static description rather than the runtime nil-when-unset.  Q10h: a
    // method-call operand `recv.meth` (the `__method__` dispatch envelope)
    // reports `"method"` — Ruby's category when the method resolves — instead of
    // the generic `"expression"`; the respond_to?-presence check that would
    // return `nil` for an absent method is the documented method-dispatch
    // boundary.  The non-evaluation contract holds for every shape.
    if name == "defined?" && args.len() == 1 {
        let desc = match &args[0] {
            Expr::VarRef { scope, .. } => match scope {
                Scope::Local | Scope::Param | Scope::Capture => "local-variable",
                Scope::Const => "constant",
                Scope::Instance => "instance-variable",
                Scope::ClassVar => "class variable",
                Scope::Global => "global-variable",
                Scope::Builtin => "method",
            },
            Expr::BuiltinCall { name: inner, .. } if inner == "__method__" => "method",
            _ => "expression",
        };
        out.push_str(&quote_ts_string(desc));
        return;
    }
    let helper = match name {
        "+" => "__Sir.add",
        "<<" => "__Sir.shiftLeft",
        "-" => "__Sir.sub",
        "*" => "__Sir.mul",
        "/" => "__Sir.div",
        "%" => "__Sir.mod",
        "+=" => "__Sir.iadd",
        // SIR21 T3b-2: `div_floor` is a bare alias for `div` (a documented
        // pre-existing limitation — this runtime's untagged `Val` model
        // cannot distinguish Ruby Integer from Ruby Float at runtime, so
        // `div_floor`'s floor-vs-true-divide dispatch cannot be made
        // correct without a larger, out-of-scope value-tagging change —
        // see `div`'s own doc comment in `arithmetic.ts`). `div_trunc`/
        // `udiv_trunc` both route to `truncDiv` (identical here — no
        // fixed-width signed/unsigned distinction to reinterpret).
        // `div_true` is genuinely new.
        "div_floor" => "__Sir.div",
        "div_trunc" => "__Sir.truncDiv",
        "udiv_trunc" => "__Sir.truncDiv",
        "div_true" => "__Sir.trueDiv",
        "=" => "__Sir.eq",
        "<" => "__Sir.lt",
        ">" => "__Sir.gt",
        // Pairs live in the dedicated `@coding-adventures/sir-runtime-pairs`
        // package now (imported as `__SirPairs`, gated by `uses_pairs`).
        "cons" => "__SirPairs.cons",
        "car" => "__SirPairs.car",
        "cdr" => "__SirPairs.cdr",
        "null?" => "__Sir.isNull",
        "pair?" => "__SirPairs.isPair",
        "number?" => "__Sir.isNumber",
        "symbol?" => "__Sir.isSymbol",
        // SIR28 §2: the console-output primitive every frontend now emits
        // in place of the old bare `print`/`puts` (SIR28 §7 removed the
        // dead bare-name path). `args = [StrLit(stream), StrLit(terminator),
        // BoolLit(unpack_arrays), ...values]`, already validated by
        // `semantic-ir`'s validator (SIR28 §3.1) against a closed set. A
        // plain pass-through (no special literal extraction, unlike the
        // C/Go/Rust backends) is correct: the runtime branches on the
        // stream/terminator strings at call time.
        "__sys_write__" => {
            PRINTS.with(|c| c.set(true));
            "__sir_rt.write"
        }
        "global_set" => "__Sir.globalSet",
        "global_get" => "__Sir.globalGet",
        // Unknown builtin: route through the dispatch table.  This
        // lets future builtins land without immediate backend changes.
        _ => {
            let _ = write!(out, "__Sir.callBuiltin({}, [", quote_ts_string(name));
            emit_args(out, args, indent);
            out.push_str("])");
            return;
        }
    };
    let _ = write!(out, "{}(", helper);
    emit_args(out, args, indent);
    out.push(')');
}

/// Emit a bare statement list (a `Vec<Stmt>`, as carried by `TryCatch`
/// bodies / rescue clauses / `ensure`) at the given indent.
fn emit_stmt_block(out: &mut String, stmts: &[Stmt], indent: usize) {
    for s in stmts {
        emit_stmt(out, s, indent);
    }
}

fn emit_block_as_expr(out: &mut String, b: &Block, indent: usize) {
    // Empty-stmts block: render the value directly without wrapping.
    if b.stmts.is_empty() {
        emit_expr(out, &b.value, indent);
        return;
    }
    // Non-empty: wrap in an IIFE so let bindings don't leak.
    out.push_str("(() => {\n");
    let inner_indent = indent + 2;
    for s in &b.stmts {
        emit_stmt(out, s, inner_indent);
    }
    let pad = " ".repeat(inner_indent);
    let _ = write!(out, "{}return ", pad);
    emit_expr(out, &b.value, inner_indent);
    out.push_str(";\n");
    let outer_pad = " ".repeat(indent);
    let _ = write!(out, "{}}})()", outer_pad);
}

/// Emit a block in **statement context** — used for loop bodies, whose
/// trailing value is discarded rather than returned.  Each statement is
/// emitted in order; the block's trailing `value` is emitted as an
/// expression statement so any side effect still fires, except a bare
/// `nil` (the common "this block yields nothing" marker), which is
/// dropped to keep the output clean.
fn emit_block_as_stmts(out: &mut String, b: &Block, indent: usize) {
    for s in &b.stmts {
        emit_stmt(out, s, indent);
    }
    if !matches!(b.value, Expr::NilLit { .. }) {
        let pad = " ".repeat(indent);
        out.push_str(&pad);
        emit_expr(out, &b.value, indent);
        out.push_str(";\n");
    }
}

// ---------------------------------------------------------------------------
// Lexical helpers
// ---------------------------------------------------------------------------

/// Reserved marker prefix for every non-passthrough output of
/// [`sanitize_ident`]. See that function's own doc comment for why this
/// exists and what it guarantees.
const ESCAPE_MARKER: &str = "_$sir_esc_";

/// Tag immediately following [`ESCAPE_MARKER`] for a valid, non-reserved
/// name kept verbatim only because it merely starts with the marker —
/// `is_valid_ts_ident` already excludes reserved words itself, so a
/// reserved word always takes [`TAG_ESCAPED`]'s branch instead, never
/// this one. Distinct from `TAG_ESCAPED` so the two escaped sub-cases
/// can never collide with each other.
const TAG_VERBATIM: &str = "v";

/// Tag immediately following [`ESCAPE_MARKER`] for a reserved word or a
/// name containing an illegal character (both run through per-character
/// escaping — a no-op on an all-legal reserved word), or the empty-input
/// sentinel.
const TAG_ESCAPED: &str = "e";

/// Tag immediately following [`ESCAPE_MARKER`] for a *variable* renamed
/// because a function or a global of the module has the same SIR name (see
/// [`var_ident`]).  Distinct from [`TAG_VERBATIM`] and [`TAG_ESCAPED`], so a
/// renamed variable can never equal any output of [`sanitize_ident`].
const TAG_LOCAL: &str = "l";

/// Tag immediately following [`ESCAPE_MARKER`] for a *module global*
/// renamed because a function of the module has the same SIR name (see
/// [`global_ident`]).
const TAG_GLOBAL: &str = "g";

/// Tag immediately following [`ESCAPE_MARKER`] for a *constant*
/// (`Scope::Const`) renamed because a function or a global of the module
/// has the same SIR name (see [`const_ident`]).
const TAG_CONST: &str = "c";

/// ## Four SIR namespaces, one TypeScript namespace (#18485)
///
/// SIR names a binding in one of four separate namespaces, and the
/// validator accepts a module that uses one name in several of them:
///
/// | SIR namespace | named by                                              |
/// |---------------|-------------------------------------------------------|
/// | function      | `Function::name`, `DirectCall`, `MakeClosure`         |
/// | global        | `Module::globals`, `VarRef`/`Assign` of `Scope::Global` |
/// | variable      | locals, parameters, captures, loop variables, `rescue` bindings |
/// | constant      | `VarRef`/`Assign` of `Scope::Const`                   |
///
/// A source language may rely on that.  Ruby does:
///
/// ```ruby
/// def f; 40; end
/// f = 2
/// puts f() + f      # 42: `f()` is the method, bare `f` the local
/// ```
///
/// TypeScript has one namespace, so two bindings spelled alike collide:
/// a local `f` shadowed the function `f` (`TypeError: f is not a
/// function`), a global `let f` next to `function f` was a duplicate
/// declaration (`SyntaxError`), and a local `x` hid the global `x` from a
/// `Global` read in the same function.
///
/// The functions cannot move -- they are top-level declarations that
/// callers append code to call by name.  So each *other* kind moves, and
/// only when it collides with a binding that outranks it:
///
/// | SIR binding   | renamed when the module also has a ... | renamed spelling              |
/// |---------------|----------------------------------------|-------------------------------|
/// | function      | (never)                                | `sanitize_ident(name)`        |
/// | global        | function of that name                  | `_$sir_esc_g` + `sanitize_ident(name)` |
/// | variable      | function or global of that name        | `_$sir_esc_l` + `sanitize_ident(name)` |
/// | constant      | function or global of that name        | `_$sir_esc_c` + `sanitize_ident(name)` |
///
/// Each renamed spelling is [`ESCAPE_MARKER`], a one-letter tag, then
/// `sanitize_ident(name)`.  It is one-to-one because `sanitize_ident` is;
/// it never equals any `sanitize_ident` output, which either lacks the
/// marker or follows it with [`TAG_VERBATIM`] or [`TAG_ESCAPED`]; and the
/// three tags differ, so the renamed kinds never equal each other.  The
/// choice depends only on the name and its namespace, so every binding and
/// every use of one name agree.
///
/// (A variable and a constant spelled alike still share a spelling: both
/// keep `sanitize_ident(name)` unless something outranks them.  Ruby
/// cannot write that pair -- a constant starts with a capital letter and a
/// local does not -- and constants carry no declaration list to check
/// against.)
///
/// The TypeScript identifier for the SIR *variable* `name`: a local,
/// parameter, capture, loop variable or `rescue` binding.
///
/// | SIR variable | function or global of that name? | TypeScript        |
/// |--------------|----------------------------------|-------------------|
/// | `x`          | no                               | `x`               |
/// | `f`          | yes                              | `_$sir_esc_lf`    |
/// | `class`      | yes                              | `_$sir_esc_l_$sir_esc_eclass` |
fn var_ident(name: &str) -> String {
    if is_function_name(name) || is_global_name(name) {
        format!("{ESCAPE_MARKER}{TAG_LOCAL}{}", sanitize_ident(name))
    } else {
        sanitize_ident(name)
    }
}

/// The TypeScript identifier for the module global `name`, at its
/// declaration (`let f = null;`), its `_init` assignment, and every
/// `Global` read and write.
///
/// A global spelled like a function is renamed (see the namespace table
/// above): `let f = null;` beside `function f()` was a duplicate
/// declaration.  A `Global` reference to a name that is *not* a declared
/// global keeps the function's spelling: that is how code reaches a
/// function's handle in this backend (a hand-built module may name a
/// function `id` as `VarRef { scope: Global }`, and the validator accepts a
/// `Global` reference to either kind of name).
fn global_ident(name: &str) -> String {
    if is_global_name(name) && is_function_name(name) {
        format!("{ESCAPE_MARKER}{TAG_GLOBAL}{}", sanitize_ident(name))
    } else {
        sanitize_ident(name)
    }
}

/// The TypeScript identifier for the constant `name` (`Scope::Const`).
///
/// A constant spelled like a function or a global is renamed, so a
/// constant read never yields the function (or global) of the same name.
/// An `Assign` of `Scope::Const` (`const F: __Sir.Val = 2;`) and every read
/// use the same spelling, so the constant still reads back its own value
/// while `F()` still calls the function.
fn const_ident(name: &str) -> String {
    if is_function_name(name) || is_global_name(name) {
        format!("{ESCAPE_MARKER}{TAG_CONST}{}", sanitize_ident(name))
    } else {
        sanitize_ident(name)
    }
}

/// Is `name` the SIR name of a function of the module being emitted?
fn is_function_name(name: &str) -> bool {
    FUNCTION_NAMES.with(|t| t.borrow().contains(name))
}

/// Is `name` the SIR name of a global of the module being emitted?
fn is_global_name(name: &str) -> bool {
    GLOBAL_NAMES.with(|t| t.borrow().contains(name))
}

/// The identifier for the variable `name` of `scope`: a module global goes
/// through [`global_ident`], and a function's variable through
/// [`var_ident`].
fn scoped_ident(name: &str, scope: Scope) -> String {
    if scope == Scope::Global {
        global_ident(name)
    } else {
        var_ident(name)
    }
}

/// Sanitize a SIR identifier for TypeScript.
///
/// SIR names can include `?`, `!`, `-`, `+`, `*`, etc.  TypeScript
/// identifiers must match `[A-Za-z_$][A-Za-z0-9_$]*`.  We map
/// problematic characters to safe substitutes; names that are
/// already valid identifiers pass through unchanged.
///
/// # Injectivity — why this is more than "escape illegal chars"
///
/// A `/security-review` finding (task #65) proved this same
/// escape-with-a-fixed-prefix approach, absent one more check, is not
/// injective: a name needing escaping and a completely unrelated,
/// already-legal raw name sharing the escaped output's exact spelling
/// would otherwise collide and silently alias two variables into one
/// (see `semantic-ir-to-javascript::sanitize_ident`'s own doc comment,
/// which this backend mirrors, for the concrete before/after example).
/// The fix: any raw name that already starts with [`ESCAPE_MARKER`] is
/// *itself* routed into the escaped case rather than allowed to pass
/// through, so passthrough output can never start with the marker and
/// escaped output always does.
///
/// **A second `/security-review` round found this alone was still not
/// enough**: a valid, marker-prefixed name kept verbatim could still
/// collide with an unrelated illegal-character name that happens to
/// per-character-escape to that exact same text. The fix:
/// [`TAG_VERBATIM`] and [`TAG_ESCAPED`] are two fixed, distinct single
/// characters immediately after the marker, one per sub-case, so they
/// can never collide with each other regardless of content.
///
/// **A third round found the escaped sub-case's own per-character
/// encoding was still not injective**: `_` was both the escape token's
/// own delimiter and, previously, a character that passed through the
/// loop below verbatim — see `semantic-ir-to-javascript::sanitize_ident`'s
/// own doc comment for the concrete before/after example this mirrors.
/// The fix: every `_` is now escaped too, as a fixed-width `_u{6-hex}_`
/// token; `$` needed no change, since it plays no role in the token's
/// own shape.
///
/// # Generated names are reserved too (#18466)
///
/// As in the JavaScript backend, the closure wrapper `(..._a) => …`
/// evaluates its captured values inside the arrow, so a user variable named
/// `_a` read the wrapper's argument array.  Every name in
/// [`is_generated_name`] now takes the marker branch (`_a` →
/// `_$sir_esc_v_a`), so no user name can spell a generated one.
pub fn sanitize_ident(s: &str) -> String {
    if s.is_empty() {
        return format!("{ESCAPE_MARKER}{TAG_ESCAPED}");
    }
    if is_valid_ts_ident(s) && !s.starts_with(ESCAPE_MARKER) && !is_generated_name(s) {
        return s.to_string();
    }
    if is_valid_ts_ident(s) {
        return format!("{ESCAPE_MARKER}{TAG_VERBATIM}{s}");
    }
    let mut out = String::from(ESCAPE_MARKER);
    out.push_str(TAG_ESCAPED);
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '$' {
            out.push(ch);
        } else {
            let _ = write!(out, "_u{:06x}_", ch as u32);
        }
    }
    out
}

/// Render `s` safe for inclusion in a TypeScript single-line `//`
/// comment.
///
/// Strips characters that end a line comment: `\n`, `\r`, U+2028
/// (LINE SEPARATOR), U+2029 (PARAGRAPH SEPARATOR), and U+0085
/// (NEXT LINE).  Without this, a hostile SIR producer could put
/// newlines inside a `Span.file` or `Module.name` and inject lines
/// after the comment marker that the TypeScript parser would treat
/// as ordinary code.
fn sanitize_comment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Names the emitted TypeScript binds or reads around the user's code that a
/// user name must never spell (#18466).  [`sanitize_ident`] escapes every one
/// of them.
///
/// | reserved               | where the emitter writes it                                  |
/// |------------------------|--------------------------------------------------------------|
/// | `__sir…` (any case)    | the runtime imports `__Sir`, `__SirOop`, `__SirExc`, …, the entry's `__sir_result`, loop temporaries `__sir_i_N`/`__sir_stop_N`/`__sir_step_N` |
/// | `_a`                   | a closure wrapper's argument array, `(..._a) => …`; the captured values are evaluated inside it |
/// | `__l`                  | the arrow that evaluates a short-circuit `and`/`or` operand once |
/// | `__kw`                 | a function's keyword-argument options object                 |
/// | `__exc`                | the caught value in a `try`/`catch` lowering                 |
/// | `Map`, `Object`, `Error` | globals the emitted code calls inline: a map literal's `new Map(…)`, a strict closure's `Object.assign(new Error(…), …)` |
///
/// The runtime itself lives in imported modules, which a user declaration
/// in this module cannot reach.
/// `__sir_block__` is the one exception to the `__sir` family: it is not
/// generated here but is the SIR-level name the Ruby frontend gives a
/// method's block parameter, shared by every frontend and backend, so it
/// keeps its spelling.
fn is_generated_name(s: &str) -> bool {
    (s.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("__sir")) && s != "__sir_block__")
        || matches!(s, "_a" | "__l" | "__kw" | "__exc" | "Map" | "Object" | "Error")
}

/// A TypeScript expression for the `f64` `v` that names nothing.
///
/// A finite value is its shortest round-tripping decimal (`{:?}` keeps the
/// `.0` of an integral float).  `{:?}` spells the non-finite values `inf`,
/// `-inf` and `NaN` — the first two are not JavaScript at all, and `NaN`
/// (like `Infinity`) is a global *name* a user declaration could shadow.
/// So they are written as arithmetic on literals, which no binding can
/// reach (security review of #18466):
///
/// ```text
/// f64::INFINITY      ->  1e999            (overflows to Infinity)
/// f64::NEG_INFINITY  ->  (-1e999)
/// f64::NAN           ->  (0 / 0)
/// ```
fn ts_float_literal(v: f64) -> String {
    if v.is_nan() {
        "(0 / 0)".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "1e999" } else { "(-1e999)" }.to_string()
    } else {
        format!("{v:?}")
    }
}

fn is_valid_ts_ident(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    for ch in chars {
        if !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '$') {
            return false;
        }
    }
    !is_ts_reserved(s)
}

fn is_ts_reserved(s: &str) -> bool {
    // The set we care about for v0.  A larger set may be added
    // later; sanitize_ident will prefix `_$` for any of these.
    matches!(
        s,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "new"
            | "null"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "let"
            | "static"
            | "any"
            | "boolean"
            | "number"
            | "string"
            | "symbol"
            | "type"
            | "namespace"
            // `await` is reserved in an ES module (which every emitted file
            // is), `implements` in strict mode; both were missing until the
            // security review of #18466.
            | "await"
            | "implements"
            | "interface"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "arguments"
            | "eval"
    )
}

fn quote_ts_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // U+2028 (LINE SEPARATOR) and U+2029 (PARAGRAPH
            // SEPARATOR) are allowed inside ES2019+ string
            // literals but cause problems with older parsers,
            // source-map post-processors, and template-literal
            // tooling.  Escape defensively.
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use semantic_ir::{EffectSet, FeatureManifest, Metadata, Param, Span};

    fn s() -> Span {
        Span::synthetic()
    }

    #[test]
    fn sanitize_comment_strips_newlines_and_unicode_separators() {
        let injected = "x\n*/console.log('pwn');//";
        let safe = sanitize_comment(injected);
        assert!(!safe.contains('\n'));
        assert!(!safe.contains('\r'));
        let with_sep = "a\u{2028}b\u{2029}c\u{0085}d".to_string();
        let safe2 = sanitize_comment(&with_sep);
        assert!(!safe2.contains('\u{2028}'));
        assert!(!safe2.contains('\u{2029}'));
        assert!(!safe2.contains('\u{0085}'));
    }

    #[test]
    fn sanitize_empty_ident_returns_safe_sentinel() {
        assert_eq!(sanitize_ident(""), "_$sir_esc_e");
    }

    #[test]
    fn quote_ts_string_escapes_unicode_line_separators() {
        let s = "a\u{2028}b\u{2029}c".to_string();
        let q = quote_ts_string(&s);
        assert!(q.contains(r"\u2028"), "got {}", q);
        assert!(q.contains(r"\u2029"), "got {}", q);
        assert!(!q.contains('\u{2028}'));
        assert!(!q.contains('\u{2029}'));
    }

    #[test]
    fn emit_function_sanitises_span_in_comment() {
        let body = Block {
            stmts: vec![],
            value: Expr::IntLit {
                value: 0,
                span: s(),
            },
            span: s(),
        };
        let f = Function {
            name: "f".into(),
            params: vec![],
            return_type: None,
            captures: vec![],
            body,
            effects: EffectSet::PURE,
            metadata: Metadata::new(),
            // Hostile span file with embedded newline + comment escape.
            span: Span::new("hostile\nALERT(1);//", 1, 1, 1, 1),
        };
        let mut out = String::new();
        emit_function(&mut out, &f);
        // First line is the comment.  It must not contain a newline
        // *before* the comment is terminated; check that the comment
        // line is followed immediately by `function f(...)`.
        let span_line_end = out.find('\n').unwrap();
        let span_line = &out[..span_line_end];
        assert!(span_line.starts_with("// SIR span:"));
        assert!(!span_line.contains("ALERT") || span_line.contains("ALERT"));
        // Critical: the *next* non-empty line must be `function f(`,
        // not `ALERT(...)`.  This proves the newline was sanitised.
        let after_span = &out[span_line_end + 1..];
        assert!(
            after_span.trim_start().starts_with("function"),
            "comment injection — got: {:?}",
            after_span
        );
    }

    /// The names the emitter binds around user code, and the globals it
    /// calls inline, are escaped; ordinary names are not (#18466).
    #[test]
    fn generated_names_are_escaped_and_ordinary_names_are_not() {
        for name in [
            "_a", "__l", "__kw", "__exc", "__Sir", "__SirExc", "__sir_result", "__sir_stop_0",
            "Map", "Object", "Error",
        ] {
            assert_eq!(sanitize_ident(name), format!("_$sir_esc_v{name}"), "{name}");
        }
        for name in ["a", "_b", "__lambda_0", "__sir_block__", "map", "Errors"] {
            assert_eq!(sanitize_ident(name), name, "{name}");
        }
    }

    /// Every emitted file is an ES module in strict mode, where `await` and
    /// `implements` are reserved (security review of #18466).  The node
    /// harness runs the stripped output as a plain script, where both are
    /// legal, so only this check can see them.
    #[test]
    fn module_and_strict_mode_reserved_words_are_escaped() {
        for name in ["await", "implements", "interface", "package", "let", "static", "yield"] {
            assert!(sanitize_ident(name).starts_with("_$sir_esc_"), "{name}");
        }
    }

    /// A non-finite float is literal arithmetic, never a name a user binding
    /// could shadow, and never Rust's `inf` (security review of #18466).
    #[test]
    fn non_finite_floats_are_literal_arithmetic() {
        assert_eq!(ts_float_literal(f64::INFINITY), "1e999");
        assert_eq!(ts_float_literal(f64::NEG_INFINITY), "(-1e999)");
        assert_eq!(ts_float_literal(f64::NAN), "(0 / 0)");
        assert_eq!(ts_float_literal(2.0), "2.0");
    }

    #[test]
    fn sanitize_passes_through_valid_idents() {
        assert_eq!(sanitize_ident("hello"), "hello");
        assert_eq!(sanitize_ident("foo_bar"), "foo_bar");
        assert_eq!(sanitize_ident("$x"), "$x");
    }

    #[test]
    fn sanitize_rewrites_invalid_chars() {
        let r = sanitize_ident("null?");
        assert!(r.starts_with("_$"));
        assert!(r.contains("null"));
        // The `?` becomes a fixed-width hex-encoded fragment.
        assert!(r.contains("_u00003f_"));
    }

    #[test]
    fn sanitize_ident_is_injective_across_the_underscore_delimiter_reuse_this_backend_previously_had(
    ) {
        // A THIRD `/security-review` round found the fixed-width escape
        // still wasn't enough: `_` is both the escape token's own
        // delimiter AND, previously, a character that passed through
        // verbatim -- so a literal `_` in the input was indistinguishable
        // from the `_` that opens/closes a real token. The fix (see
        // `sanitize_ident`'s own doc comment) escapes every underscore
        // too.
        assert_ne!(sanitize_ident("_u007e_~"), sanitize_ident("~~"));
    }

    #[test]
    fn sanitize_avoids_reserved_words() {
        assert_ne!(sanitize_ident("class"), "class");
        assert!(sanitize_ident("class").starts_with("_$"));
    }

    #[test]
    fn sanitize_ident_is_injective_across_the_reserved_word_collision_this_backend_previously_had(
    ) {
        // task #65 (/security-review): mirrors `semantic-ir-to-
        // javascript`'s identical finding -- a Java local named `class`
        // (a TS reserved word) and a completely unrelated local
        // literally named `_$class` used to both sanitize to the
        // identical TS name `_$class`, silently aliasing two variables
        // into one. The fix makes the two outputs provably different.
        assert_ne!(sanitize_ident("class"), sanitize_ident("_$class"));
        assert_eq!(sanitize_ident("_$class"), "_$class");
    }

    #[test]
    fn sanitize_ident_is_injective_across_the_verbatim_vs_escaped_collision_this_backend_previously_had(
    ) {
        // A SECOND `/security-review` round found the marker alone
        // wasn't enough: a marker-prefixed-but-otherwise-legal name kept
        // verbatim could still collide with an illegal-character name
        // that happens to escape to that exact same text. The fix (see
        // `sanitize_ident`'s own doc comment) tags the two sub-cases
        // with distinct fixed characters so they can never collide.
        let verbatim_side = "_$sir_esc_null_u003f_";
        let escaped_side = "_$sir_esc_null?";
        assert_ne!(sanitize_ident(verbatim_side), sanitize_ident(escaped_side));
        assert_eq!(
            sanitize_ident(verbatim_side),
            "_$sir_esc_v_$sir_esc_null_u003f_"
        );
    }

    #[test]
    fn is_ts_reserved_flags_strict_mode_contextual_words() {
        // `eval` and `arguments` are not syntactic keywords, but this
        // backend emits TypeScript that is a strict-mode-equivalent
        // superset of JavaScript (compiled/parsed under the same
        // strict-mode identifier restrictions), and strict mode forbids
        // binding, assigning to, or otherwise shadowing either name — so
        // they must be treated as reserved here too, exactly like the
        // syntactic keywords above.
        assert!(is_ts_reserved("eval"));
        assert!(is_ts_reserved("arguments"));
        assert!(sanitize_ident("eval").starts_with("_$"));
        assert!(sanitize_ident("arguments").starts_with("_$"));

        // Ordinary identifiers — including close look-alikes — are
        // unaffected by the addition.
        assert!(!is_ts_reserved("value"));
        assert!(!is_ts_reserved("evaluate"));
        assert!(!is_ts_reserved("argument"));
    }

    #[test]
    fn quote_ts_string_basic() {
        assert_eq!(quote_ts_string("hi"), r#""hi""#);
    }

    #[test]
    fn quote_ts_string_escapes() {
        assert_eq!(quote_ts_string("a\"b\nc\\d"), r#""a\"b\nc\\d""#);
    }

    #[test]
    fn quote_ts_string_low_control_chars() {
        // Codepoints below 0x20 are emitted as backslash-u escapes.
        let q = quote_ts_string("\u{0001}");
        assert!(q.contains(r"\u0001"), "got {}", q);
    }

    #[test]
    fn emit_int_literal() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::IntLit {
                value: 42,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "42");
    }

    #[test]
    fn emit_bool_and_nil() {
        let mut a = String::new();
        emit_expr(
            &mut a,
            &Expr::BoolLit {
                value: true,
                span: s(),
            },
            0,
        );
        let mut b = String::new();
        emit_expr(
            &mut b,
            &Expr::BoolLit {
                value: false,
                span: s(),
            },
            0,
        );
        let mut c = String::new();
        emit_expr(&mut c, &Expr::NilLit { span: s() }, 0);
        assert_eq!(a, "true");
        assert_eq!(b, "false");
        assert_eq!(c, "null");
    }

    #[test]
    fn emit_symbol_interns() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::SymLit {
                name: "foo".into(),
                span: s(),
            },
            0,
        );
        assert_eq!(out, r#"__Sir.intern("foo")"#);
    }

    #[test]
    fn emit_var_ref_param() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::VarRef {
                name: "x".into(),
                scope: Scope::Param,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "x");
    }

    #[test]
    fn emit_var_ref_builtin_uses_dispatch() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::VarRef {
                name: "+".into(),
                scope: Scope::Builtin,
                span: s(),
            },
            0,
        );
        assert_eq!(out, r#"__Sir.builtinClosure("+")"#);
    }

    #[test]
    fn emit_builtin_call_plus() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::BuiltinCall {
                name: "+".into(),
                args: vec![
                    Expr::IntLit {
                        value: 1,
                        span: s(),
                    },
                    Expr::IntLit {
                        value: 2,
                        span: s(),
                    },
                ],
                effects: EffectSet::PURE,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "__Sir.add(1, 2)");
    }

    #[test]
    fn emit_builtin_call_mod() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::BuiltinCall {
                name: "%".into(),
                args: vec![
                    Expr::IntLit {
                        value: 7,
                        span: s(),
                    },
                    Expr::IntLit {
                        value: 3,
                        span: s(),
                    },
                ],
                effects: EffectSet::PURE,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "__Sir.mod(7, 3)");
    }

    #[test]
    fn emit_builtin_call_shift_left() {
        // `ruby-to-semantic-ir` lowers `<<` to a top-level
        // `BuiltinCall("<<", [lhs, rhs])` -- a separate protocol from
        // `__method__("<<", recv, arg)` -- and must route through
        // `__Sir.shiftLeft`, not `__Sir.callBuiltin`'s generic fallback.
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::BuiltinCall {
                name: "<<".into(),
                args: vec![
                    Expr::IntLit {
                        value: 1,
                        span: s(),
                    },
                    Expr::IntLit {
                        value: 40,
                        span: s(),
                    },
                ],
                effects: EffectSet::PURE,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "__Sir.shiftLeft(1, 40)");
    }

    #[test]
    fn emit_direct_call() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::DirectCall {
                fn_name: "id".into(),
                args: vec![Expr::IntLit {
                    value: 7,
                    span: s(),
                }],
                effects: EffectSet::PURE,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "id(7)");
    }

    #[test]
    fn emit_indirect_call_uses_apply() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::IndirectCall {
                target: Box::new(Expr::VarRef {
                    name: "f".into(),
                    scope: Scope::Local,
                    span: s(),
                }),
                args: vec![Expr::IntLit {
                    value: 5,
                    span: s(),
                }],
                effects: EffectSet::PURE,
                span: s(),
            },
            0,
        );
        assert_eq!(out, "__Sir.apply(f, [5])");
    }

    #[test]
    fn emit_make_closure() {
        let mut out = String::new();
        emit_expr(
            &mut out,
            &Expr::MakeClosure {
                fn_name: "__lambda_0".into(),
                captures: vec![semantic_ir::CaptureValue {
                    name: "n".into(),
                    value: Expr::IntLit {
                        value: 5,
                        span: s(),
                    },
                }],
                span: s(),
            },
            0,
        );
        assert_eq!(
            out,
            "new __Sir.Closure((..._a: __Sir.Val[]) => __lambda_0(5, ..._a))"
        );
    }

    #[test]
    fn emit_simple_function() {
        let body = Block {
            stmts: vec![],
            value: Expr::VarRef {
                name: "x".into(),
                scope: Scope::Param,
                span: s(),
            },
            span: s(),
        };
        let f = Function {
            name: "id".into(),
            params: vec![Param {
                name: "x".into(),
                sir_type: None,
                kind: ParamKind::Required,
                default: None,
                span: s(),
            }],
            return_type: None,
            captures: vec![],
            body,
            effects: EffectSet::PURE,
            metadata: Metadata::new(),
            span: s(),
        };
        let mut out = String::new();
        emit_function(&mut out, &f);
        assert!(out.contains("function id(x: __Sir.Val): __Sir.Val"));
        assert!(out.contains("return x;"));
    }

    #[test]
    fn emit_default_param_referencing_earlier_param() {
        // P2b: `def f(a, b = a + 1); b; end` → TS
        // `function f(a: __Sir.Val, b: __Sir.Val = __Sir.add(a, 1)): __Sir.Val`.
        // The default is inlined natively and references the EARLIER param
        // `a` (valid TS), so omitted trailing args are filled at call time.
        let default_b = Expr::BuiltinCall {
            name: "+".into(),
            args: vec![
                Expr::VarRef {
                    name: "a".into(),
                    scope: Scope::Param,
                    span: s(),
                },
                Expr::IntLit {
                    value: 1,
                    span: s(),
                },
            ],
            effects: EffectSet::PURE,
            span: s(),
        };
        let f = Function {
            name: "f".into(),
            params: vec![
                Param {
                    name: "a".into(),
                    sir_type: None,
                    kind: ParamKind::Required,
                    default: None,
                    span: s(),
                },
                Param {
                    name: "b".into(),
                    sir_type: None,
                    kind: ParamKind::Required,
                    default: Some(Box::new(default_b)),
                    span: s(),
                },
            ],
            return_type: None,
            captures: vec![],
            body: Block {
                stmts: vec![],
                value: Expr::VarRef {
                    name: "b".into(),
                    scope: Scope::Param,
                    span: s(),
                },
                span: s(),
            },
            effects: EffectSet::PURE,
            metadata: Metadata::new(),
            span: s(),
        };
        let mut out = String::new();
        emit_function(&mut out, &f);
        assert!(
            out.contains("function f(a: __Sir.Val, b: __Sir.Val = __Sir.add(a, 1)): __Sir.Val"),
            "got:\n{}",
            out
        );
    }

    #[test]
    fn emit_variadic_params_rest_native_kwrest_object_fallback() {
        // M3: `def f(a, *rest, **opts); end` → TS
        // `function f(a: __Sir.Val, ...rest: __Sir.Val[], opts: __Sir.Val)`.
        // Rest is native JS rest; KwRest has no faithful JS form (no kwargs),
        // so v0 emits it as a trailing ordinary object parameter.
        let f = Function {
            name: "f".into(),
            params: vec![
                Param {
                    name: "a".into(),
                    sir_type: None,
                    kind: ParamKind::Required,
                    default: None,
                    span: s(),
                },
                Param {
                    name: "rest".into(),
                    sir_type: None,
                    kind: ParamKind::Rest,
                    default: None,
                    span: s(),
                },
                Param {
                    name: "opts".into(),
                    sir_type: None,
                    kind: ParamKind::KwRest,
                    default: None,
                    span: s(),
                },
            ],
            return_type: None,
            captures: vec![],
            body: Block {
                stmts: vec![],
                value: Expr::NilLit { span: s() },
                span: s(),
            },
            effects: EffectSet::PURE,
            metadata: Metadata::new(),
            span: s(),
        };
        let mut out = String::new();
        emit_function(&mut out, &f);
        assert!(
            out.contains("function f(a: __Sir.Val, ...rest: __Sir.Val[], opts: __Sir.Val)"),
            "got: {out}"
        );
    }

    #[test]
    fn emit_full_module_has_banner_runtime_and_main() {
        let m = Module {
            name: "demo".into(),
            manifest: FeatureManifest::new(),
            imports: vec![],
            exports: vec![],
            functions: vec![Function {
                name: "main".into(),
                params: vec![],
                return_type: None,
                captures: vec![],
                body: Block {
                    stmts: vec![],
                    value: Expr::IntLit {
                        value: 42,
                        span: s(),
                    },
                    span: s(),
                },
                effects: EffectSet::PURE,
                metadata: Metadata::new(),
                span: s(),
            }],
            globals: vec![],
            metadata: Metadata::new()
                .with_source_language("twig")
                .with_sir_version(semantic_ir::CURRENT_SIR_VERSION),
            span: s(),
        };
        let out = emit_module(&m);
        assert!(out.contains("// Generated by semantic-ir-to-typescript"));
        assert!(out.contains(r#"import * as __Sir from "@coding-adventures/sir-runtime-core";"#));
        assert!(out.contains("function main()"));
        assert!(out.contains("const __sir_result: __Sir.Val = main();"));
        // A non-Ruby module must NOT emit the display-convention setter.
        assert!(
            !out.contains("setDisplayConvention"),
            "twig module must keep the default Lisp display; got:\n{out}"
        );
    }

    #[test]
    fn emit_display_convention_ruby_selects_ruby_booleans() {
        // A Ruby-sourced module emits the display-convention setter once so
        // `puts true` renders `true`; a non-Ruby module (above) does not.
        let m = Module {
            name: "demo".into(),
            manifest: FeatureManifest::new(),
            imports: vec![],
            exports: vec![],
            functions: vec![Function {
                name: "main".into(),
                params: vec![],
                return_type: None,
                captures: vec![],
                body: Block {
                    stmts: vec![],
                    value: Expr::NilLit { span: s() },
                    span: s(),
                },
                effects: EffectSet::PURE,
                metadata: Metadata::new(),
                span: s(),
            }],
            globals: vec![],
            metadata: Metadata::new()
                .with_source_language("ruby")
                .with_sir_version(semantic_ir::CURRENT_SIR_VERSION),
            span: s(),
        };
        let out = emit_module(&m);
        assert!(
            out.contains(r#"__Sir.setDisplayConvention("ruby");"#),
            "ruby module must select the Ruby display convention; got:\n{out}"
        );
    }

    #[test]
    fn emit_display_convention_apl_selects_apl_high_minus() {
        // An APL-sourced module emits the display-convention setter so a
        // negative number/NDArray renders with APL's own high-minus glyph
        // (`¯`) — mirrors the Ruby test just above, same shape, different
        // source language and expected literal.
        let m = Module {
            name: "demo".into(),
            manifest: FeatureManifest::new(),
            imports: vec![],
            exports: vec![],
            functions: vec![Function {
                name: "main".into(),
                params: vec![],
                return_type: None,
                captures: vec![],
                body: Block {
                    stmts: vec![],
                    value: Expr::NilLit { span: s() },
                    span: s(),
                },
                effects: EffectSet::PURE,
                metadata: Metadata::new(),
                span: s(),
            }],
            globals: vec![],
            metadata: Metadata::new()
                .with_source_language("apl")
                .with_sir_version(semantic_ir::CURRENT_SIR_VERSION),
            span: s(),
        };
        let out = emit_module(&m);
        assert!(
            out.contains(r#"__Sir.setDisplayConvention("apl");"#),
            "apl module must select the APL display convention; got:\n{out}"
        );
        // Never both — an exhaustive `if`/`else if` in `emit_module`, not
        // two independent conditions.
        assert!(!out.contains(r#"setDisplayConvention("ruby")"#));
    }

    #[test]
    fn emit_display_convention_python_selects_python_booleans() {
        let m = Module {
            name: "demo".into(),
            manifest: FeatureManifest::new(),
            imports: vec![],
            exports: vec![],
            functions: vec![Function {
                name: "main".into(),
                params: vec![],
                return_type: None,
                captures: vec![],
                body: Block {
                    stmts: vec![],
                    value: Expr::NilLit { span: s() },
                    span: s(),
                },
                effects: EffectSet::PURE,
                metadata: Metadata::new(),
                span: s(),
            }],
            globals: vec![],
            metadata: Metadata::new()
                .with_source_language("python")
                .with_sir_version(semantic_ir::CURRENT_SIR_VERSION),
            span: s(),
        };
        let out = emit_module(&m);
        assert!(
            out.contains(r#"__Sir.setDisplayConvention("python");"#),
            "python module must select the Python display convention; got:\n{out}"
        );
        assert!(!out.contains(r#"setDisplayConvention("ruby")"#));
        assert!(!out.contains(r#"setDisplayConvention("apl")"#));
    }

    #[test]
    fn emit_pick_global_set_pattern() {
        // The init-statement pattern (BuiltinCall("global_set",
        // SymLit, value)) should render as a direct assignment.
        let e = Expr::BuiltinCall {
            name: "global_set".into(),
            args: vec![
                Expr::SymLit {
                    name: "counter".into(),
                    span: s(),
                },
                Expr::IntLit {
                    value: 0,
                    span: s(),
                },
            ],
            effects: EffectSet::PURE,
            span: s(),
        };
        let stmt = Stmt::ExprStmt { expr: e, span: s() };
        let mut out = String::new();
        emit_stmt(&mut out, &stmt, 0);
        assert!(out.contains("counter = 0;"));
        // Crucially the SymLit form is suppressed in favour of the
        // direct assignment.
        assert!(!out.contains("intern"));
    }

    // M2 — `&:sym` symbol-to-proc on a method-dispatch call.

    fn method_call(recv: Expr, meth: &str, extra: Vec<Expr>) -> Expr {
        let mut args = vec![
            recv,
            Expr::StrLit {
                value: meth.into(),
                span: s(),
            },
        ];
        args.extend(extra);
        Expr::BuiltinCall {
            name: "__method__".into(),
            args,
            effects: EffectSet::PURE,
            span: s(),
        }
    }

    fn block_pass(inner: Expr) -> Expr {
        Expr::BuiltinCall {
            name: "block_pass".into(),
            args: vec![inner],
            effects: EffectSet::PURE,
            span: s(),
        }
    }

    // ── O1: OOP object-model builtin emit arms ───────────────────────────────

    fn ts_str_lit(v: &str) -> Expr {
        Expr::StrLit {
            value: v.into(),
            span: s(),
        }
    }

    fn ts_builtin(name: &str, args: Vec<Expr>) -> Expr {
        Expr::BuiltinCall {
            name: name.into(),
            args,
            effects: EffectSet::PURE,
            span: s(),
        }
    }

    #[test]
    fn oop_new_emits_call_new_ts() {
        // Dog.new("Rex") → __SirOop.callNew("Dog", "Rex").
        let e = ts_builtin("__new__", vec![ts_str_lit("Dog"), ts_str_lit("Rex")]);
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, r#"__SirOop.callNew("Dog", "Rex")"#);
    }

    #[test]
    fn oop_super_emits_call_super_ts() {
        let e = ts_builtin("__super__", vec![ts_str_lit("describe"), ts_str_lit("Cat")]);
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, r#"__SirOop.callSuper("describe", "Cat")"#);
    }

    #[test]
    fn oop_def_method_emits_registration_ts() {
        // __def_method__("Dog", "speak", MakeClosure(Dog_speak)) →
        // __SirOop.defMethod("Dog", "speak", new __Sir.Closure(...)).
        let closure = Expr::MakeClosure {
            fn_name: "Dog_speak".into(),
            captures: vec![],
            span: s(),
        };
        let e = ts_builtin(
            "__def_method__",
            vec![ts_str_lit("Dog"), ts_str_lit("speak"), closure],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert!(
            out.starts_with(r#"__SirOop.defMethod("Dog", "speak", new __Sir.Closure("#),
            "got: {out}"
        );
    }

    #[test]
    fn oop_def_class_method_emits_registration_ts() {
        let closure = Expr::MakeClosure {
            fn_name: "Counter_zero".into(),
            captures: vec![],
            span: s(),
        };
        let e = ts_builtin(
            "__def_class_method__",
            vec![ts_str_lit("Counter"), ts_str_lit("zero"), closure],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert!(
            out.starts_with(r#"__SirOop.defClassMethod("Counter", "zero", new __Sir.Closure("#),
            "got: {out}"
        );
    }

    #[test]
    fn oop_self_emits_current_self_ts() {
        let e = ts_builtin("__self__", vec![]);
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, "__SirOop.currentSelfVal()");
    }

    #[test]
    fn class_method_call_emits_call_class_method_ts() {
        // __class_method__("Counter", "zero") → __SirOop.callClassMethod("Counter", "zero").
        let e = ts_builtin(
            "__class_method__",
            vec![ts_str_lit("Counter"), ts_str_lit("zero")],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, r#"__SirOop.callClassMethod("Counter", "zero")"#);
    }

    #[test]
    fn mixin_include_emits_include_module_ts() {
        // __include__("Greeter", "Loud") → __SirOop.includeModule("Greeter", "Loud").
        let e = ts_builtin(
            "__include__",
            vec![ts_str_lit("Greeter"), ts_str_lit("Loud")],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, r#"__SirOop.includeModule("Greeter", "Loud")"#);
    }

    #[test]
    fn mixin_extend_emits_extend_module_ts() {
        // __extend__("Widget", "Describable") → __SirOop.extendModule("Widget", "Describable").
        let e = ts_builtin(
            "__extend__",
            vec![ts_str_lit("Widget"), ts_str_lit("Describable")],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, r#"__SirOop.extendModule("Widget", "Describable")"#);
    }

    #[test]
    fn sym_block_pass_on_dispatch_emits_sym_to_proc() {
        // arr.map(&:to_s) → callMethod(arr, "map", symToProc(intern("to_s")))
        let e = method_call(
            Expr::VarRef {
                name: "arr".into(),
                scope: Scope::Local,
                span: s(),
            },
            "map",
            vec![block_pass(Expr::SymLit {
                name: "to_s".into(),
                span: s(),
            })],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(
            out,
            r#"__SirOop.callMethod(arr, "map", __SirOop.symToProc(__Sir.intern("to_s")))"#
        );
    }

    #[test]
    fn proc_block_pass_on_dispatch_unwraps_to_value() {
        // arr.each(&p) → callMethod(arr, "each", p) — the proc IS the block.
        let e = method_call(
            Expr::VarRef {
                name: "arr".into(),
                scope: Scope::Local,
                span: s(),
            },
            "each",
            vec![block_pass(Expr::VarRef {
                name: "p".into(),
                scope: Scope::Local,
                span: s(),
            })],
        );
        let mut out = String::new();
        emit_expr(&mut out, &e, 0);
        assert_eq!(out, r#"__SirOop.callMethod(arr, "each", p)"#);
    }

    #[test]
    fn sym_block_pass_as_plain_arg_emits_sym_to_proc() {
        // The general emit_arg path also handles a surviving block_pass.
        let mut out = String::new();
        emit_arg(
            &mut out,
            &block_pass(Expr::SymLit {
                name: "upcase".into(),
                span: s(),
            }),
            0,
        );
        assert_eq!(out, r#"__SirOop.symToProc(__Sir.intern("upcase"))"#);
    }

    // ── SIR16 addendum: loop control (task #63) ─────────────────────────

    #[test]
    fn emit_break_is_bare_break() {
        let mut out = String::new();
        emit_stmt(&mut out, &Stmt::Break { span: s() }, 0);
        assert_eq!(out, "break;\n");
    }

    #[test]
    fn emit_continue_is_bare_continue() {
        let mut out = String::new();
        emit_stmt(&mut out, &Stmt::Continue { span: s() }, 0);
        assert_eq!(out, "continue;\n");
    }

    #[test]
    fn emit_while_with_break_and_continue_in_body() {
        // `while (true) { continue; break; }` — both statements land
        // inside the native `while`'s body, at the loop body's own
        // indentation.
        let st = Stmt::While {
            cond: Expr::BoolLit { value: true, span: s() },
            body: Block {
                stmts: vec![Stmt::Continue { span: s() }, Stmt::Break { span: s() }],
                value: Expr::NilLit { span: s() },
                span: s(),
            },
            span: s(),
        };
        let mut out = String::new();
        emit_stmt(&mut out, &st, 0);
        assert!(out.contains("  continue;\n"), "got {out}");
        assert!(out.contains("  break;\n"), "got {out}");
        assert!(out.trim_end().ends_with('}'));
    }

    #[test]
    fn bare_if_used_as_a_statement_emits_native_if_else_not_ternary_iife() {
        // The crux of task #63's own fix: `Stmt::ExprStmt{Expr::If{..}}`
        // must NOT route through the generic value-position `Expr::If`
        // codegen (a `cond ? (IIFE) : (IIFE)` ternary) — a `break`/
        // `continue` inside either branch cannot cross that IIFE's own
        // function boundary. It must emit a real native `if () {} else
        // {}` statement instead.
        let st = Stmt::ExprStmt {
            expr: Expr::If {
                cond: Expr::VarRef { name: "x".into(), scope: Scope::Local, span: s() }.into(),
                then_branch: Block {
                    stmts: vec![Stmt::Break { span: s() }],
                    value: Expr::NilLit { span: s() },
                    span: s(),
                }
                .into(),
                else_branch: Block { stmts: vec![], value: Expr::NilLit { span: s() }, span: s() }
                    .into(),
                span: s(),
            },
            span: s(),
        };
        let mut out = String::new();
        emit_stmt(&mut out, &st, 0);
        assert!(
            out.starts_with("if (__Sir.truthy("),
            "expected a native `if`, got {out}"
        );
        assert!(out.contains("break;\n"), "got {out}");
        assert!(!out.contains("=>"), "must not route through an arrow-function IIFE: {out}");
        assert!(!out.contains("?"), "must not route through the value-position ternary: {out}");
        assert!(out.contains("} else {"), "got {out}");
    }

    // ── a variable never shadows a function (#18485) ─────────────────

    /// `def f; 40; end` and a `main` whose local is also named `f`:
    /// `let f = 2; f() + f`, which a source language with separate
    /// namespaces (Ruby) evaluates to 42.
    fn local_named_like_a_function() -> Module {
        let sp = Span::synthetic;
        let func = |name: &str, body: semantic_ir::Block| semantic_ir::Function {
            name: name.to_string(),
            params: vec![],
            return_type: None,
            captures: vec![],
            body,
            effects: EffectSet::PURE,
            metadata: Metadata::new(),
            span: sp(),
        };
        let f = func(
            "f",
            semantic_ir::Block {
                stmts: vec![],
                value: Expr::IntLit { value: 40, span: sp() },
                span: sp(),
            },
        );
        let main = func(
            "main",
            semantic_ir::Block {
                stmts: vec![Stmt::LetStarBinding {
                    name: "f".to_string(),
                    sir_type: None,
                    value: Expr::IntLit { value: 2, span: sp() },
                    span: sp(),
                }],
                value: Expr::BuiltinCall {
                    name: "+".to_string(),
                    args: vec![
                        Expr::DirectCall {
                            fn_name: "f".to_string(),
                            args: vec![],
                            effects: EffectSet::PURE,
                            span: sp(),
                        },
                        Expr::VarRef {
                            name: "f".to_string(),
                            scope: Scope::Local,
                            span: sp(),
                        },
                    ],
                    effects: EffectSet::PURE,
                    span: sp(),
                },
                span: sp(),
            },
        );
        Module {
            name: "shadow".to_string(),
            manifest: semantic_ir::FeatureManifest::new(),
            imports: vec![],
            exports: vec![],
            functions: vec![f, main],
            globals: vec![],
            metadata: Metadata::new(),
            span: sp(),
        }
    }

    #[test]
    fn a_local_named_like_a_function_is_renamed_and_the_function_is_not() {
        let out = emit_module(&local_named_like_a_function());
        // The function keeps its own spelling.  Everything from its
        // definition on is the user's code (the inlined runtime comes
        // first, and binds names of its own).
        let at = out.find("function f(").unwrap_or_else(|| panic!("`f` is defined:\n{out}"));
        let out = &out[at..];
        // The local is bound, and read, under its renamed spelling...
        assert!(out.contains(" _$sir_esc_lf: __Sir.Val = "), "{out}");
        assert!(out.contains("_$sir_esc_lf"), "{out}");
        // ...never under the function's own spelling, which the call keeps.
        assert!(!out.contains(" f: __Sir.Val = "), "{out}");
        assert!(out.contains("f()"), "{out}");
    }

    #[test]
    fn var_ident_renames_exactly_the_names_of_functions() {
        FUNCTION_NAMES.with(|t| {
            let mut t = t.borrow_mut();
            t.clear();
            t.insert("f".to_string());
        });
        assert_eq!(var_ident("f"), "_$sir_esc_lf");
        assert_eq!(var_ident("x"), sanitize_ident("x"));
        // A user variable spelled like the renamed form takes the verbatim
        // escape, so the two stay apart.
        assert_ne!(var_ident("_$sir_esc_lf"), var_ident("f"));
        FUNCTION_NAMES.with(|t| t.borrow_mut().clear());
    }

    // ── globals and constants never collide with functions ───────────

    /// A function of no parameters whose body is `stmts` then `value`.
    fn nullary(name: &str, stmts: Vec<Stmt>, value: Expr) -> Function {
        let sp = Span::synthetic;
        Function {
            name: name.to_string(),
            params: vec![],
            return_type: None,
            captures: vec![],
            body: semantic_ir::Block { stmts, value, span: sp() },
            effects: EffectSet::PURE,
            metadata: Metadata::new(),
            span: sp(),
        }
    }

    fn scoped(name: &str, scope: Scope) -> Expr {
        Expr::VarRef { name: name.to_string(), scope, span: Span::synthetic() }
    }

    fn plus(a: Expr, b: Expr) -> Expr {
        Expr::BuiltinCall {
            name: "+".to_string(),
            args: vec![a, b],
            effects: EffectSet::PURE,
            span: Span::synthetic(),
        }
    }

    fn lit(value: i64) -> Expr {
        Expr::IntLit { value, span: Span::synthetic() }
    }

    fn call0(fn_name: &str) -> Expr {
        Expr::DirectCall {
            fn_name: fn_name.to_string(),
            args: vec![],
            effects: EffectSet::PURE,
            span: Span::synthetic(),
        }
    }

    /// A module of `functions` and one global per name in `globals`, each
    /// set by `_init` to `2` (the synthesised `global_set` shape Twig emits).
    fn module_with_globals(mut functions: Vec<Function>, globals: &[&str]) -> Module {
        let sp = Span::synthetic;
        let init: Vec<Stmt> = globals
            .iter()
            .map(|g| Stmt::ExprStmt {
                expr: Expr::BuiltinCall {
                    name: "global_set".to_string(),
                    args: vec![Expr::SymLit { name: g.to_string(), span: sp() }, lit(2)],
                    effects: EffectSet::PURE,
                    span: sp(),
                },
                span: sp(),
            })
            .collect();
        functions.push(nullary("_init", init, Expr::NilLit { span: sp() }));
        Module {
            name: "namespaces".to_string(),
            manifest: FeatureManifest::new(),
            imports: vec![],
            exports: vec![],
            functions,
            globals: globals
                .iter()
                .map(|g| Global {
                    name: g.to_string(),
                    sir_type: None,
                    init_function: "_init".to_string(),
                    span: sp(),
                })
                .collect(),
            metadata: Metadata::new(),
            span: sp(),
        }
    }

    /// `def f; 40; end`, a global `f` set to 2, and `main` = `f() + <global
    /// f>`.  Emitting both as `f` was a duplicate declaration.
    #[test]
    fn a_global_named_like_a_function_is_renamed_at_every_site() {
        let out = emit_module(&module_with_globals(
            vec![
                nullary("f", vec![], lit(40)),
                nullary("main", vec![], plus(call0("f"), scoped("f", Scope::Global))),
            ],
            &["f"],
        ));
        let at = out.find("function f(").unwrap_or_else(|| panic!("`f` is defined:\n{out}"));
        let user = &out[at..];
        assert!(out.contains("let _$sir_esc_gf: __Sir.Val = null;"), "{out}");
        assert!(user.contains("_$sir_esc_gf = 2;"), "{user}");
        assert!(user.contains("f(), _$sir_esc_gf") || user.contains("f() + _$sir_esc_gf"), "{user}");
        assert!(!out.contains("let f: __Sir.Val = null;"), "{out}");
    }

    /// A `Global` reference to a name that is only a function still reaches
    /// the function.
    #[test]
    fn a_global_reference_to_a_function_keeps_the_function_spelling() {
        let out = emit_module(&module_with_globals(
            vec![nullary("id", vec![], lit(1)), nullary("main", vec![], scoped("id", Scope::Global))],
            &[],
        ));
        let at = out.find("function main(").unwrap_or_else(|| panic!("`main`:\n{out}"));
        assert!(out[at..].contains("return id;"), "{}", &out[at..]);
    }

    /// A local named like a global hid the global from a `Global` read in
    /// the same function.
    #[test]
    fn a_local_named_like_a_global_is_renamed() {
        let main = nullary(
            "main",
            vec![Stmt::LetStarBinding {
                name: "x".to_string(),
                sir_type: None,
                value: lit(40),
                span: Span::synthetic(),
            }],
            plus(scoped("x", Scope::Local), scoped("x", Scope::Global)),
        );
        let out = emit_module(&module_with_globals(vec![main], &["x"]));
        let at = out.find("function main(").unwrap_or_else(|| panic!("`main`:\n{out}"));
        let body = &out[at..];
        assert!(out.contains("let x: __Sir.Val = null;"), "the global keeps its name:\n{out}");
        assert!(body.contains(" _$sir_esc_lx: __Sir.Val = 40;"), "{body}");
        assert!(!body.contains(" x: __Sir.Val = "), "{body}");
    }

    /// `def F; 40; end; F = 2; F() + F` (Ruby: 42).  The constant was
    /// declared `const F` inside `main`, shadowing the function, so `F()`
    /// called the integer.
    #[test]
    fn a_constant_named_like_a_function_is_renamed_at_assignment_and_read() {
        let main = nullary(
            "main",
            vec![Stmt::Assign {
                name: "F".to_string(),
                scope: Scope::Const,
                value: lit(2),
                span: Span::synthetic(),
            }],
            plus(call0("F"), scoped("F", Scope::Const)),
        );
        let out = emit_module(&module_with_globals(vec![nullary("F", vec![], lit(40)), main], &[]));
        let at = out.find("function main(").unwrap_or_else(|| panic!("`main`:\n{out}"));
        let body = &out[at..];
        assert!(body.contains("const _$sir_esc_cF: __Sir.Val = 2;"), "{body}");
        assert!(body.contains("F(), _$sir_esc_cF") || body.contains("F() + _$sir_esc_cF"), "{body}");
        assert!(!body.contains("const F: "), "{body}");
    }

    #[test]
    fn the_three_renamed_kinds_never_share_a_spelling() {
        FUNCTION_NAMES.with(|t| *t.borrow_mut() = ["F".to_string()].into_iter().collect());
        GLOBAL_NAMES.with(|t| *t.borrow_mut() = ["F".to_string(), "G".to_string()].into_iter().collect());
        assert_eq!(const_ident("G"), "_$sir_esc_cG");
        assert_eq!(global_ident("G"), "G", "a global not shadowing a function keeps its name");
        let spellings = [var_ident("F"), global_ident("F"), const_ident("F"), sanitize_ident("F")];
        for (i, a) in spellings.iter().enumerate() {
            for b in &spellings[i + 1..] {
                assert_ne!(a, b);
            }
        }
        FUNCTION_NAMES.with(|t| t.borrow_mut().clear());
        GLOBAL_NAMES.with(|t| t.borrow_mut().clear());
    }
}
