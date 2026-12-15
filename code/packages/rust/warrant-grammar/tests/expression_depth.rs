//! Issue #21525: a long left-associated operator chain must be refused with a
//! diagnostic, never allowed to overflow the stack.
//!
//! # Why this file exists
//!
//! The parser builds `a + a + ... + a` in a *loop*: each pass wraps the tree
//! built so far in one more `Binary` node, so N terms make a tree N levels
//! deep.  The parser's recursion guard (`max_depth`, 64) counts *calls*, and a
//! loop makes no calls, so the guard never saw these trees.  Only the node
//! quota (65,536) stopped them, at about 21,800 levels.  Every later pass
//! (`ident_expr`, the hardware profile walk, the type checker, and the AST's own
//! recursive `Drop`) follows such a tree all the way down, and each one aborts
//! the whole process ("has overflowed its stack") at a depth that depends on
//! the build and the thread stack.  A hostile document could kill its host.
//!
//! The fix bounds the *tree* depth where the tree is built (the parser's
//! binary-operator and postfix loops), with the same limit as nested forms.
//! These tests prove it where it is hardest: in a **debug** build, on a thread
//! with a **2 MB** stack (smaller than the default 8 MB, and the size a Windows
//! or constrained host gives a worker), at the limit, one past it, and far past
//! it.  Before the fix each over-limit case here crashed the test process
//! instead of failing an assertion.
//!
//! # Shapes of the chains
//!
//! ```text
//! sum        a + a + a + ...        N terms -> tree depth N (the leaf counts)
//! and        a and a and ...        N terms -> tree depth N
//! postfix    (a, a).0.0.0 ...       N levels -> depth N (each projection wraps
//!                                   the two-level tuple `(a, a)`)
//! or         a or a or ...          N terms -> tree depth N
//! mul        a * a * ...            N terms -> tree depth N
//! sub        a - a - ...            N terms -> tree depth N
//! compare    a + a + ... == a       an (N-1)-term sum under one `==`: depth N
//! ```
//!
//! # Wrappers over a chain
//!
//! A construct that wraps one operand in one node (`=>`, `if`, `forall`,
//! `match`) is not a loop, so the call-depth guard looks at it, but the guard
//! counts *calls* and a chain operand cost none: `a => ` x 60 over a 64-term
//! chain was a tree 124 deep.  The `Wrapped` shapes below put W wrappers over a
//! chain of C terms with W + C = N, so the tree is N deep and the same
//! limit, limit + 1, 1,000 and 30,000 ladder applies.
//!
//! A chain of exactly the limit is the deepest one a person may write; one
//! more term is the first the parser refuses, with `RecursionDepth` (the code
//! the parser gives nested parentheses too: VER04c budgets, `W0001`).

use coding_adventures_warrant_grammar::checker::{check_hardware, check_warrant};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, ParserErrorKind, ParserLimits, DEFAULT_MAX_DEPTH,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// What became of one document.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Accepted,
    /// The parser refused: its error kind and code.
    ParseRefused(ParserErrorKind, String),
    /// The checker refused (parse succeeded): its code.
    CheckRefused(String),
}

impl Outcome {
    /// True for the depth refusal this fix introduces.
    fn is_depth_refusal(&self) -> bool {
        matches!(
            self,
            Outcome::ParseRefused(ParserErrorKind::RecursionDepth, _)
        )
    }
}

/// Parse and check `src` on a fresh 2 MB thread, in whatever profile the
/// build is.  If the stack overflows, the whole test process aborts, which is
/// exactly the failure being guarded against.
fn run_on_small_stack(src: String, hardware: bool) -> Outcome {
    run_with_limits(src, hardware, ParserLimits::default())
}

fn run_with_limits(src: String, hardware: bool, limits: ParserLimits) -> Outcome {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default())
                .expect("the source is admitted");
            // The default token budget stops a 30,000-term chain in the layout
            // pass, before the parser is reached.  The budget is not what is
            // under test, so give the layout room and let the parser decide.
            let roomy = LayoutLimits {
                max_tokens: 1_000_000,
                ..LayoutLimits::default()
            };
            let layout = capture_layout(&doc, roomy).expect("layout");
            let parsed = if hardware {
                parse_hardware_document(&layout, &doc, limits)
            } else {
                parse_document(&layout, &doc, limits)
            };
            let file = match parsed {
                Ok(f) => f,
                Err(e) => return Outcome::ParseRefused(e.kind(), e.code().to_string()),
            };
            let checked = if hardware {
                check_hardware(&file).map(|_| ())
            } else {
                check_warrant(&file).map(|_| ())
            };
            match checked {
                Ok(()) => Outcome::Accepted,
                Err(e) => Outcome::CheckRefused(e.code.to_string()),
            }
        })
        .expect("spawn")
        .join()
        .expect("the thread must return an outcome, not panic")
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Sum,
    And,
    Postfix,
    Or,
    Mul,
    Sub,
    Compare,
}

