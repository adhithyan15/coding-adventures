//! SM23: every load check has a module it rejects, and every construct
//! outside the subset is `Unmodelled`. None of these modules runs.

mod common;

use common::*;
use llvm_ir_machine::{load, load_with_limits, LoadCode, LoadError, LoadLimits, Outcome};

fn body(b: &str) -> String {
    main_with("", b)
}

#[test]
fn the_triple_is_pinned() {
    rejects("define i64 @main() {\n  ret i64 0\n}\n", LoadCode::Triple);
    rejects("target triple = \"x86_64-pc-windows-msvc\"\n", LoadCode::Triple);
}

#[test]
fn syntax() {
    rejects(&body("  %x = add i64 1\n  ret i64 %x"), LoadCode::Syntax);
    rejects(&body("  add i64 1, 2\n  ret i64 0"), LoadCode::Syntax);
    rejects(&module("define i64 @main() {\n  ret i64 0\n"), LoadCode::Syntax);
    rejects(&body("  ret i64 #"), LoadCode::Syntax);
}

#[test]
fn types() {
    rejects(&body("  %x = add i64 1, 2\n  %y = add i8 %x, 1\n  ret i64 %x"), LoadCode::Type);
    rejects(&body("  %x = add i8 1000, 1\n  ret i64 0"), LoadCode::Type);
    rejects(&body("  %x = zext i64 1 to i8\n  ret i64 0"), LoadCode::Type);
    rejects(&body("  ret i32 0"), LoadCode::Type);
    rejects(&body("  br i1 2, label %a, label %a\na:\n  ret i64 0"), LoadCode::Type);
    rejects(&body("  %x = load i64, ptr 5\n  ret i64 %x"), LoadCode::Type);
    rejects(&body("  ret void"), LoadCode::Type);
    rejects(&body("  %x = extractvalue i64 1, 0\n  ret i64 0"), LoadCode::Type);
}

#[test]
fn names() {
    rejects(&body("  ret i64 %nope"), LoadCode::UndefinedValue);
    rejects(&body("  %v = load i64, ptr @nope\n  ret i64 %v"), LoadCode::UndefinedValue);
    rejects(&body("  %x = add i64 1, 1\n  %x = add i64 1, 1\n  ret i64 %x"), LoadCode::Redefinition);
    rejects(&body("  br label %a\na:\n  br label %a\na:\n  ret i64 0"), LoadCode::Redefinition);
    rejects(&body("  br label %x\nx:\n  %x = add i64 1, 1\n  ret i64 %x"), LoadCode::Redefinition);
    rejects(&main_with("define i64 @main() {\n  ret i64 0\n}", "  ret i64 0"), LoadCode::Redefinition);
    rejects(&body("  br label %nowhere"), LoadCode::Label);
}

#[test]
fn block_structure() {
    rejects(&body("  %x = add i64 1, 1"), LoadCode::Terminator);
    rejects(&body("  br label %a\na:\nb:\n  ret i64 0"), LoadCode::Terminator);
}

/// LLVM starts a new, implicitly numbered block at an instruction that follows
/// a terminator with no label between, and `clang` accepts it. The Nib front
/// end's `return` in both arms of a test writes exactly that.
#[test]
fn an_instruction_after_a_terminator_starts_an_unlabelled_block() {
    let dead = body("  ret i64 0\n  ret i64 1");
    assert_eq!(common::run(&dead).report.outcome, Outcome::Returned(0));
    // That block must end in a terminator like any other,
    rejects(&body("  ret i64 0\n  %x = add i64 1, 1"), LoadCode::Terminator);
    // is type checked though nothing reaches it,
    rejects(&body("  ret i64 0\n  ret i8 1"), LoadCode::Type);
    // and is a predecessor no `phi` can name.
    rejects(
        &body("e:\n  br label %j\n  br label %j\nj:\n  %x = phi i64 [ 1, %e ]\n  ret i64 %x"),
        LoadCode::Phi,
    );
    // Beside written numbers it would need LLVM's numbering rules.
    unmodelled(&body("  %7 = add i64 1, 1\n  ret i64 0\n  ret i64 1"));
}

/// The entry block may be labelled, so a `phi` can name it, but nothing may
/// branch to it.
#[test]
fn a_labelled_entry_block() {
    assert!(load(&body("entry:\n  br label %a\na:\n  %x = phi i64 [ 1, %entry ]\n  ret i64 %x")).is_ok());
    rejects(&body("entry:\n  br label %entry"), LoadCode::Label);
}

