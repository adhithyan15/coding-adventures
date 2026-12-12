//! Flow-sensitive type narrowing for `if`-guards (TW05-C).
//!
//! ## What is narrowing?
//!
//! When the Twig checker encounters `(if guard then else)`, the guard tells us
//! something about the *values* of variables at each branch.  If the guard is
//! `(< x 128)`, then:
//!
//! - In the **true** branch we know `x < 128`.
//! - In the **false** branch of that exact comparison we know `x >= 128`.
//!
//! "Narrowing" means we update `x`'s kind in the scope to reflect this
//! additional knowledge.  If `x` is already `Int` or `RefinedInt(p)`, we can
//! narrow it to `RefinedInt(new_pred)` inside the branch, allowing the
//! refinement checker to prove call-site obligations it couldn't prove without
//! the guard.
//!
//! ## Example
//!
//! ```scheme
//! (define (ascii-info x : (Int 0 128)) ...)    ;; x ∈ [0, 128)
//! (define (process n)
//!   (if (< n 128)
//!     (ascii-info n)   ;; ← we know n < 128 here; narrowed to RefinedInt(Range{lo:None, hi:Some(128)})
//!     0))              ;; ← we know n >= 128 here
//! ```
//!
//! Without narrowing, `n` is `Any` (no annotation on the param), and the
//! call `(ascii-info n)` is `Unknown` → strict-mode error.  With narrowing,
//! the checker sees `n: RefinedInt(n < 128)` in the true branch, intersects
//! it with the annotation `[0, 128)`, and proves the call safe.
//!
//! ## Scope of TW05-C
//!
//! This module handles **AST-level** narrowing:
//! - Simple comparison guards: `(<`, `<=`, `>`, `>=`, `=`) where one side is a
//!   `VarRef` and the other is an `IntLit`.
//! - Logical combinations: `(and c1 c2 …)` merges true facts; `(not c)`
//!   swaps independently derived true and false facts.
//! - Everything else: **conservative — no narrowing**.
//!
//! CFG-based loop invariants, inter-procedural narrowing (`(byte? x)` user
//! predicates), and `let`/`let*` binding refinements are deferred to TW05-D.

use lang_refined_types::Predicate;
use twig_parser::{Apply, Expr};

use crate::kinds::TwigKind;

// ---------------------------------------------------------------------------
// extract_narrowing_facts
// ---------------------------------------------------------------------------

/// Analyse a guard expression and return `(variable_name, narrowing_predicate)`
/// pairs for variables that can be narrowed in the *true* branch.
///
/// ## Handled forms
///
/// | Guard expression | Narrowing fact emitted |
/// |-----------------|------------------------|
/// | `(< x k)`      | `x: Range { lo: None, hi: Some(k), inclusive_hi: false }` |
/// | `(<= x k)`     | `x: Range { lo: None, hi: Some(k), inclusive_hi: true }` |
/// | `(> x k)`      | `x: Range { lo: Some(k+1), hi: None, inclusive_hi: false }` |
/// | `(>= x k)`     | `x: Range { lo: Some(k), hi: None, inclusive_hi: false }` |
/// | `(= x k)`      | `x: Range { lo: Some(k), hi: Some(k), inclusive_hi: true }` |
/// | `(and c1 c2 …)` | Merge all child true facts; false facts are empty |
/// | `(not c)`      | Swap independently derived true and false facts |
/// | anything else  | Empty `Vec` (conservative) |
///
/// ## Symmetry
///
/// We only handle `(op VarRef IntLit)`.  `(op IntLit VarRef)` is left to the
/// TW05-D follow-up.  All comparisons are strict-left: `(< x k)` narrows `x`.
///
/// Comparisons and `not` are trusted only when they still resolve to builtins.
/// Facts are branch-specific; necessary true facts are never negated to
/// manufacture false facts. Unsupported or effectful children make a compound
/// guard opaque to this analysis.
pub fn extract_narrowing_facts(guard: &Expr) -> Vec<(String, Predicate)> {
    extract_narrowing_facts_where(guard, &|_| true)
}

/// Extract independently justified facts for the false branch of a guard.
pub fn extract_false_branch_facts(guard: &Expr) -> Vec<(String, Predicate)> {
    extract_false_branch_facts_where(guard, &|_| true)
}

