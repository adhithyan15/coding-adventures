//! SM21 and SM22: every modelled instruction form has a test of its result,
//! with expectations from the LangRef, and the tested set is exactly
//! [`llvm_ir_machine::FORMS`].

mod common;

use std::collections::BTreeSet;

use common::*;
use llvm_ir_machine::{load, Outcome, FORMS};

/// (top of module, body of `@main`, what `main` returns)
type Case = (&'static str, &'static str, i64);

const MIN: i64 = i64::MIN;

const CASES: &[Case] = &[
    // Wrapping, at the declared width: no `nsw`, so no poison.
    ("", "  %a = add i64 9223372036854775807, 1\n  ret i64 %a", MIN),
    ("", "  %a = sub i64 -9223372036854775808, 1\n  ret i64 %a", i64::MAX),
    ("", "  %a = mul i8 16, 17\n  %w = zext i8 %a to i64\n  ret i64 %w", 16),
    // Signed and unsigned division differ on the same bits.
    ("", "  %a = sdiv i64 -7, 2\n  ret i64 %a", -3),
    ("", "  %a = udiv i64 -7, 2\n  ret i64 %a", 9223372036854775804),
    ("", "  %a = srem i64 -7, 2\n  ret i64 %a", -1),
    ("", "  %a = urem i64 -7, 10\n  ret i64 %a", 9),
    ("", "  %a = shl i64 1, 63\n  ret i64 %a", MIN),
    ("", "  %a = lshr i64 -1, 60\n  ret i64 %a", 15),
    ("", "  %a = ashr i64 -16, 2\n  ret i64 %a", -4),
    ("", "  %a = and i64 12, 10\n  ret i64 %a", 8),
    ("", "  %a = or i64 12, 10\n  ret i64 %a", 14),
    ("", "  %a = xor i64 12, -1\n  ret i64 %a", -13),
    // 1.5 + 2.25 = 3.75, read back as bits.
    ("", "  %a = fadd double 1.5e0, 2.25e0\n  %b = bitcast double %a to i64\n  ret i64 %b", 0x400E_0000_0000_0000),
    ("", "  %a = fsub double 0x8000000000000000, 0x0000000000000000\n  %b = bitcast double %a to i64\n  ret i64 %b", MIN),
    ("", "  %a = fmul double 2.0e0, 0x7FF0000000000000\n  %b = bitcast double %a to i64\n  ret i64 %b", 0x7FF0_0000_0000_0000),
    // 0/0 is x86-64's default NaN, sign bit set.
    ("", "  %a = fdiv double 0.0e0, 0.0e0\n  %b = bitcast double %a to i64\n  ret i64 %b", 0xFFF8_0000_0000_0000u64 as i64),
    // fmod keeps the dividend's sign: -7 rem 2 = -1.
    ("", "  %a = frem double -7.0e0, 2.0e0\n  %b = fptosi double %a to i64\n  ret i64 %b", -1),
    ("", "  %a = fneg double 0.0e0\n  %b = bitcast double %a to i64\n  ret i64 %b", MIN),
    ("", "  %c = icmp eq i64 5, 5\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = icmp ne i64 5, 5\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = icmp slt i64 -1, 0\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = icmp ult i64 -1, 0\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = icmp sle i64 0, 0\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = icmp ule i64 1, 0\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = icmp sgt i64 -1, 0\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = icmp ugt i64 -1, 0\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = icmp sge i8 -128, 127\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = icmp uge i8 -128, 127\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = fcmp oeq double 0.0e0, 0x8000000000000000\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    // `one` is ordered: NaN one NaN is false (LangRef; #23613).
    ("", "  %c = fcmp one double 0x7FF8000000000000, 0x7FF8000000000000\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = fcmp olt double 1.0e0, 2.0e0\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = fcmp ole double 0x7FF8000000000000, 2.0e0\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %c = fcmp ogt double 3.0e0, 2.0e0\n  %a = zext i1 %c to i64\n  ret i64 %a", 1),
    ("", "  %c = fcmp oge double 2.0e0, 0x7FF8000000000000\n  %a = zext i1 %c to i64\n  ret i64 %a", 0),
    ("", "  %t = trunc i64 511 to i8\n  %a = zext i8 %t to i64\n  ret i64 %a", 255),
    ("", "  %t = trunc i64 511 to i8\n  %a = sext i8 %t to i64\n  ret i64 %a", -1),
    // `i1` true sign-extends to all ones.
    ("", "  %t = trunc i64 1 to i1\n  %a = sext i1 %t to i64\n  ret i64 %a", -1),
    (
        "@g = internal global i64 41",
        "  %i = ptrtoint ptr @g to i64\n  %p = inttoptr i64 %i to ptr\n  %v = load i64, ptr %p\n  ret i64 %v",
        41,
    ),
    ("", "  %d = sitofp i64 -3 to double\n  %a = fptosi double %d to i64\n  ret i64 %a", -3),
    // Toward zero.
    ("", "  %a = fptosi double -2.9e0 to i64\n  ret i64 %a", -2),
    ("", "  %p = alloca i64\n  store i64 7, ptr %p\n  %v = load i64, ptr %p\n  ret i64 %v", 7),
    // Little-endian, element size 8.
    (
        "",
        "  %p = alloca [4 x i64]\n  %q = getelementptr i64, ptr %p, i64 3\n  store i64 258, ptr %q\n  \
         %r = getelementptr i8, ptr %p, i64 25\n  %b = load i8, ptr %r\n  %a = zext i8 %b to i64\n  ret i64 %a",
        1,
    ),
    // One past the end is in bounds; without `inbounds` anywhere is.
    (
        "",
        "  %p = alloca [4 x i8]\n  %e = getelementptr inbounds i8, ptr %p, i64 4\n  \
         %z = getelementptr i8, ptr %e, i64 -1\n  store i8 9, ptr %z\n  %b = load i8, ptr %z\n  \
         %a = zext i8 %b to i64\n  ret i64 %a",
        9,
    ),
    ("", "  %a = select i1 1, i64 10, i64 20\n  ret i64 %a", 10),
    (
        "define i64 @twice(i64 %n) {\n  %r = add i64 %n, %n\n  ret i64 %r\n}",
        "  %a = call i64 @twice(i64 21)\n  ret i64 %a",
        42,
    ),
    ("define void @nothing() {\n  ret void\n}", "  call void @nothing()\n  ret i64 3", 3),
    (
        "declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)",
        "  %p = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 9223372036854775807, i64 1)\n  \
         %f = extractvalue { i64, i1 } %p, 1\n  %w = zext i1 %f to i64\n  \
         %v = extractvalue { i64, i1 } %p, 0\n  %a = add i64 %v, %w\n  ret i64 %a",
        MIN + 1,
    ),
    ("", "  br label %next\nnext:\n  ret i64 4", 4),
    ("", "  br i1 0, label %a, label %b\na:\n  ret i64 1\nb:\n  ret i64 2", 2),
];

/// Swapping phis on a loop back edge, which needs a labelled predecessor.
const SWAP: &str = "  br label %head\nhead:\n  br label %loop\nloop:\n  \
     %x = phi i64 [ 1, %head ], [ %y, %loop ]\n  %y = phi i64 [ 2, %head ], [ %x, %loop ]\n  \
     %i = phi i64 [ 0, %head ], [ %i1, %loop ]\n  %i1 = add i64 %i, 1\n  \
     %done = icmp eq i64 %i1, 2\n  br i1 %done, label %out, label %loop\nout:\n  \
     %t = mul i64 %x, 10\n  %r = add i64 %t, %y\n  ret i64 %r";

#[test]
fn every_form_computes_what_the_langref_says() {
    for (top, body, want) in CASES.iter() {
        returns(top, body, *want);
    }
}

#[test]
fn phis_on_one_edge_are_a_parallel_copy() {
    // After one trip round: x = 2, y = 1.
    returns("", SWAP, 21);
}

#[test]
fn unreachable_is_a_form_and_reaching_it_is_ub() {
    let text = main_with("", "  unreachable");
    assert!(matches!(run(&text).report.outcome, Outcome::Ub(_)));
}

#[test]
fn the_tested_forms_are_the_committed_table() {
    let mut seen = BTreeSet::new();
    let texts = CASES.iter()
        .map(|(top, body, _)| main_with(top, body))
        .chain([main_with("", SWAP), main_with("", "  unreachable")]);
    for text in texts {
        seen.extend(load(&text).expect("loads").forms());
    }
    let table: BTreeSet<&str> = FORMS.iter().copied().collect();
    assert_eq!(table.len(), FORMS.len(), "a form is listed twice");
    assert_eq!(seen, table);
}