#[test]
fn dominance_on_every_path_even_unreachable_code_is_checked() {
    // Defined on one arm, used at the join.
    rejects(
        &body("  br i1 1, label %a, label %b\na:\n  %x = add i64 1, 1\n  br label %b\nb:\n  ret i64 %x"),
        LoadCode::Dominance,
    );
    // Used before defined in one block.
    rejects(&body("  %y = add i64 %x, 1\n  %x = add i64 1, 1\n  ret i64 %y"), LoadCode::Dominance);
    // Defined in unreachable code, used in reachable code.
    rejects(&body("  br label %b\na:\n  %x = add i64 1, 1\n  br label %b\nb:\n  ret i64 %x"), LoadCode::Dominance);
    // LLVM lets unreachable code use anything, even itself (checked with
    // clang 18).
    assert!(load(&body("  ret i64 0\ndead:\n  %y = add i64 %x, 1\n  %x = add i64 %y, 1\n  ret i64 %y")).is_ok());
    assert!(load(&body("  %x = add i64 1, 1\n  ret i64 0\ndead:\n  ret i64 %x")).is_ok());
}

#[test]
fn phi_edges_are_exactly_the_predecessors() {
    let phi = |p: &str| body(&format!("  br label %a\na:\n  br label %b\nb:\n  {p}\n  ret i64 %x"));
    assert!(load(&phi("%x = phi i64 [ 1, %a ]")).is_ok());
    // Missing edge, extra edge, wrong edge.
    rejects(&phi("%x = phi i64 [ 1, %a ], [ 2, %b ]"), LoadCode::Phi);
    rejects(&phi("%x = phi i64 [ 1, %b ]"), LoadCode::Phi);
    // Two edges from one block need one value.
    let two = |v: i32| {
        body(&format!("  br label %a\na:\n  br i1 1, label %b, label %b\nb:\n  %x = phi i64 [ 1, %a ], [ {v}, %a ]\n  ret i64 %x"))
    };
    assert!(load(&two(1)).is_ok());
    rejects(&two(2), LoadCode::Phi);
    rejects(&body("  br label %a\na:\n  %y = add i64 1, 1\n  %x = phi i64 [ 1, %a ]\n  br label %a"), LoadCode::Phi);
}

#[test]
fn signatures() {
    let f = "define i64 @f(i64 %a) {\n  ret i64 %a\n}";
    rejects(&main_with(f, "  %x = call i64 @f()\n  ret i64 %x"), LoadCode::Signature);
    rejects(&main_with(f, "  %x = call i64 @f(i8 1)\n  ret i64 %x"), LoadCode::Signature);
    rejects(&main_with(f, "  call void @f(i64 1)\n  ret i64 0"), LoadCode::Signature);
    rejects(&body("  call void @g()\n  ret i64 0"), LoadCode::Signature);
    // A runtime function declared with a signature it does not have.
    rejects(&module("declare void @__print_i64(i32)\n"), LoadCode::Signature);
    rejects(&module("declare void @abort()\n"), LoadCode::Signature);
}

#[test]
fn what_the_back_end_does_not_emit_is_unmodelled() {
    for line in [
        "%x = add nsw i64 1, 1",
        "%x = udiv exact i64 4, 2",
        "%x = fadd fast double 0.0e0, 0.0e0",
        "%x = add i64 undef, 1",
        "%x = add i64 poison, 1",
        "%x = fadd float 0.0e0, 0.0e0",
        "%x = fcmp une double 0.0e0, 0.0e0",
        "%x = fptoui double 0.0e0 to i64",
        "%x = freeze i64 1",
        "switch i64 1, label %a []",
        "%x = load i64, ptr null, align 8",
    ] {
        unmodelled(&body(&format!("  {line}\n  ret i64 0")));
    }
    unmodelled(&module("declare i64 @__twig_gc_live_bytes()\n"));
    unmodelled(&module("declare double @llvm.sin.f64(double)\n"));
    unmodelled(&module("declare i64 @strlen(ptr)\n"));
    unmodelled(&module("@g = internal global i64 0, align 8\n"));
    unmodelled(&module("@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] []\n"));
    unmodelled(&module("attributes #0 = { nounwind }\n"));
}