/// [`extract_narrowing_facts`], trusting a comparison or `not` only when
/// `is_builtin(op)` says the name still means the builtin (#18438).
///
/// `(< x 128)` says something about `x` only if `<` is the builtin.  After
/// `(define (< a b) #t)` — or inside `(lambda (<) …)` — the call runs some
/// other function, which may return true for `x = 500`; narrowing on it
/// would "prove" a refinement the program breaks.  Such a guard yields no
/// facts, like any other unrecognised call. Both true- and false-branch facts
/// are derived from the comparison's integer semantics; the true facts are
/// never negated to obtain false facts.
///
/// `and` is a special form, not a binding (the IR compiler lowers `(and …)`
/// inline whatever is defined), so it is always trusted.
pub fn extract_narrowing_facts_where(
    guard: &Expr,
    is_builtin: &dyn Fn(&str) -> bool,
) -> Vec<(String, Predicate)> {
    analyze_guard(guard, is_builtin).map_or_else(Vec::new, |(when_true, _)| when_true)
}

/// Return facts justified for the false branch, with builtin resolution
/// supplied by the type checker's actual scope.
pub fn extract_false_branch_facts_where(
    guard: &Expr,
    is_builtin: &dyn Fn(&str) -> bool,
) -> Vec<(String, Predicate)> {
    analyze_guard(guard, is_builtin).map_or_else(Vec::new, |(_, when_false)| when_false)
}

type Facts = Vec<(String, Predicate)>;
type BranchFacts = (Facts, Facts);

/// Analyze both outcomes only for the admitted pure guard fragment.
/// `None` marks an opaque/unsupported form and prevents extracting facts from
/// only one arm of a compound formula.
fn analyze_guard(
    guard: &Expr,
    is_builtin: &dyn Fn(&str) -> bool,
) -> Option<BranchFacts> {
    match guard {
        Expr::Apply(app) => analyze_apply(app, is_builtin),
        Expr::BoolLit(_) => Some((vec![], vec![])),
        _ => None,
    }
}

/// Dispatch an application only when its head and operands belong to the
/// admitted builtin integer fragment.
fn analyze_apply(
    app: &Apply,
    is_builtin: &dyn Fn(&str) -> bool,
) -> Option<BranchFacts> {
    // The function position must be a VarRef to a builtin comparison operator.
    let op_name = match app.fn_expr.as_ref() {
        Expr::VarRef(v) => v.name.as_str(),
        _ => return None,
    };

    match op_name {
        // A comparison or `not` that a definition or binding has shadowed is
        // an ordinary call: no facts (#18438).  `and` is syntax — never
        // shadowed.
        "<" | "<=" | ">" | ">=" | "=" | "not" if !is_builtin(op_name) => None,

        // ── Binary comparison operators ─────────────────────────────────────
        "<" | "<=" | ">" | ">=" | "=" => {
            if app.args.len() != 2 {
                return None;
            }
            Some((
                extract_comparison(op_name, &app.args[0], &app.args[1], true)?,
                extract_comparison(op_name, &app.args[0], &app.args[1], false)?,
            ))
        }

        // ── Logical conjunction: (and c1 c2 …) ─────────────────────────────
        "and" => {
            // Merge all children's facts.  When the same variable appears in
            // more than one child, combine their predicates with `Predicate::and`.
            let mut when_true = Vec::new();
            for child in &app.args {
                let (child_true, _) = analyze_guard(child, is_builtin)?;
                for (var, pred) in child_true {
                    merge_fact_into(&mut when_true, var, pred);
                }
            }
            Some((when_true, vec![]))
        }

        // ── Logical negation: (not c) ───────────────────────────────────────
        "not" => {
            if app.args.len() != 1 {
                return None;
            }
            let (when_true, when_false) = analyze_guard(&app.args[0], is_builtin)?;
            Some((when_false, when_true))
        }

        // ── Anything else: conservative ─────────────────────────────────────
        _ => None,
    }
}

