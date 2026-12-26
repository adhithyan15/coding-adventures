//! SM26: each modelled library function, with expectations written from C and
//! from the runtime sources.

mod common;

use common::*;
use llvm_ir_machine::{Limit, Limits, Outcome};

const STRINGS: &str = "declare void @__print_str(ptr, i64)\ndeclare void @__print_i64(i64)\n\
declare i64 @__twig_str_concat(i64, i64, i64)\ndeclare i64 @__twig_str_slice(i64, i64, i64)\n\
declare i64 @__twig_str_index(i64, i64)\ndeclare i64 @__twig_str_eq(i64, i64)\n\
declare i64 @__twig_str_cmp(i64, i64)\n\
@a = private unnamed_addr constant { i64, [2 x i8] } { i64 2, [2 x i8] c\"\\41\\FF\" }, align 8\n\
@b = private unnamed_addr constant { i64, [2 x i8] } { i64 2, [2 x i8] c\"\\00\\0A\" }, align 8";

fn prelude() -> String {
    "  %a = ptrtoint ptr @a to i64\n  %b = ptrtoint ptr @b to i64\n".to_string()
}

#[test]
fn strings_are_bytes() {
    let body = prelude()
        + "  %c = call i64 @__twig_str_concat(i64 %a, i64 %b, i64 100)\n  \
           %p = inttoptr i64 %c to ptr\n  %n = load i64, ptr %p\n  \
           %d = getelementptr inbounds i8, ptr %p, i64 8\n  call void @__print_str(ptr %d, i64 %n)\n  \
           %i = call i64 @__twig_str_index(i64 %c, i64 1)\n  call void @__print_i64(i64 %i)\n  \
           %s = call i64 @__twig_str_slice(i64 %c, i64 0, i64 2)\n  \
           %e = call i64 @__twig_str_eq(i64 %s, i64 %a)\n  call void @__print_i64(i64 %e)\n  \
           %x = call i64 @__twig_str_cmp(i64 %b, i64 %a)\n  ret i64 %x";
    let ran = run(&main_with(STRINGS, &body));
    assert_eq!(ran.report.outcome, Outcome::Returned(-1i64 as u64));
    assert_eq!(ran.stdout, b"A\xff\x00\x0a255\n1\n");
}

#[test]
fn string_traps_flush_then_name_the_kind() {
    for (call, kind) in [
        ("call i64 @__twig_str_index(i64 %a, i64 2)", "Trap.Bounds"),
        ("call i64 @__twig_str_index(i64 %a, i64 -1)", "Trap.Bounds"),
        ("call i64 @__twig_str_slice(i64 %a, i64 1, i64 3)", "Trap.Bounds"),
        ("call i64 @__twig_str_concat(i64 %a, i64 %b, i64 3)", "Trap.Overflow"),
    ] {
        let body = prelude() + &format!("  call void @__print_i64(i64 7)\n  %r = {call}\n  ret i64 %r");
        let ran = run(&main_with(STRINGS, &body));
        assert_eq!(ran.report.outcome, Outcome::Aborted, "{call}");
        assert_eq!(ran.stdout, b"7\n");
        assert_eq!(ran.stderr, format!("trap: {kind}\n").into_bytes());
    }
}

/// A death loses what stdio still buffered; `write(2, …)` is not buffered.
#[test]
fn unflushed_output_is_lost_at_a_crash() {
    let top = "declare void @__print_i64(i64)\ndeclare void @llvm.trap()\ndeclare i32 @fflush(ptr)";
    let lost = run(&main_with(top, "  call void @__print_i64(i64 1)\n  call void @llvm.trap()\n  unreachable"));
    assert_eq!((lost.report.outcome, lost.stdout), (Outcome::Trapped, Vec::new()));
    let kept = run(&main_with(
        top,
        "  call void @__print_i64(i64 1)\n  %f = call i32 @fflush(ptr null)\n  call void @llvm.trap()\n  unreachable",
    ));
    assert_eq!((kept.report.outcome, kept.stdout), (Outcome::Trapped, b"1\n".to_vec()));
}

