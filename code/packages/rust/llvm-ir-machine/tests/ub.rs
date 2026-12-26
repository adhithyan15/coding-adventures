//! SM29a, row by row: every condition LLVM calls undefined is a typed `Ub`
//! and every poison value faults where it is observed. Never a silent value.

mod common;

use common::*;
use llvm_ir_machine::{Outcome, Poison, UbKind};

use Poison::{FpToInt, InboundsGep, ShiftAmount, Uninitialised};

fn ub(top: &str, body: &str, want: UbKind) {
    assert_eq!(outcome(top, body), Outcome::Ub(want), "{body}");
}

const MIN: &str = "-9223372036854775808";

#[test]
fn division() {
    for op in ["udiv", "sdiv", "urem", "srem"] {
        ub("", &format!("  %q = {op} i64 1, 0\n  ret i64 %q"), UbKind::DivideByZero);
    }
    for op in ["sdiv", "srem"] {
        ub("", &format!("  %q = {op} i64 {MIN}, -1\n  ret i64 %q"), UbKind::DivideOverflow);
        ub("", &format!("  %q = {op} i8 -128, -1\n  %w = zext i8 %q to i64\n  ret i64 %w"), UbKind::DivideOverflow);
    }
    // Unsigned division by all ones is fine.
    returns("", &format!("  %q = udiv i64 {MIN}, -1\n  ret i64 %q"), 0);
    // An unused quotient still divides: the instruction itself is UB.
    ub("", "  %q = sdiv i64 1, 0\n  ret i64 0", UbKind::DivideByZero);
    let poison = "  %s = shl i64 1, 64\n";
    ub("", &format!("{poison}  %q = udiv i64 1, %s\n  ret i64 0"), UbKind::PoisonDivisor(ShiftAmount));
    ub("", &format!("{poison}  %q = sdiv i64 %s, -1\n  ret i64 0"), UbKind::PoisonDivisor(ShiftAmount));
}

#[test]
fn shifts_past_the_width_are_poison_and_poison_is_only_fatal_when_observed() {
    for op in ["shl", "lshr", "ashr"] {
        // Unused: no fault.
        returns("", &format!("  %s = {op} i64 1, 64\n  %t = add i64 %s, 1\n  ret i64 5"), 5);
        ub("", &format!("  %s = {op} i64 1, 64\n  %t = xor i64 %s, 1\n  ret i64 %t"), UbKind::PoisonReturn(ShiftAmount));
        ub(
            "",
            &format!("  %s = {op} i8 1, 8\n  %w = zext i8 %s to i64\n  ret i64 %w"),
            UbKind::PoisonReturn(ShiftAmount),
        );
    }
}

#[test]
fn every_observation_of_poison() {
    let s = "  %s = shl i64 1, 64\n";
    ub(
        "",
        &format!("{s}  %c = icmp eq i64 %s, 0\n  br i1 %c, label %a, label %a\na:\n  ret i64 0"),
        UbKind::PoisonBranch(ShiftAmount),
    );
    ub(
        "define void @f(i64 %x) {\n  ret void\n}",
        &format!("{s}  call void @f(i64 %s)\n  ret i64 0"),
        UbKind::PoisonArgument(ShiftAmount),
    );
    ub(
        "",
        &format!("{s}  %p = inttoptr i64 %s to ptr\n  %v = load i64, ptr %p\n  ret i64 0"),
        UbKind::PoisonPointer(ShiftAmount),
    );
    // Stored, then read back and returned; and stored, then read by output.
    ub(
        "",
        &format!("{s}  %m = alloca i64\n  store i64 %s, ptr %m\n  %v = load i64, ptr %m\n  ret i64 %v"),
        UbKind::PoisonReturn(ShiftAmount),
    );
    ub(
        "declare void @__print_str(ptr, i64)",
        &format!("{s}  %m = alloca i64\n  store i64 %s, ptr %m\n  call void @__print_str(ptr %m, i64 8)\n  ret i64 0"),
        UbKind::PoisonByte(ShiftAmount),
    );
    // A poison condition makes the whole select poison.
    ub(
        "",
        &format!("{s}  %c = trunc i64 %s to i1\n  %v = select i1 %c, i64 1, i64 2\n  ret i64 %v"),
        UbKind::PoisonReturn(ShiftAmount),
    );
}