/// Extract a narrowing fact from a binary comparison `(op lhs rhs)`.
///
/// Handles `(op VarRef IntLit)` only.  The predicate is expressed as a
/// `Range` over the variable — the variable's name is the key.
///
/// ## Derivation table
///
/// | op  | condition | Range produced |
/// |-----|-----------|----------------|
/// | `<`  | `x < k`   | `Range { lo: None, hi: Some(k), inclusive_hi: false }` |
/// | `<=` | `x <= k`  | `Range { lo: None, hi: Some(k), inclusive_hi: true }` |
/// | `>`  | `x > k`   | `Range { lo: Some(k+1), hi: None, … }` (equivalent to `x >= k+1`) |
/// | `>=` | `x >= k`  | `Range { lo: Some(k), hi: None, … }` |
/// | `=`  | `x = k`   | `Range { lo: Some(k), hi: Some(k), inclusive_hi: true }` (singleton) |
fn extract_comparison(
    op: &str,
    lhs: &Expr,
    rhs: &Expr,
    when_true: bool,
) -> Option<Vec<(String, Predicate)>> {
    // Only handle (op VarRef IntLit).
    let (var_name, k) = match (lhs, rhs) {
        (Expr::VarRef(v), Expr::IntLit(i)) => (v.name.clone(), i.value as i128),
        _ => return None,
    };

    let op = if when_true {
        op
    } else {
        match op {
            "<" => ">=",
            "<=" => ">",
            ">" => "<=",
            ">=" => "<",
            // This slice deliberately omits equality's complement.
            "=" => return Some(vec![]),
            _ => return None,
        }
    };

    let pred = match op {
        "<" => Predicate::Range {
            lo: None,
            hi: Some(k),
            inclusive_hi: false, // x < k  ⟺  x ∈ (-∞, k)
        },
        "<=" => Predicate::Range {
            lo: None,
            hi: Some(k),
            inclusive_hi: true, // x <= k  ⟺  x ∈ (-∞, k]
        },
        ">" => Predicate::Range {
            // x > k  ⟺  x >= k+1  ⟺  x ∈ [k+1, +∞)
            lo: Some(k + 1),
            hi: None,
            inclusive_hi: false,
        },
        ">=" => Predicate::Range {
            lo: Some(k),
            hi: None,
            inclusive_hi: false, // x >= k  ⟺  x ∈ [k, +∞)
        },
        "=" => Predicate::Range {
            lo: Some(k),
            hi: Some(k),
            inclusive_hi: true, // x = k  ⟺  x ∈ {k}
        },
        _ => return None,
    };

    Some(vec![(var_name, pred)])
}

/// Merge a `(var, pred)` fact into the accumulator.
///
/// If `var` already has a predicate in `acc`, combine the two with
/// `Predicate::and`.  Otherwise push a new entry.
fn merge_fact_into(acc: &mut Vec<(String, Predicate)>, var: String, pred: Predicate) {
    if let Some(existing) = acc.iter_mut().find(|(v, _)| *v == var) {
        // Intersect: both predicates must hold simultaneously.
        let combined = Predicate::and(vec![existing.1.clone(), pred]);
        existing.1 = combined;
    } else {
        acc.push((var, pred));
    }
}

// ---------------------------------------------------------------------------
// merge_kind_with_predicate
// ---------------------------------------------------------------------------

