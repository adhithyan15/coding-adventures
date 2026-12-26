//! SM23: every load check has a module it rejects, and every construct
//! outside the subset is `Unmodelled`. None of these modules runs.

mod common;

use common::*;
use llvm_ir_machine::{load, load_with_limits, LoadCode, LoadError, LoadLimits};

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
    rejects(&body("  ret i64 0\n  ret i64 1"), LoadCode::Terminator);
    rejects(&body("  br label %a\na:\nb:\n  ret i64 0"), LoadCode::Terminator);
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
