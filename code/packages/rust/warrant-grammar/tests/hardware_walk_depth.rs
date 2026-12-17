//! Issue: `check_hardware` must answer a 4,097-term left-associated chain with
//! the depth diagnostic W0602 (`DepthBudgetExceeded`), never by overflowing the
//! native stack, and so must every other pass that walks the same tree.
//!
//! # Why this file exists
//!
//! Before issue #21525 the parser folded `a + a + ... + a` into an N-level tree
//! in a loop its call-depth guard could not see.  The hardware-profile walk in
//! `check_hardware` (pass 0b, the first pass that reads a body) then recursed
//! once per term, up to a cap of 4,096, and a debug build aborted on a 2 MB
//! stack at about 1,000 terms: the guard was unreachable.  The fix landed in two
//! layers, and this file pins both:
//!
//! ```text
//! layer                        bound                      refusal
//! ---------------------------  -------------------------  -------------------
//! parser (tree depth)          max_depth, 64, ceiling 128  W0001 RecursionDepth
//! checker hardware walk        MAX_WALK_DEPTH = 256        W0602 DepthBudget...
//! checker identifier pass      MAX_IDENT_DEPTH = 256       W0602 DepthBudget...
//! checker type pass            CheckerLimits depth (64)    W0602 DepthBudget...
//! evaluator                    nesting depth (64)          W0703 RecursionDepth...
//! ```
//!
//! `tests/expression_depth.rs` already proves the parser layer: no chain the
//! parser returns is deeper than its `max_depth`.  What it cannot reach is the
//! checker's own caps, because a parsed tree is never deep enough to trip them.
//! The tests here reach them two ways:
//!
//! 1. **At the parser's ceiling.**  `max_depth: MAX_DEPTH_CEILING` (128) is the
//!    deepest tree any caller of the parser can obtain.  It must be refused by
//!    the checker and the evaluator, with a diagnostic, on a small stack.
//! 2. **Past it, by hand.**  The AST is public, so a caller (or a future parser
//!    bug) can hand the checker a tree of any depth.  These tests parse a short
//!    chain and graft more `+` levels onto it until it is 4,097 or 30,000 deep,
//!    the shape the original report used, and check that the walk's own cap
//!    answers.  A negative control grafts only a few levels and is accepted, so
//!    the refusal is about depth and not about a malformed graft.
//!
//! Every case runs on a fresh thread with a **2 MB** stack (a default Rust test
//! or worker thread; smaller than the 8 MB main thread), and the file runs in
//! both debug and `--release` from BUILD.  An overflow aborts the whole test
//! process, which is the failure being guarded against, so "the test binary
//! finished" is part of what these tests assert.

use std::collections::HashMap;

use coding_adventures_warrant_grammar::checker::{
    check_hardware, check_warrant, CheckerError, CheckerErrorKind, DiagnosticCode,
};
use coding_adventures_warrant_grammar::codegen::{
    run_hardware_examples, CodegenErrorKind, CodegenLimits, DiagnosticCode as EvalCode, EvalValue,
    Evaluator,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, BinaryOp, Declaration, Expression, ParserLimits,
    WarrantFile, MAX_DEPTH_CEILING,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// A 2 MB stack: the size of a default Rust test or worker thread.
const SMALL_STACK: usize = 2 << 20;

/// The depth the original report used: one past the hardware walk's old cap of
/// 4,096, which a debug build could never reach on a 2 MB stack.
const OLD_CAP_PLUS_ONE: usize = 4_097;

/// Run `f` on a fresh thread with a 2 MB stack and return what it returns.
/// A stack overflow here aborts the process instead of returning.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("the thread must return a result, not panic")
}

/// A hardware document whose one model is an `n`-term `Bits<4>` sum.  When
/// `with_examples` is set it also has two examples: one that calls the model
/// (so the evaluator walks the deep body) and one whose own body is an
/// `n - 2`-term chain of calls (a call is one level over its literal, and `==`
/// one more, so that example body is `n` levels deep too).
fn hardware_chain(n: usize, with_examples: bool) -> String {
    let mut src = format!(
        "warrant t v1 profile hardware\n  model f(a: Bits<4>) -> Bits<4> = {}\n",
        vec!["a"; n].join(" + ")
    );
    if with_examples {
        src.push_str("  example calls_the_model:\n    f(bits<4>(1)) == bits<4>(0)\n");
        src.push_str(&format!(
            "  example deep_body:\n    {} == bits<4>(0)\n",
            vec!["bits<4>(1)"; n - 2].join(" + ")
        ));
    }
    src
}

/// The same chain in the ordinary (non-hardware) lane, over `Nat`.
fn pure_chain(n: usize) -> String {
    format!(
        "warrant t v1\n  model f(a: Nat) -> Int = {}\n",
        vec!["a"; n].join(" + ")
    )
}