/// Narrow a variable's existing `TwigKind` by adding a refinement predicate
/// from a guard analysis.
///
/// ## Rules
///
/// | Base kind | Predicate | Result |
/// |-----------|-----------|--------|
/// | `Int` | `p` | `RefinedInt(p)` — guard constrains an unrefined int |
/// | `RefinedInt(existing)` | `p` | `RefinedInt(and([existing, p]))` — intersect |
/// | Any other kind | any | `base` unchanged (can't narrow `Bool`, `Str`, etc.) |
///
/// ## Rationale
///
/// When we enter the true branch of `(if (< x 128) …)`, `x`'s current kind
/// (which might be `Int` from an annotation, or `RefinedInt(p)` from an outer
/// guard) gets intersected with the new guard predicate.  If the base kind
/// isn't numeric, the guard is meaningless for type-narrowing (a `Bool` tested
/// by a numeric comparison is odd but not our concern here).
pub fn merge_kind_with_predicate(base: &TwigKind, pred: Predicate) -> TwigKind {
    match base {
        // Unrefined integer: the guard adds the first predicate.
        TwigKind::Int => TwigKind::RefinedInt(pred),

        // Already refined: intersect with the new guard predicate.
        TwigKind::RefinedInt(existing) => {
            TwigKind::RefinedInt(Predicate::and(vec![existing.clone(), pred]))
        }

        // Non-numeric kinds: don't touch.
        other => other.clone(),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::TwigRefinementBridge;
    use lang_refinement_protocol::compute_if_narrowing;
    use twig_parser::{IntLit, VarRef};

    // Helper: build a simple `(op varname literal)` Apply node for testing.
    // Note: Expr::Apply(Apply{…}) — the variant takes Apply directly (not boxed);
    // Apply.fn_expr is Box<Expr> though, so Box::new is needed there.
    fn make_cmp(op: &str, var: &str, k: i64) -> Expr {
        Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: op.to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![
                Expr::VarRef(VarRef {
                    name: var.to_owned(),
                    line: 1,
                    column: 1,
                }),
                Expr::IntLit(IntLit {
                    value: k,
                    line: 1,
                    column: 1,
                }),
            ],
            line: 1,
            column: 1,
        })
    }

    // Helper: wrap an Expr in `(not ...)`.
    fn make_not(inner: Expr) -> Expr {
        Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: "not".to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![inner],
            line: 1,
            column: 1,
        })
    }

    // Helper: wrap two Exprs in `(and a b)`.
    fn make_and(a: Expr, b: Expr) -> Expr {
        Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: "and".to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![a, b],
            line: 1,
            column: 1,
        })
    }

    fn make_or(a: Expr, b: Expr) -> Expr {
        Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: "or".to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![a, b],
            line: 1,
            column: 1,
        })
    }

    fn make_unknown_call(name: &str, var: &str) -> Expr {
        Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: name.to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![Expr::VarRef(VarRef {
                name: var.to_owned(),
                line: 1,
                column: 1,
            })],
            line: 1,
            column: 1,
        })
    }

    // These evaluators intentionally implement the source operators and the
    // Predicate data model directly; they do not call the production extractor.
    fn eval_guard(expr: &Expr, env: &[(&str, i64)]) -> bool {
        match expr {
            Expr::BoolLit(value) => value.value,
            Expr::Apply(app) => {
                let Expr::VarRef(head) = app.fn_expr.as_ref() else {
                    panic!("oracle only accepts named source operators")
                };
                match head.name.as_str() {
                    "not" => {
                        assert_eq!(app.args.len(), 1);
                        !eval_guard(&app.args[0], env)
                    }
                    "and" => app.args.iter().all(|child| eval_guard(child, env)),
                    "<" | "<=" | ">" | ">=" | "=" => {
                        assert_eq!(app.args.len(), 2);
                        let Expr::VarRef(var) = &app.args[0] else {
                            panic!("oracle expects a variable on the left")
                        };
                        let Expr::IntLit(bound) = &app.args[1] else {
                            panic!("oracle expects an integer literal on the right")
                        };
                        let value = env.iter().find(|(name, _)| *name == var.name)
                            .expect("oracle environment has every variable").1;
                        match head.name.as_str() {
                            "<" => value < bound.value,
                            "<=" => value <= bound.value,
                            ">" => value > bound.value,
                            ">=" => value >= bound.value,
                            "=" => value == bound.value,
                            _ => unreachable!(),
                        }
                    }
                    other => panic!("unexpected source operator in oracle: {other}"),
                }
            }
            other => panic!("unexpected guard expression in oracle: {other:?}"),
        }
    }

    fn predicate_holds(predicate: &Predicate, value: i64) -> bool {
        match predicate {
            Predicate::Range { lo, hi, inclusive_hi } => {
                lo.is_none_or(|bound| i128::from(value) >= bound)
                    && hi.is_none_or(|bound| {
                        if *inclusive_hi { i128::from(value) <= bound }
                        else { i128::from(value) < bound }
                    })
            }
            Predicate::And(parts) => parts.iter().all(|part| predicate_holds(part, value)),
            Predicate::Not(inner) => !predicate_holds(inner, value),
            other => panic!("unexpected predicate in branch-fact oracle: {other:?}"),
        }
    }

    fn assert_facts_hold_in_branch(guard: &Expr, env: &[(&str, i64)]) {
        let (true_facts, false_facts) = analyze_guard(guard, &|_| true).expect("admitted guard");
        for (branch, facts, wanted) in [
            ("true", true_facts, true),
            ("false", false_facts, false),
        ] {
            if eval_guard(guard, env) == wanted {
                for (var, predicate) in &facts {
                    let value = env.iter().find(|(name, _)| *name == var)
                        .expect("fact variable is in the oracle environment").1;
                    assert!(predicate_holds(predicate, value),
                        "{branch} fact for {var} fails at {env:?}: {predicate:?}");
                }
            }
        }

        // Check facts after the production generic protocol and Twig bridge
        // have assembled branch kinds. This catches a protocol regression
        // even when the Twig extractor itself is sound.
        let narrowed = compute_if_narrowing(&TwigRefinementBridge, guard, |name| {
            env.iter().any(|(candidate, _)| *candidate == name).then_some(TwigKind::Int)
        });
        for (branch, bindings, wanted) in [
            ("true", narrowed.true_branch, true),
            ("false", narrowed.false_branch, false),
        ] {
            if eval_guard(guard, env) == wanted {
                for (var, kind) in bindings {
                    let TwigKind::RefinedInt(predicate) = kind else {
                        panic!("branch fact for {var} did not produce a refinement: {kind:?}")
                    };
                    let value = env.iter().find(|(name, _)| *name == var)
                        .expect("fact variable is in the oracle environment").1;
                    assert!(predicate_holds(&predicate, value),
                        "protocol {branch} fact for {var} fails at {env:?}: {predicate:?}");
                }
            }
        }
    }

    #[test]
    fn shadowed_comparison_or_not_produces_no_facts() {
        // #18438: when `<` / `not` is a user definition, the guard is an
        // ordinary call and says nothing about `x`.
        let not_lt = |name: &str| name != "<";
        assert!(extract_narrowing_facts_where(&make_cmp("<", "x", 128), &not_lt).is_empty());
        assert!(
            extract_narrowing_facts_where(&make_not(make_cmp("<", "x", 128)), &not_lt).is_empty()
        );
        // An unknown/shadowed child makes the whole conjunction opaque: it
        // may have effects that change bindings before the other child runs.
        let facts = extract_narrowing_facts_where(
            &make_and(make_cmp("<", "x", 128), make_cmp(">=", "x", 0)),
            &not_lt,
        );
        assert!(facts.is_empty(), "{facts:?}");
        // A shadowed `not` hides the facts of its builtin child.
        let not_not = |name: &str| name != "not";
        assert!(
            extract_narrowing_facts_where(&make_not(make_cmp("<", "x", 128)), &not_not).is_empty()
        );
        assert_eq!(extract_narrowing_facts_where(&make_cmp("<", "x", 128), &not_not).len(), 1);
    }

    #[test]
    fn lt_produces_upper_bound() {
        // (< x 128) → x: Range { lo: None, hi: Some(128), inclusive_hi: false }
        let guard = make_cmp("<", "x", 128);
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1);
        let (var, pred) = &facts[0];
        assert_eq!(var, "x");
        assert_eq!(
            *pred,
            Predicate::Range {
                lo: None,
                hi: Some(128),
                inclusive_hi: false,
            }
        );
    }

    #[test]
    fn le_produces_inclusive_upper_bound() {
        // (<= x 127) → x: Range { lo: None, hi: Some(127), inclusive_hi: true }
        let guard = make_cmp("<=", "x", 127);
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1);
        assert_eq!(
            facts[0].1,
            Predicate::Range {
                lo: None,
                hi: Some(127),
                inclusive_hi: true,
            }
        );
    }

    #[test]
    fn gt_produces_lower_bound() {
        // (> x 0) → x >= 1 → Range { lo: Some(1), hi: None, … }
        let guard = make_cmp(">", "x", 0);
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1);
        assert_eq!(
            facts[0].1,
            Predicate::Range {
                lo: Some(1),
                hi: None,
                inclusive_hi: false,
            }
        );
    }

    #[test]
    fn ge_produces_exact_lower_bound() {
        // (>= x 5) → Range { lo: Some(5), hi: None, … }
        let guard = make_cmp(">=", "x", 5);
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1);
        assert_eq!(
            facts[0].1,
            Predicate::Range {
                lo: Some(5),
                hi: None,
                inclusive_hi: false,
            }
        );
    }

    #[test]
    fn eq_produces_singleton_range() {
        // (= x 42) → Range { lo: Some(42), hi: Some(42), inclusive_hi: true }
        let guard = make_cmp("=", "x", 42);
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1);
        assert_eq!(
            facts[0].1,
            Predicate::Range {
                lo: Some(42),
                hi: Some(42),
                inclusive_hi: true,
            }
        );
    }

    #[test]
    fn and_combines_two_facts() {
        // (and (>= x 0) (< x 128)) → x: And([lo>=0, hi<128])
        let guard = make_and(make_cmp(">=", "x", 0), make_cmp("<", "x", 128));
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1, "same var should be merged");
        let (var, pred) = &facts[0];
        assert_eq!(var, "x");
        // The predicate should be an And of the two Range predicates.
        assert!(
            matches!(pred, Predicate::And(_)),
            "expected And predicate, got {pred:?}"
        );
    }

    #[test]
    fn not_uses_independent_atomic_false_facts() {
        // (not (< x 128)) is true exactly when x >= 128.
        let guard = make_not(make_cmp("<", "x", 128));
        let facts = extract_narrowing_facts(&guard);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].1, Predicate::Range {
            lo: Some(128), hi: None, inclusive_hi: false,
        });
        assert_eq!(extract_false_branch_facts(&guard), vec![(
            "x".into(),
            Predicate::Range { lo: None, hi: Some(128), inclusive_hi: false },
        )]);
    }

    #[test]
    fn atomic_false_facts_are_derived_from_integer_comparison_semantics() {
        let cases = [
            ("<", Predicate::Range { lo: Some(128), hi: None, inclusive_hi: false }),
            ("<=", Predicate::Range { lo: Some(129), hi: None, inclusive_hi: false }),
            (">", Predicate::Range { lo: None, hi: Some(128), inclusive_hi: true }),
            (">=", Predicate::Range { lo: None, hi: Some(128), inclusive_hi: false }),
            ("=", Predicate::Range { lo: Some(0), hi: None, inclusive_hi: false }),
        ];
        for (op, expected) in cases {
            let facts = extract_false_branch_facts(&make_cmp(op, "x", 128));
            if op == "=" {
                assert!(facts.is_empty(), "equality complement is not admitted");
            } else {
                assert_eq!(facts, vec![("x".into(), expected)], "operator {op}");
            }
        }
    }

    #[test]
    fn false_compound_facts_are_empty_but_not_can_swap_exact_sides() {
        let compound = make_and(make_cmp("<", "x", 1), make_cmp("<", "y", 1));
        assert!(extract_false_branch_facts(&compound).is_empty());

        // `not(and(...))` false implies that both conjuncts were true.
        let negated = make_not(compound);
        let false_facts = extract_false_branch_facts(&negated);
        assert_eq!(false_facts.len(), 2);
        assert!(extract_narrowing_facts(&negated).is_empty());

        // Double negation restores the two true facts exactly.
        let twice = make_not(negated);
        assert_eq!(extract_narrowing_facts(&twice).len(), 2);
    }

    #[test]
    fn unknown_effectful_children_and_or_are_fact_barriers() {
        // If the second short-circuit operand is an opaque call, it could
        // change x after the comparison. Do not keep facts from only one arm.
        let effectful_and = make_and(
            make_cmp("<", "x", 128),
            make_unknown_call("mutate-and-return-bool", "x"),
        );
        assert!(extract_narrowing_facts(&effectful_and).is_empty());
        assert!(extract_false_branch_facts(&effectful_and).is_empty());

        // Disjunction is outside this admitted fragment; its alternatives
        // cannot be treated as simultaneous facts.
        let disjunction = make_or(make_cmp("<", "x", 128), make_cmp("<", "y", 128));
        assert!(extract_narrowing_facts(&disjunction).is_empty());
        assert!(extract_false_branch_facts(&disjunction).is_empty());
    }

    #[test]
    fn malformed_and_non_application_guards_produce_no_branch_facts() {
        let variable_guard = match twig_parser::parse("x")
            .expect("parse a variable-valued guard")
            .forms
            .into_iter()
            .next()
            .expect("one expression form")
        {
            twig_parser::Form::Expr(expr) => expr,
            form => panic!("expected a parsed expression, got {form:?}"),
        };
        let computed_callee = Expr::Apply(Apply {
            fn_expr: Box::new(Expr::IntLit(IntLit {
                value: 0,
                line: 1,
                column: 1,
            })),
            args: vec![],
            line: 1,
            column: 1,
        });
        let malformed_comparison = Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: "<".to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![Expr::VarRef(VarRef {
                name: "x".to_owned(),
                line: 1,
                column: 1,
            })],
            line: 1,
            column: 1,
        });
        let malformed_not = Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: "not".to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![],
            line: 1,
            column: 1,
        });

        for guard in [variable_guard, computed_callee, malformed_comparison, malformed_not] {
            assert!(extract_narrowing_facts(&guard).is_empty());
            assert!(extract_false_branch_facts(&guard).is_empty());

            let narrowed = compute_if_narrowing(&TwigRefinementBridge, &guard, |name| {
                (name == "x").then_some(TwigKind::Int)
            });
            assert!(narrowed.true_branch.is_empty());
            assert!(narrowed.false_branch.is_empty());
        }
    }

    #[test]
    fn independent_finite_domain_oracle_checks_every_emitted_branch_fact() {
        let guards = [
            make_cmp("<", "x", 1),
            make_cmp("<=", "x", 0),
            make_cmp(">", "y", -1),
            make_cmp(">=", "y", 0),
            make_cmp("=", "x", 1),
            make_and(make_cmp("<", "x", 1), make_cmp("<", "y", 1)),
            make_and(make_cmp(">=", "x", 0), make_cmp("<", "x", 2)),
            make_not(make_cmp("<", "x", 1)),
            make_not(make_and(make_cmp("<", "x", 1), make_cmp("<", "y", 1))),
        ];
        for guard in &guards {
            for x in [-2, -1, 0, 1, 2, 127, 128, 129, 255, 256] {
                for y in [-2, -1, 0, 1, 2, 127, 128, 129, 255, 256] {
                    assert_facts_hold_in_branch(guard, &[("x", x), ("y", y)]);
                }
            }
        }

        // The motivating false-AND assignments invalidate each individual
        // complement that the former implementation emitted.
        let compound = make_and(make_cmp("<", "x", 1), make_cmp("<", "y", 1));
        assert_facts_hold_in_branch(&compound, &[("x", 0), ("y", 2)]);
        assert_facts_hold_in_branch(&compound, &[("x", 2), ("y", 0)]);
        assert!(extract_false_branch_facts(&compound).is_empty());
    }

    #[test]
    fn bool_literal_guard_produces_no_facts() {
        // #t is not a comparison → empty.
        let guard = Expr::BoolLit(twig_parser::BoolLit {
            value: true,
            line: 1,
            column: 1,
        });
        let facts = extract_narrowing_facts(&guard);
        assert!(facts.is_empty(), "bool literal guard should produce no facts");
    }

    #[test]
    fn int_lit_on_both_sides_produces_no_facts() {
        // (< 1 128) — no VarRef on LHS → no narrowing.
        let guard = Expr::Apply(Apply {
            fn_expr: Box::new(Expr::VarRef(VarRef {
                name: "<".to_owned(),
                line: 1,
                column: 1,
            })),
            args: vec![
                Expr::IntLit(IntLit { value: 1, line: 1, column: 1 }),
                Expr::IntLit(IntLit { value: 128, line: 1, column: 1 }),
            ],
            line: 1,
            column: 1,
        });
        let facts = extract_narrowing_facts(&guard);
        assert!(facts.is_empty());
    }

    // ── merge_kind_with_predicate ─────────────────────────────────────────────

    #[test]
    fn merge_adds_predicate_to_int() {
        let pred = Predicate::Range {
            lo: None,
            hi: Some(128),
            inclusive_hi: false,
        };
        let result = merge_kind_with_predicate(&TwigKind::Int, pred.clone());
        assert_eq!(result, TwigKind::RefinedInt(pred));
    }

    #[test]
    fn merge_intersects_existing_refined_int() {
        let existing = Predicate::Range {
            lo: Some(0),
            hi: None,
            inclusive_hi: false,
        };
        let new_pred = Predicate::Range {
            lo: None,
            hi: Some(128),
            inclusive_hi: false,
        };
        let base = TwigKind::RefinedInt(existing.clone());
        let result = merge_kind_with_predicate(&base, new_pred.clone());
        assert!(
            matches!(result, TwigKind::RefinedInt(Predicate::And(_))),
            "expected RefinedInt(And(…)), got {result:?}"
        );
    }

    #[test]
    fn merge_leaves_bool_unchanged() {
        let pred = Predicate::Range {
            lo: None,
            hi: Some(1),
            inclusive_hi: false,
        };
        let result = merge_kind_with_predicate(&TwigKind::Bool, pred);
        assert_eq!(result, TwigKind::Bool, "Bool kind should not be narrowed");
    }

    #[test]
    fn merge_leaves_any_unchanged() {
        let pred = Predicate::Range {
            lo: None,
            hi: Some(10),
            inclusive_hi: false,
        };
        let result = merge_kind_with_predicate(&TwigKind::Any, pred);
        assert_eq!(result, TwigKind::Any, "Any kind should not be narrowed");
    }
}