/// LLVM the back end does not write is `Unmodelled`; `Rejected` is kept for
/// text LLVM itself would refuse.
#[test]
fn valid_llvm_outside_the_subset_is_not_rejected() {
    let slot = "  %p = alloca [2 x i64]\n";
    for line in [
        "%x = icmp eq ptr %p, null",
        "%x = bitcast ptr %p to ptr",
        "%x = bitcast i64 1 to i64",
        "%x = load [2 x i64], ptr %p",
        "%x = getelementptr [2 x i64], ptr %p, i64 0",
        "%x = getelementptr i64, ptr %p, i8 0",
    ] {
        unmodelled(&body(&format!("{slot}  {line}\n  ret i64 0")));
    }
    let pair = "declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)";
    let make = "  %a = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 1, i64 1)\n";
    for lines in [
        "%m = alloca { i64, i1 }\n  store { i64, i1 } %a, ptr %m",
        "%x = select i1 1, { i64, i1 } %a, { i64, i1 } %a",
        "br label %n\nn:\n  %x = phi { i64, i1 } [ %a, %e ]",
    ] {
        let text = format!("e:\n{make}  {lines}\n  ret i64 0");
        unmodelled(&main_with(pair, &text));
    }
    // Ill-typed in LLVM too.
    for line in [
        "%x = icmp eq double 1.0e0, 1.0e0",
        "%x = bitcast ptr %p to i64",
        "%x = bitcast i64 1 to i32",
        "%x = load void, ptr %p",
        "%x = getelementptr i64, ptr %p, double 0.0e0",
    ] {
        rejects(&body(&format!("{slot}  {line}\n  ret i64 0")), LoadCode::Type);
    }
}

#[test]
fn spellings_llvm_does_not_have() {
    rejects(&module("@g = internal global [2 x void] 0\n"), LoadCode::Type);
    rejects(&body("  %p = alloca { i64, void }\n  ret i64 0"), LoadCode::Type);
    rejects(&body("  %x = add i64 +5, 1\n  ret i64 %x"), LoadCode::Syntax);
    rejects(&module("@g = internal global i64 +5\n"), LoadCode::Type);
    rejects(&body("  %p = alloca [+2 x i64]\n  ret i64 0"), LoadCode::Syntax);
    let printf = "declare i32 @printf(ptr, ...)\n@f = private constant [5 x i8] c\"%lld\\00\"";
    for ty in ["(ptr ...)", "(ptr, ...,)", "(ptr,)"] {
        rejects(
            &main_with(printf, &format!("  %r = call i32 {ty} @printf(ptr @f, i64 1)\n  ret i64 0")),
            LoadCode::Syntax,
        );
    }
}

#[test]
fn dominator_work_is_bounded() {
    let text = body("  br label %a\na:\n  ret i64 0");
    let none = LoadLimits { dominator_work: 1, ..LoadLimits::default() };
    assert!(matches!(load_with_limits(&text, none), Err(LoadError::Limit { what: "dominator work", .. })));
    assert!(load(&text).is_ok());
}

/// The token bound stops the tokeniser, not only what comes after it.
#[test]
fn a_line_of_many_tokens_is_a_limit() {
    let text = module(&format!("{}\n", ",".repeat(100_000)));
    assert!(matches!(load(&text), Err(LoadError::Limit { what: "tokens in a line", .. })));
}

#[test]
fn the_loader_is_bounded() {
    let small = LoadLimits { text: 10, ..LoadLimits::default() };
    assert!(matches!(load_with_limits(&body("  ret i64 0"), small), Err(LoadError::Limit { .. })));
    let few = LoadLimits { instructions: 2, ..LoadLimits::default() };
    assert!(matches!(load_with_limits(&body("\n\n  ret i64 0"), few), Err(LoadError::Limit { .. })));
    // A very deep type is refused, not recursed into.
    let deep = format!("@g = internal global {}i8{} 0\n", "[1 x ".repeat(900), "]".repeat(900));
    assert!(matches!(load(&module(&deep)), Err(LoadError::Limit { .. })));
    let huge = "@g = internal global [99999999999999 x i64] 0\n";
    assert!(matches!(load(&module(huge)), Err(LoadError::Limit { .. })));
}

/// Truncated and mangled text is an error, never a panic (SM06).
#[test]
fn no_prefix_or_dropped_byte_panics() {
    let good = main_with(
        "@s = private unnamed_addr constant { i64, [2 x i8] } { i64 2, [2 x i8] c\"\\41\\42\" }, align 8",
        "  %p = getelementptr inbounds i8, ptr @s, i64 8\n  br label %a\na:\n  %x = phi i64 [ 1, %b ]\n  ret i64 %x",
    );
    for end in 0..good.len() {
        let _ = load(&good[..end]);
    }
    for at in 0..good.len() {
        let mut cut = good.clone();
        cut.remove(at);
        let _ = load(&cut);
    }
}