/// Admit, lay out and parse `src` with `max_depth`, then hand the file to `f`.
/// The source, layout and file all live in this frame, so `f` may borrow them.
fn with_parsed<T>(
    src: &str,
    hardware: bool,
    max_depth: usize,
    f: impl FnOnce(&mut WarrantFile<'_>) -> T,
) -> T {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let limits = ParserLimits {
        max_depth,
        ..ParserLimits::default()
    };
    let mut file = if hardware {
        parse_hardware_document(&layout, &doc, limits)
    } else {
        parse_document(&layout, &doc, limits)
    }
    .expect("a chain at or under max_depth parses");
    f(&mut file)
}

/// The body of the file's first declaration, which every document here makes
/// a model.
fn model_body<'f, 'a>(file: &'f mut WarrantFile<'a>) -> &'f mut Option<Expression<'a>> {
    match &mut file.declarations[0] {
        Declaration::Model(m) => &mut m.body,
        other => panic!("not a model: {other:?}"),
    }
}

/// Wrap the model body in `+ a` until it is `target` levels deep.  The body is
/// a parsed `chain`-term left-associated sum, `chain` levels deep (a leaf
/// counts), so each wrap adds one level:
///
/// ```text
///   chain:   ((a + a) + a)                 3 levels
///   graft 2: ((((a + a) + a) + a) + a)     5 levels
/// ```
///
/// The new right operand is a copy of the chain's last leaf, so the grafted
/// tree is exactly what a longer source chain would have parsed to.
fn graft_to_depth(file: &mut WarrantFile<'_>, chain: usize, target: usize) {
    let body = model_body(file);
    let mut tree = body.take().expect("the model has a body");
    let (leaf, span) = match &tree {
        Expression::Binary { right, span, .. } => ((**right).clone(), *span),
        other => panic!("the chain is a sum: {other:?}"),
    };
    for _ in chain..target {
        tree = Expression::Binary {
            op: BinaryOp::Add,
            left: Box::new(tree),
            right: Box::new(leaf.clone()),
            span,
        };
    }
    *body = Some(tree);
}

/// Take a deep left spine apart one level at a time.
///
/// `Expression`'s derived `Drop` recurses once per level, so dropping a
/// 30,000-level tree on a 2 MB debug stack would itself overflow, which is the
/// very thing these tests exist to rule out, and it would be the test's fault,
/// not the checker's.  Moving the left child out of each node before that node
/// is dropped keeps every drop one level deep.
fn dismantle(file: &mut WarrantFile<'_>) {
    let mut next = model_body(file).take();
    while let Some(node) = next {
        next = match node {
            Expression::Binary { left, .. } => Some(*left),
            _ => None,
        };
    }
}

/// The refusal every depth cap in the checker gives.
fn is_depth_w0602(e: &CheckerError) -> bool {
    e.code == DiagnosticCode::W0602 && e.kind == CheckerErrorKind::DepthBudgetExceeded
}

// --- 1. At the parser's ceiling ---------------------------------------------

#[test]
fn check_hardware_refuses_a_ceiling_deep_chain_with_w0602() {
    // 128 terms with `max_depth: 128` is the deepest chain the parser will
    // return to anybody.  The hardware walk (cap 256) and the identifier pass
    // (cap 256) let it through; the type pass's depth budget refuses it.
    let result = on_small_stack(|| {
        with_parsed(
            &hardware_chain(MAX_DEPTH_CEILING, false),
            true,
            MAX_DEPTH_CEILING,
            |f| check_hardware(f).map(|_| ()),
        )
    });
    let err = result.expect_err("a 128-deep chain is over the checker's depth budget");
    assert!(is_depth_w0602(&err), "{err:?}");
}

#[test]
fn the_ordinary_checker_refuses_a_ceiling_deep_chain_with_w0602() {
    let result = on_small_stack(|| {
        with_parsed(
            &pure_chain(MAX_DEPTH_CEILING),
            false,
            MAX_DEPTH_CEILING,
            |f| check_warrant(f).map(|_| ()),
        )
    });
    let err = result.expect_err("a 128-deep chain is over the checker's depth budget");
    assert!(is_depth_w0602(&err), "{err:?}");
}

#[test]
fn the_hardware_evaluator_refuses_a_ceiling_deep_chain_with_w0703() {
    // `run_hardware_examples` does not run the checker, so it meets the deep
    // tree with only its own nesting limit between it and the stack.
    let result = on_small_stack(|| {
        with_parsed(
            &hardware_chain(MAX_DEPTH_CEILING, true),
            true,
            MAX_DEPTH_CEILING,
            |f| run_hardware_examples(f, CodegenLimits::default()).map_err(|e| (e.code, e.kind)),
        )
    });
    assert_eq!(
        result,
        Err((EvalCode::W0703, CodegenErrorKind::RecursionDepthExceeded))
    );
}

#[test]
fn the_ordinary_evaluator_refuses_a_ceiling_deep_chain_with_w0703() {
    let result = on_small_stack(|| {
        with_parsed(
            &pure_chain(MAX_DEPTH_CEILING),
            false,
            MAX_DEPTH_CEILING,
            |f| {
                let mut env = HashMap::new();
                env.insert("a", EvalValue::Nat(1));
                let file: &WarrantFile<'_> = f;
                let Declaration::Model(m) = &file.declarations[0] else {
                    panic!("not a model")
                };
                Evaluator::new(file, CodegenLimits::default())
                    .eval(m.body.as_ref().expect("body"), &env)
                    .map(|_| ())
                    .map_err(|e| (e.code, e.kind))
            },
        )
    });
    assert_eq!(
        result,
        Err((EvalCode::W0703, CodegenErrorKind::RecursionDepthExceeded))
    );
}

// --- 2. Past the ceiling, by hand -------------------------------------------

/// Parse a short chain, graft it to `depth`, run `check`, then take the tree
/// apart without a recursive drop.  Runs on a 2 MB thread.
fn grafted<T: Send + 'static>(hardware: bool, depth: usize, check: fn(&WarrantFile<'_>) -> T) -> T {
    on_small_stack(move || {
        // 8 terms parse under the default `max_depth` in either lane.
        const CHAIN: usize = 8;
        let src = if hardware {
            hardware_chain(CHAIN, false)
        } else {
            pure_chain(CHAIN)
        };
        with_parsed(&src, hardware, ParserLimits::default().max_depth, |f| {
            graft_to_depth(f, CHAIN, depth);
            let out = check(f);
            dismantle(f);
            out
        })
    })
}