const SHAPES: [Shape; 7] = [
    Shape::Sum,
    Shape::And,
    Shape::Postfix,
    Shape::Or,
    Shape::Mul,
    Shape::Sub,
    Shape::Compare,
];

/// A document whose one model body is a chain of `n` levels.
fn document(shape: Shape, n: usize, hardware: bool) -> String {
    let header = if hardware {
        "warrant m v1 profile hardware\n"
    } else {
        "warrant m v1\n"
    };
    let body = match (shape, hardware) {
        (Shape::Sum, false) => format!("  model f(a: Nat) -> Int = {}\n", vec!["a"; n].join(" + ")),
        (Shape::Sum, true) => format!(
            "  model f(a: Bits<4>) -> Bits<4> = {}\n",
            vec!["a"; n].join(" + ")
        ),
        (Shape::And, false) => format!(
            "  model f(a: Bool) -> Bool = {}\n",
            vec!["a"; n].join(" and ")
        ),
        // Each `a == a` is already a two-level subtree, so `n - 1` of them
        // joined by `and` make a tree `n` levels deep.
        (Shape::And, true) => format!(
            "  model f(a: Bits<4>) -> Bool = {}\n",
            vec!["a == a"; n - 1].join(" and ")
        ),
        // `(a, a)` is a two-level tree; each `.0` adds one, so `n - 2` of them
        // make `n` levels.  The chain is ill typed past the first projection,
        // which is an *unrelated* refusal.
        // Bool chains and Nat chains are well typed in the pure lane; in the
        // hardware lane the checker answers with an unrelated refusal, which
        // the "not refused for depth" tests accept.
        (Shape::Or, _) => format!(
            "  model f(a: Bool) -> Bool = {}\n",
            vec!["a"; n].join(" or ")
        ),
        (Shape::Mul, _) => format!("  model f(a: Nat) -> Nat = {}\n", vec!["a"; n].join(" * ")),
        (Shape::Sub, _) => format!("  model f(a: Nat) -> Int = {}\n", vec!["a"; n].join(" - ")),
        // A comparison adds one level over its deeper operand: an (n-1)-term
        // sum on the left makes the whole tree n levels deep.
        (Shape::Compare, _) => format!(
            "  model f(a: Nat) -> Bool = {} == a\n",
            vec!["a"; n - 1].join(" + ")
        ),
        (Shape::Postfix, false) => format!(
            "  model f(a: Nat) -> Nat = (a, a){}\n",
            ".0".repeat(n.saturating_sub(2))
        ),
        (Shape::Postfix, true) => format!(
            "  model f(a: Bits<4>) -> Bits<4> = (a, a){}\n",
            ".0".repeat(n.saturating_sub(2))
        ),
    };
    format!("{header}{body}")
}

fn limit() -> usize {
    DEFAULT_MAX_DEPTH
}

#[test]
fn chains_at_the_limit_are_not_refused_for_depth() {
    for hardware in [false, true] {
        for shape in SHAPES {
            let out = run_on_small_stack(document(shape, limit(), hardware), hardware);
            assert!(
                !out.is_depth_refusal(),
                "{shape:?} hardware={hardware}: {out:?}"
            );
        }
    }
}

#[test]
fn the_sum_and_and_chains_at_the_limit_are_accepted() {
    // The pure chains are well typed, so "refused for unrelated reasons" is not
    // needed: they must be accepted outright, which also proves the checker's
    // own depth budget (64 frames) is no tighter than the parser's.
    // (Hardware chains over `Bits<4>` are not here: the checker still answers
    // `Bits` with W0202, an unrelated refusal that the previous test accepts.)
    for (shape, hardware) in [(Shape::Sum, false), (Shape::And, false)] {
        let out = run_on_small_stack(document(shape, limit(), hardware), hardware);
        assert_eq!(out, Outcome::Accepted, "{shape:?} hardware={hardware}");
    }
}

