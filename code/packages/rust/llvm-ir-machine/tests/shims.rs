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
}

/// `car` and `cdr` of a non-pair fail closed, in the words of
/// `dynval_runtime.c`'s `lispy_not_a_pair`.
#[test]
fn a_non_pair_is_refused_in_the_runtimes_words() {
    for (op, word, says) in [
        ("first", 8, "tag 0 (int)"),
        ("rest", 1, "tag 1 (nil)"),
        ("first", 2, "tag 2 (symbol)"),
        ("rest", 3, "tag 3 (#f)"),
        ("first", 5, "tag 5 (#t)"),
        ("rest", 4, "tag 4 (unused tag)"),
        ("first", 6, "tag 6 (unused tag)"),
    ] {
        let top = format!("declare i64 @__dyn_pair_{op}(i64)");
        let ran = run(&main_with(&top, &format!("  %x = call i64 @__dyn_pair_{op}(i64 {word})\n  ret i64 %x")));
        assert_eq!(ran.report.outcome, Outcome::Aborted, "{op} {word}");
        let want = format!("dyn_pair_{op}: argument with {says} is not a pair\n");
        assert_eq!(String::from_utf8_lossy(&ran.stderr), want);
    }
}

/// Filling a frame's registers is charged, so a call into a function with many
/// values costs more than one step.
#[test]
fn a_large_frame_is_charged_by_its_size() {
    let body: String = (0..6400).map(|i| format!("  %v{i} = add i64 1, 1\n")).collect();
    let big = format!("define void @f() {{\n  ret void\ndead:\n{body}  ret void\n}}");
    let ran = run(&main_with(&big, "  call void @f()\n  ret i64 0"));
    assert_eq!(ran.report.outcome, Outcome::Returned(0));
    // The call, the callee's `ret`, `main`'s `ret`, and 6400 / 64.
    assert_eq!(ran.report.steps, 103);
}

/// Only an integer or a double is an exit word.
#[test]
fn an_entry_returning_an_address_or_an_aggregate_is_unmodelled() {
    for text in [
        module("define ptr @main() {\n  %p = alloca i64\n  ret ptr %p\n}\n"),
        module(
            "declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)\ndefine { i64, i1 } @main() {\n  \
             %p = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 1, i64 1)\n  ret { i64, i1 } %p\n}\n",
        ),
    ] {
        assert!(matches!(run(&text).report.outcome, Outcome::Unmodelled(_)), "{text}");
    }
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
    // A heap that fills the ceiling has its own limit. This machine never
    // collects (SM30), so a program that only churns garbage ends here too.
    let heap = main_with(
        "declare i64 @__twig_gc_alloc(i64)",
        "  br label %l\nl:\n  %p = call i64 @__twig_gc_alloc(i64 4096)\n  br label %l",
    );
    let roomy = Limits { steps: 1_000_000, ..LIMITS };
    assert_eq!(run_with(&heap, b"", roomy).report.outcome, Outcome::Limit(Limit::Heap));
}

/// Only the heap ending is `Heap`: every other charge against the same ceiling
/// is `Memory` (SM30).
#[test]
fn only_a_heap_request_ends_in_the_heap_limit() {
    let roomy = Limits { steps: 1_000_000, ..LIMITS };
    let end = |text: &str, limits| run_with(text, b"", limits).report.outcome;
    // A heap block through each kind of shim path: raw, pair and string.
    for (declare, call) in [
        ("declare i64 @__twig_alloc_bytes(i64)", "%p = call i64 @__twig_alloc_bytes(i64 2097152)"),
        ("declare i64 @__twig_gc_alloc(i64)", "%p = call i64 @__twig_gc_alloc(i64 2097152)"),
    ] {
        let text = main_with(declare, &format!("  {call}\n  ret i64 0"));
        assert_eq!(end(&text, roomy), Outcome::Limit(Limit::Heap), "{call}");
    }
    // `alloca` in a loop, which a back end that leaks its slots would do.
    let leak = main_with("", "  br label %l\nl:\n  %p = alloca [4096 x i8]\n  br label %l");
    assert_eq!(end(&leak, roomy), Outcome::Limit(Limit::Memory));
    // A frame too large for the ceiling: 2000 registers.
    let values: String = (0..2000).map(|i| format!("  %v{i} = add i64 1, 1\n")).collect();
    let frame = main_with("", &format!("{values}  ret i64 0"));
    assert_eq!(end(&frame, Limits { memory: 32 << 10, ..roomy }), Outcome::Limit(Limit::Memory));
    assert_eq!(end(&frame, roomy), Outcome::Returned(0));
    // A global too large for the ceiling.
    let bytes = "a".repeat(20_000);
    let global = main_with(&format!("@g = internal global [20000 x i8] c\"{bytes}\""), "  ret i64 0");
    assert_eq!(end(&global, Limits { memory: 32 << 10, ..roomy }), Outcome::Limit(Limit::Memory));
    assert_eq!(end(&global, roomy), Outcome::Returned(0));
}

/// A format shorter than `%lld` is read only up to where it differs: it is a
/// format this machine does not model, not an out-of-bounds read.
#[test]
fn a_short_printf_format_is_unmodelled() {
    for (len, text) in [(3, "%d\\00"), (1, "\\00"), (3, "%s\\00")] {
        let top = format!("@f = private constant [{len} x i8] c\"{text}\"\ndeclare i32 @printf(ptr, ...)");
        let ran = run(&main_with(&top, "  %r = call i32 (ptr, ...) @printf(ptr @f, i64 1)\n  ret i64 0"));
        let what = "a printf format other than %lld".to_string();
        assert_eq!(ran.report.outcome, Outcome::Unmodelled(what), "{text}");
    }
}