fn hardware_check(f: &WarrantFile<'_>) -> Result<(), CheckerError> {
    check_hardware(f).map(|_| ())
}

fn ordinary_check(f: &WarrantFile<'_>) -> Result<(), CheckerError> {
    check_warrant(f).map(|_| ())
}

#[test]
fn a_shallow_graft_is_accepted_so_the_graft_itself_is_well_formed() {
    // Negative control: the same graft, kept well inside every budget, checks.
    // Without it a refusal below could come from a malformed hand-built tree.
    assert_eq!(grafted(true, 16, hardware_check), Ok(()));
    assert_eq!(grafted(false, 16, ordinary_check), Ok(()));
}

#[test]
fn check_hardware_refuses_a_4097_deep_chain_with_w0602() {
    // The original report's input: before the fix this aborted a 2 MB debug
    // thread inside the hardware walk.  Now the walk's own cap (256) refuses it
    // long before the stack runs out.
    for depth in [OLD_CAP_PLUS_ONE, 30_000] {
        let err = grafted(true, depth, hardware_check).expect_err("refused");
        assert!(is_depth_w0602(&err), "depth {depth}: {err:?}");
    }
}

#[test]
fn the_ordinary_checker_refuses_a_4097_deep_chain_with_w0602() {
    // The non-hardware path has no hardware walk; its first deep pass is the
    // identifier pass (cap 256).
    for depth in [OLD_CAP_PLUS_ONE, 30_000] {
        let err = grafted(false, depth, ordinary_check).expect_err("refused");
        assert!(is_depth_w0602(&err), "depth {depth}: {err:?}");
    }
}

#[test]
fn the_evaluator_refuses_a_4097_deep_chain_with_w0703() {
    fn eval_hardware(f: &WarrantFile<'_>) -> Result<(), (EvalCode, CodegenErrorKind)> {
        eval_body(
            Evaluator::new_hardware(f, CodegenLimits::default()),
            f,
            EvalValue::Bits { width: 4, value: 1 },
        )
    }
    fn eval_ordinary(f: &WarrantFile<'_>) -> Result<(), (EvalCode, CodegenErrorKind)> {
        eval_body(
            Evaluator::new(f, CodegenLimits::default()),
            f,
            EvalValue::Nat(1),
        )
    }
    fn eval_body<'a>(
        mut ev: Evaluator<'a>,
        f: &'a WarrantFile<'a>,
        a: EvalValue,
    ) -> Result<(), (EvalCode, CodegenErrorKind)> {
        let Declaration::Model(m) = &f.declarations[0] else {
            panic!("not a model")
        };
        let mut env = HashMap::new();
        env.insert("a", a);
        ev.eval(m.body.as_ref().expect("body"), &env)
            .map(|_| ())
            .map_err(|e| (e.code, e.kind))
    }
    let refused = Err((EvalCode::W0703, CodegenErrorKind::RecursionDepthExceeded));
    for depth in [OLD_CAP_PLUS_ONE, 30_000] {
        assert_eq!(
            grafted(true, depth, eval_hardware),
            refused,
            "hardware {depth}"
        );
        assert_eq!(
            grafted(false, depth, eval_ordinary),
            refused,
            "ordinary {depth}"
        );
    }
}