#[test]
fn chains_one_past_the_limit_get_the_depth_diagnostic() {
    for hardware in [false, true] {
        for shape in SHAPES {
            let out = run_on_small_stack(document(shape, limit() + 1, hardware), hardware);
            assert_eq!(
                out,
                Outcome::ParseRefused(ParserErrorKind::RecursionDepth, "W0001".to_string()),
                "{shape:?} hardware={hardware}"
            );
        }
    }
}

#[test]
fn chains_of_a_thousand_get_the_depth_diagnostic() {
    for hardware in [false, true] {
        for shape in SHAPES {
            let out = run_on_small_stack(document(shape, 1_000, hardware), hardware);
            assert!(
                out.is_depth_refusal(),
                "{shape:?} hardware={hardware}: {out:?}"
            );
        }
    }
}

#[test]
fn chains_of_thirty_thousand_get_the_depth_diagnostic() {
    // 30,000 terms is past the 21,800 the node quota used to allow, so this is
    // the case the quota never caught either.
    for hardware in [false, true] {
        for shape in SHAPES {
            let out = run_on_small_stack(document(shape, 30_000, hardware), hardware);
            assert!(
                out.is_depth_refusal(),
                "{shape:?} hardware={hardware}: {out:?}"
            );
        }
    }
}

#[test]
fn nesting_does_not_hide_a_deep_chain() {
    // The loop must count the depth of its *operands*, not just the terms it
    // adds itself.  A 40-term chain in parentheses is 42 levels (the group is
    // one more); added to 59 more terms of its own chain (30 `a`s joined by
    // `" + a + "`, so 30 + 29), the pieces are each under the limit but the
    // whole tree is over it.
    let inner = vec!["a"; 40].join(" + ");
    let under = format!("(({inner})) + a + a");
    let src = format!("warrant m v1\n  model f(a: Nat) -> Int = {under}\n");
    assert_eq!(run_on_small_stack(src, false), Outcome::Accepted);
    let over = format!("(({inner})) + {}", vec!["a"; 30].join(" + a + "));
    let src = format!("warrant m v1\n  model f(a: Nat) -> Int = {over}\n");
    assert!(run_on_small_stack(src, false).is_depth_refusal());
}

// ── Wrappers over a chain (M2) ──────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum Wrapped {
    Implies,
    Conditional,
    Quantified,
    MatchArm,
}

const WRAPPED: [Wrapped; 4] = [
    Wrapped::Implies,
    Wrapped::Conditional,
    Wrapped::Quantified,
    Wrapped::MatchArm,
];

/// `w` wrappers around an `and` chain of `c` terms.  Each wrapper adds exactly
/// one level, so the tree is `w + c` deep.
fn wrapped_body(kind: Wrapped, w: usize, c: usize) -> (String, &'static str) {
    let chain = vec!["a"; c].join(" and ");
    match kind {
        Wrapped::Implies => (format!("{}{chain}", "a => ".repeat(w)), "a: Bool"),
        Wrapped::Conditional => (
            format!("{}{chain}", "if a then a else ".repeat(w)),
            "a: Bool",
        ),
        Wrapped::Quantified => (
            (0..w)
                .map(|i| format!("forall x{i}: Bool. "))
                .collect::<String>()
                + &chain,
            "a: Bool",
        ),
        // The nested match is the last arm, so it takes the rest of the line.
        Wrapped::MatchArm => (
            format!(
                "{}{chain}",
                "match o with None -> a | Some(x) -> ".repeat(w)
            ),
            "o: Option<Bool>, a: Bool",
        ),
    }
}

/// A document whose model body is `n` levels deep: `n / 2` wrappers over an
/// `n - n / 2` term chain.
fn wrapped_document(kind: Wrapped, n: usize) -> String {
    let w = n / 2;
    let (body, params) = wrapped_body(kind, w, n - w);
    format!("warrant m v1\n  model f({params}) -> Bool = {body}\n")
}

#[test]
fn wrappers_at_the_limit_are_not_refused_for_depth() {
    for kind in WRAPPED {
        let out = run_on_small_stack(wrapped_document(kind, limit()), false);
        assert!(!out.is_depth_refusal(), "{kind:?}: {out:?}");
    }
}