#[test]
fn past_a_buffer_of_unflushed_bytes_a_crash_is_unmodelled() {
    let top = "declare i32 @putchar(i32)\ndeclare void @llvm.trap()";
    let body = "  br label %h\nh:\n  br label %l\nl:\n  %i = phi i64 [ 0, %h ], [ %n, %l ]\n  \
                %r = call i32 @putchar(i32 65)\n  %n = add i64 %i, 1\n  %d = icmp eq i64 %n, 5000\n  \
                br i1 %d, label %e, label %l\ne:\n  call void @llvm.trap()\n  unreachable";
    assert!(matches!(outcome(top, body), Outcome::Unmodelled(_)));
}

#[test]
fn input() {
    let top = "declare void @__print_i64(i64)\ndeclare i64 @__twig_input_i64()\n\
               declare i64 @__twig_input_more()\ndeclare i64 @__twig_input_str()\ndeclare i32 @getchar()\n\
               declare void @__print_str(ptr, i64)";
    let body = "  %a = call i64 @__twig_input_i64()\n  call void @__print_i64(i64 %a)\n  \
                %m = call i64 @__twig_input_more()\n  call void @__print_i64(i64 %m)\n  \
                %s = call i64 @__twig_input_str()\n  %p = inttoptr i64 %s to ptr\n  %n = load i64, ptr %p\n  \
                %d = getelementptr inbounds i8, ptr %p, i64 8\n  call void @__print_str(ptr %d, i64 %n)\n  \
                %c = call i32 @getchar()\n  %w = sext i32 %c to i64\n  call void @__print_i64(i64 %w)\n  \
                %e = call i64 @__twig_input_i64()\n  ret i64 %e";
    let ran = run_with(&main_with(top, body), b"  -42xyz\nhi there\n", LIMITS);
    assert_eq!(ran.report.outcome, Outcome::Returned(0));
    assert_eq!(ran.stdout, b"-42\n1\nhi there-1\n");
}

#[test]
fn tagged_words() {
    let top = "declare void @__print_i64(i64)\ndeclare i64 @__dyn_box_int(i64)\ndeclare i64 @__dyn_nil()\n\
               declare i64 @__dyn_pair_new(i64, i64)\ndeclare i64 @__dyn_pair_first(i64)\n\
               declare i64 @__dyn_tag(i64)\ndeclare i64 @__dyn_is_pair(i64)\ndeclare i64 @__dyn_unbox_int(i64)";
    let body = "  %n = call i64 @__dyn_nil()\n  %a = call i64 @__dyn_box_int(i64 -7)\n  \
                %p = call i64 @__dyn_pair_new(i64 %a, i64 %n)\n  %t = call i64 @__dyn_tag(i64 %p)\n  \
                call void @__print_i64(i64 %t)\n  %f = call i64 @__dyn_pair_first(i64 %p)\n  \
                %u = call i64 @__dyn_unbox_int(i64 %f)\n  call void @__print_i64(i64 %u)\n  \
                %q = call i64 @__dyn_is_pair(i64 %a)\n  ret i64 %q";
    let ran = run(&main_with(top, body));
    assert_eq!(ran.report.outcome, Outcome::Returned(3));
    assert_eq!(ran.stdout, b"7\n-7\n");
    // `car` of a non-pair fails closed.
    let bad = outcome(top, "  %x = call i64 @__dyn_pair_first(i64 8)\n  ret i64 %x");
    assert_eq!(bad, Outcome::Aborted);
}

#[test]
fn limits_are_typed() {
    let spin = main_with("", "  br label %l\nl:\n  br label %l");
    assert_eq!(run(&spin).report.outcome, Outcome::Limit(Limit::Steps));
    let deep = main_with("define void @f() {\n  call void @f()\n  ret void\n}", "  call void @f()\n  ret i64 0");
    assert_eq!(run(&deep).report.outcome, Outcome::Limit(Limit::Frames));
    let big = main_with("", "  %p = alloca [10000000 x i64]\n  ret i64 0");
    assert_eq!(run(&big).report.outcome, Outcome::Limit(Limit::Memory));
    let global = main_with("@g = internal global [100000000 x i64] 0", "  ret i64 0");
    unmodelled(&global);
    // SM30: the heap this machine never collects is not the program's fault.
    let heap = main_with(
        "declare i64 @__twig_gc_alloc(i64)",
        "  br label %l\nl:\n  %p = call i64 @__twig_gc_alloc(i64 4096)\n  br label %l",
    );
    let roomy = Limits { steps: 1_000_000, ..LIMITS };
    assert_eq!(run_with(&heap, b"", roomy).report.outcome, Outcome::Unmodelled("no-gc".into()));
}
