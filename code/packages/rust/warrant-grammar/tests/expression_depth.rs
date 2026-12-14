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
//! ```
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
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default())
                .expect("the source is admitted");
            // The default token budget stops a 30,000-term chain in the layout
            // pass, before the parser is reached.  The budget is not what is
            // under test, so give the layout room and let the parser decide.
            let roomy = LayoutLimits {
                max_tokens: 200_000,
                ..LayoutLimits::default()
            };
            let layout = capture_layout(&doc, roomy).expect("layout");
            let parsed = if hardware {
                parse_hardware_document(&layout, &doc, ParserLimits::default())
            } else {
                parse_document(&layout, &doc, ParserLimits::default())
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
}

const SHAPES: [Shape; 3] = [Shape::Sum, Shape::And, Shape::Postfix];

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
    // one more); added to 40 more terms of its own chain, the pieces are each
    // under the limit but the whole tree is over it.
    let inner = vec!["a"; 40].join(" + ");
    let under = format!("(({inner})) + a + a");
    let src = format!("warrant m v1\n  model f(a: Nat) -> Int = {under}\n");
    assert_eq!(run_on_small_stack(src, false), Outcome::Accepted);
    let over = format!("(({inner})) + {}", vec!["a"; 30].join(" + a + "));
    let src = format!("warrant m v1\n  model f(a: Nat) -> Int = {over}\n");
    assert!(run_on_small_stack(src, false).is_depth_refusal());
}