#[test]
fn wrappers_one_past_the_limit_get_the_depth_diagnostic() {
    for kind in WRAPPED {
        let out = run_on_small_stack(wrapped_document(kind, limit() + 1), false);
        assert_eq!(
            out,
            Outcome::ParseRefused(ParserErrorKind::RecursionDepth, "W0001".to_string()),
            "{kind:?}"
        );
    }
}

#[test]
fn wrappers_of_a_thousand_and_thirty_thousand_get_the_depth_diagnostic() {
    for kind in WRAPPED {
        for n in [1_000, 30_000] {
            let out = run_on_small_stack(wrapped_document(kind, n), false);
            assert!(out.is_depth_refusal(), "{kind:?} n={n}: {out:?}");
        }
    }
}

#[test]
fn sixty_wrappers_over_a_sixty_four_term_chain_is_refused() {
    // The reviewer's repro: tree depth 124, which used to parse.
    for kind in WRAPPED {
        let (body, params) = wrapped_body(kind, 60, 64);
        let src = format!("warrant m v1\n  model f({params}) -> Bool = {body}\n");
        let out = run_on_small_stack(src, false);
        assert!(out.is_depth_refusal(), "{kind:?}: {out:?}");
    }
}

#[test]
fn a_group_around_a_full_depth_chain_is_refused() {
    // Grouping wraps one operand in one node, like the wrappers above.
    let at = format!("({})", vec!["a"; limit() - 1].join(" and "));
    let src = format!("warrant m v1\n  model f(a: Bool) -> Bool = {at}\n");
    assert_eq!(run_on_small_stack(src, false), Outcome::Accepted);
    let over = format!("({})", vec!["a"; limit()].join(" and "));
    let src = format!("warrant m v1\n  model f(a: Bool) -> Bool = {over}\n");
    assert!(run_on_small_stack(src, false).is_depth_refusal());
}

#[test]
fn not_call_list_and_tuple_wrappers_over_a_full_depth_chain_are_refused() {
    // Each template wraps a chain in `levels` nodes, so a chain of
    // `limit - levels` terms fills the tree exactly and one more term does not.
    for (wrap, levels) in [
        ("not ({})", 2),
        ("g({})", 1),
        ("length([{}])", 2),
        ("(({}), a).0", 3),
        ("(({}), a)", 2),
    ] {
        let doc = |terms: usize| {
            let chain = vec!["a"; terms].join(" and ");
            let e = wrap.replace("{}", &chain);
            format!(
                "warrant m v1\n  model g(b: Bool) -> Bool = b\n  model f(a: Bool) -> Bool = {e}\n"
            )
        };
        // The at-limit form must not be refused *for depth*; whatever else the
        // checker thinks of it is unrelated.
        let out = run_on_small_stack(doc(limit() - levels), false);
        assert!(!out.is_depth_refusal(), "{wrap}: {out:?}");
        let out = run_on_small_stack(doc(limit() - levels + 1), false);
        assert!(out.is_depth_refusal(), "{wrap}: {out:?}");
    }
}

// ── The parsed tree is at most `max_depth` deep ─────────────────────────────

use coding_adventures_warrant_grammar::parser::{Declaration, Expression};

/// The depth of a parsed tree (a leaf is 1).  Only ever called on a tree the
/// parser accepted, so it is at most `max_depth` deep and the recursion is safe.
fn tree_depth(e: &Expression<'_>) -> usize {
    1 + match e {
        Expression::Literal { .. } => 0,
        Expression::Quantified { body, .. } => tree_depth(body),
        Expression::Conditional {
            condition,
            then_branch,
            else_branch,
            ..
        } => tree_depth(condition)
            .max(tree_depth(then_branch))
            .max(tree_depth(else_branch)),
        Expression::Match { target, arms, .. } => arms
            .iter()
            .map(|a| tree_depth(&a.body))
            .fold(tree_depth(target), usize::max),
        Expression::Binary { left, right, .. } => tree_depth(left).max(tree_depth(right)),
        Expression::Unary { operand, .. } => tree_depth(operand),
        Expression::Grouped { inner, .. } => tree_depth(inner),
        Expression::Project { base, .. } => tree_depth(base),
        Expression::List { elements, .. } | Expression::Tuple { elements, .. } => {
            elements.iter().map(tree_depth).max().unwrap_or(0)
        }
        Expression::Reference { args, .. } => args
            .iter()
            .flat_map(|a| a.iter())
            .map(tree_depth)
            .max()
            .unwrap_or(0),
    }
}