#[test]
fn fptosi_out_of_range_is_poison() {
    for bad in ["0x7FF8000000000000", "0x7FF0000000000000", "0xFFF0000000000000", "0x43E0000000000000"] {
        ub("", &format!("  %v = fptosi double {bad} to i64\n  ret i64 %v"), UbKind::PoisonReturn(FpToInt));
    }
    // -2^63 is in range.
    returns("", "  %v = fptosi double 0xC3E0000000000000 to i64\n  ret i64 %v", i64::MIN);
}

#[test]
fn uninitialised_memory() {
    ub("", "  %p = alloca i64\n  %v = load i64, ptr %p\n  ret i64 %v", UbKind::PoisonReturn(Uninitialised));
    // One written byte of eight is not enough.
    ub(
        "",
        "  %p = alloca i64\n  store i8 1, ptr %p\n  %v = load i64, ptr %p\n  ret i64 %v",
        UbKind::PoisonReturn(Uninitialised),
    );
}

#[test]
fn bad_addresses() {
    let load = |p: &str| format!("{p}\n  %v = load i64, ptr %p\n  ret i64 %v");
    ub("", &load("  %p = inttoptr i64 0 to ptr"), UbKind::NullAccess);
    ub("", &load("  %p = inttoptr i64 1234567 to ptr"), UbKind::OutOfBounds);
    ub("", "  store i64 1, ptr null\n  ret i64 0", UbKind::NullAccess);
    // Past the end of the object the pointer came from, even though another
    // object follows.
    ub(
        "",
        "  %a = alloca i64\n  %b = alloca i64\n  %p = getelementptr i64, ptr %a, i64 4\n  \
         store i64 1, ptr %p\n  ret i64 0",
        UbKind::OutOfBounds,
    );
    ub("", &load("  %a = alloca [2 x i64]\n  %p = getelementptr i8, ptr %a, i64 -8"), UbKind::OutOfBounds);
    ub("", &load("  %a = alloca [2 x i64]\n  %p = getelementptr i8, ptr %a, i64 4"), UbKind::Misaligned);
    // A frame that has returned.
    ub(
        "define ptr @f() {\n  %a = alloca i64\n  store i64 1, ptr %a\n  ret ptr %a\n}",
        &load("  %p = call ptr @f()"),
        UbKind::UseAfterFree,
    );
    ub("@k = private constant i64 1", "  store i64 2, ptr @k\n  ret i64 0", UbKind::StoreToConstant);
}

#[test]
fn inbounds_that_leaves_the_object_is_poison_without_inbounds_it_is_not() {
    let body = |flag: &str, index: i64| {
        format!(
            "  %a = alloca [2 x i64]\n  %p = getelementptr {flag}i64, ptr %a, i64 {index}\n  \
             %i = ptrtoint ptr %p to i64\n  %z = and i64 %i, 0\n  ret i64 %z"
        )
    };
    returns("", &body("inbounds ", 2), 0);
    returns("", &body("", 3), 0);
    for index in [3, -1, i64::MAX] {
        ub("", &body("inbounds ", index), UbKind::PoisonReturn(InboundsGep));
    }
}

#[test]
fn control_flow() {
    ub("", "  unreachable", UbKind::Unreachable);
    ub("define void @f() noreturn {\n  ret void\n}", "  call void @f()\n  ret i64 0", UbKind::NoReturnReturned);
}

#[test]
fn printf_arguments_must_match_the_format() {
    ub(
        "declare i32 @printf(ptr, ...)\n@f = private constant [5 x i8] c\"%lld\\00\"",
        "  %r = call i32 (ptr, ...) @printf(ptr @f)\n  ret i64 0",
        UbKind::BadFormat,
    );
}