/// Parse `src` with `max_depth` on a 2 MB thread: the model body's tree depth,
/// or the parser's refusal kind.
fn parsed_depth(src: String, max_depth: usize) -> Result<usize, ParserErrorKind> {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
            let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
            let limits = ParserLimits {
                max_depth,
                ..ParserLimits::default()
            };
            match parse_document(&layout, &doc, limits) {
                Err(e) => Err(e.kind()),
                Ok(file) => match &file.declarations[0] {
                    Declaration::Model(m) => Ok(tree_depth(m.body.as_ref().unwrap())),
                    other => panic!("not a model: {other:?}"),
                },
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn a_raised_max_depth_bounds_the_tree_depth_too() {
    // With `max_depth: 128` the reviewer's `a => ` x 60 over 64 terms used to
    // parse to depth 252.  Whatever the shape, an accepted tree is at most
    // `max_depth` deep, and the first tree over it is refused.
    for kind in WRAPPED {
        for n in [127, 128] {
            let (body, params) = wrapped_body(kind, n / 2, n - n / 2);
            let src = format!("warrant m v1\n  model f({params}) -> Bool = {body}\n");
            let d = parsed_depth(src, 128).unwrap_or_else(|k| panic!("{kind:?} n={n}: {k:?}"));
            assert!(d <= 128, "{kind:?} n={n}: depth {d}");
        }
        let (body, params) = wrapped_body(kind, 60, 64);
        let src = format!("warrant m v1\n  model f({params}) -> Bool = {body}\n");
        let d = parsed_depth(src, 128).unwrap();
        assert!(d <= 128, "{kind:?}: depth {d}");
        let (body, params) = wrapped_body(kind, 65, 64);
        let src = format!("warrant m v1\n  model f({params}) -> Bool = {body}\n");
        assert_eq!(
            parsed_depth(src, 128),
            Err(ParserErrorKind::RecursionDepth),
            "{kind:?}"
        );
    }
    for shape in SHAPES {
        let src = document(shape, 128, false);
        assert_eq!(parsed_depth(src, 128), Ok(128), "{shape:?}");
        let src = document(shape, 129, false);
        assert_eq!(
            parsed_depth(src, 128),
            Err(ParserErrorKind::RecursionDepth),
            "{shape:?}"
        );
    }
}

/// A quantifier binder's refinement (`forall x: T | <expr>. body`) is an
/// expression inside the quantifier, so it counts toward the tree depth like
/// the body does.  The security review of this fix found that it did not:
/// twelve nested quantifiers, each refining its binder with a 60-term `and`
/// chain around the next one, parsed and then overflowed a 2 MB debug stack
/// in the checker's identifier pass, which also restarted its own depth at
/// every refinement.
fn nested_refinements(levels: usize, terms: usize) -> String {
    let mut inner = String::from("true");
    for i in 0..levels {
        let chain = vec!["a"; terms - 1].join(" and ");
        inner = format!("forall x{i}: Bool | ({inner}) and {chain}. true");
    }
    format!("warrant m v1\n  model f(a: Bool) -> Bool = {inner}\n")
}

#[test]
fn a_refinement_chain_counts_toward_the_quantifier_depth() {
    // One quantifier: the refinement chain is one level below it.  A chain of
    // `limit - 1` terms puts the tree exactly at the limit; one more term is
    // one past it, and the parser refuses it.
    let one = |terms: usize| {
        let chain = vec!["a"; terms].join(" and ");
        format!("warrant m v1\n  model f(a: Bool) -> Bool = forall x: Bool | {chain}. true\n")
    };
    let at = run_on_small_stack(one(limit() - 1), false);
    assert!(!at.is_depth_refusal(), "at the limit: {at:?}");
    let over = run_on_small_stack(one(limit()), false);
    assert!(over.is_depth_refusal(), "one past the limit: {over:?}");
}

#[test]
fn nested_quantifier_refinements_get_the_depth_diagnostic() {
    for levels in [2, 12, 20] {
        let out = run_on_small_stack(nested_refinements(levels, 60), false);
        assert!(
            out.is_depth_refusal(),
            "{levels} levels x 60 terms: {out:?}"
        );
    }
}