/// The word a pair accessor gets is program data. `-1` names a cell at the very
/// top of the address space, whose second field is past the end of it: C wraps
/// to address 0, and so does the machine, without overflowing on the way.
#[test]
fn a_pair_word_at_the_top_of_the_address_space() {
    let top = "declare i64 @__dyn_pair_first(i64)\ndeclare i64 @__dyn_pair_rest(i64)";
    ub(top, "  %x = call i64 @__dyn_pair_rest(i64 -1)\n  ret i64 %x", UbKind::NullAccess);
    ub(top, "  %x = call i64 @__dyn_pair_first(i64 -1)\n  ret i64 %x", UbKind::OutOfBounds);
}

/// An object sits at exactly its alignment, so bytes are never 8-aligned by
/// luck: an `i64` access to a `[N x i8]` is misaligned.
#[test]
fn an_i64_access_to_bytes_is_misaligned() {
    ub("", "  %p = alloca [16 x i8]\n  %v = load i64, ptr %p\n  ret i64 %v", UbKind::Misaligned);
    ub("", "  %p = alloca [16 x i8]\n  store i64 1, ptr %p\n  ret i64 0", UbKind::Misaligned);
    ub("@g = internal global [16 x i8] c\"0123456789abcdef\"", "  %v = load i64, ptr @g\n  ret i64 %v", UbKind::Misaligned);
    // The address really is odd, and an `i64` object is not 16-aligned.
    let low = |ty: &str, m: u32| {
        format!("  %p = alloca {ty}\n  %i = ptrtoint ptr %p to i64\n  %r = and i64 %i, {m}\n  ret i64 %r")
    };
    returns("", &low("[3 x i8]", 1), 1);
    returns("", &low("i16", 3), 2);
    returns("", &low("i64", 15), 8);
}

/// A stored pointer keeps its provenance: loaded back, it still may not reach
/// into a neighbour, until something else writes over its bytes.
#[test]
fn a_pointer_keeps_its_provenance_through_memory() {
    let prelude = "  %slot = alloca ptr\n  %a = alloca i64\n  %b = alloca i64\n  \
                   %ai = ptrtoint ptr %a to i64\n  %bi = ptrtoint ptr %b to i64\n  %d = sub i64 %bi, %ai\n  \
                   %q = getelementptr i8, ptr %a, i64 %d\n  store ptr %q, ptr %slot\n";
    ub(
        "",
        &format!("{prelude}  %r = load ptr, ptr %slot\n  store i64 1, ptr %r\n  ret i64 0"),
        UbKind::OutOfBounds,
    );
    // The same bytes written as an integer are a pointer without provenance.
    returns(
        "",
        &format!("{prelude}  store i64 %bi, ptr %slot\n  %r = load ptr, ptr %slot\n  store i64 1, ptr %r\n  ret i64 0"),
        0,
    );
    // And a returned frame stays dead through the round trip.
    ub(
        "define ptr @f() {\n  %a = alloca i64\n  ret ptr %a\n}",
        "  %slot = alloca ptr\n  %p = call ptr @f()\n  store ptr %p, ptr %slot\n  \
         %r = load ptr, ptr %slot\n  %v = load i64, ptr %r\n  ret i64 %v",
        UbKind::UseAfterFree,
    );
}

#[test]
fn printf_reads_the_width_it_names() {
    let top = "declare i32 @printf(ptr, ...)\n@f = private constant [5 x i8] c\"%lld\\00\"";
    for arg in ["i32 1", "i8 1", "double 1.0e0", "ptr @f"] {
        ub(top, &format!("  %r = call i32 (ptr, ...) @printf(ptr @f, {arg})\n  ret i64 0"), UbKind::BadFormat);
    }
    returns(top, "  %r = call i32 (ptr, ...) @printf(ptr @f, i64 1)\n  ret i64 0", 0);
}

/// A `void @main` leaves the process's exit status to whatever is in the
/// return register, so the machine does not answer 0 for it. Another `void`
/// entry is a plain function call.
#[test]
fn a_void_main_has_no_exit_status() {
    let text = module("define void @main() {\n  ret void\n}\n");
    assert_eq!(run(&text).report.outcome, Outcome::Ub(UbKind::NoExitStatus));
}
