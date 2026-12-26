//! SM06 against hostile operands: every library function is called with the
//! ends of each type's range, and whatever it does, it does as a typed outcome.
//!
//! The calls are built from [`SHIMS`] itself, so a new row is covered the day
//! it is added. Tests run in the dev profile, where an unchecked `+`, `-`, `*`
//! or `<<` on program data panics.

mod common;

use common::*;
use llvm_ir_machine::shims::SHIMS;
use llvm_ir_machine::{Limit, Limits, Outcome};

/// Globals whose addresses and contents are themselves extreme: string headers
/// that claim the largest and the most negative length.
const GLOBALS: &str = "@g = private constant { i64, [24 x i8] } { i64 24, [24 x i8] c\"0123456789abcdefghijklmn\" }, align 8\n\
@big = private constant { i64, [1 x i8] } { i64 9223372036854775807, [1 x i8] c\"x\" }, align 8\n\
@neg = private constant { i64, [1 x i8] } { i64 -9223372036854775808, [1 x i8] c\"x\" }, align 8\n\
@lld = private constant [5 x i8] c\"%lld\\00\"";

const PRELUDE: &str = "  %g = ptrtoint ptr @g to i64\n  %gp = or i64 %g, 7\n  \
  %big = ptrtoint ptr @big to i64\n  %neg = ptrtoint ptr @neg to i64\n  \
  %top = inttoptr i64 -1 to ptr\n  %half = inttoptr i64 -9223372036854775808 to ptr\n  \
  %end = getelementptr i8, ptr @g, i64 32\n";

/// The extreme values of one signature letter, as typed operands.
fn operands(letter: char) -> &'static [&'static str] {
    match letter {
        'l' => &[
            "i64 0",
            "i64 1",
            "i64 -1",
            "i64 -9",
            "i64 8",
            "i64 9223372036854775807",
            "i64 -9223372036854775808",
            "i64 4611686018427387904",
            "i64 %g",
            "i64 %gp",
            "i64 %big",
            "i64 %neg",
        ],
        'i' => &["i32 0", "i32 2", "i32 -1", "i32 2147483647", "i32 -2147483648"],
        'p' => &["ptr null", "ptr @g", "ptr @lld", "ptr %top", "ptr %half", "ptr %end"],
        'd' => &[
            "double 0x0000000000000000",
            "double 0x8000000000000000",
            "double 0x7FF8000000000000",
            "double 0x7FF0000000000000",
            "double 0xFFEFFFFFFFFFFFFF",
        ],
        other => panic!("no operands for `{other}`"),
    }
}

fn type_name(letter: char) -> &'static str {
    match letter {
        'v' => "void",
        'l' => "i64",
        'i' => "i32",
        'd' => "double",
        'p' => "ptr",
        'o' => "{ i64, i1 }",
        other => panic!("no type for `{other}`"),
    }
}

/// Every way to pick one operand for each parameter.
fn combinations(params: &[&'static [&'static str]]) -> Vec<Vec<&'static str>> {
    params.iter().fold(vec![Vec::new()], |rows, choices| {
        rows.iter()
            .flat_map(|row| choices.iter().map(move |c| row.iter().copied().chain([*c]).collect()))
            .collect()
    })
}

#[test]
fn no_shim_panics_on_extreme_operands() {
    for row in SHIMS {
        let noreturn = if row.signature.ends_with('!') { " noreturn" } else { "" };
        let (ret, rest) = row.signature.trim_end_matches('!').split_at(1);
        let ret = type_name(ret.chars().next().expect("a return letter"));
        let letters = rest.trim_matches(['(', ')']);
        let variadic = letters.ends_with('.');
        let letters = letters.trim_end_matches('.');
        let mut declared: Vec<&str> = letters.chars().map(type_name).collect();
        let mut params: Vec<_> = letters.chars().map(operands).collect();
        let mut call_type = String::new();
        if variadic {
            declared.push("...");
            call_type = format!(" ({})", declared.join(", "));
            params.push(operands('l'));
        }
        let top = format!("{GLOBALS}\ndeclare {ret} @{}({}){noreturn}", row.name, declared.join(", "));
        let dst = if ret == "void" { "" } else { "%r = " };
        for args in combinations(&params) {
            let call = format!("  {dst}call {ret}{call_type} @{}({})", row.name, args.join(", "));
            let text = main_with(&top, &format!("{PRELUDE}{call}\n  ret i64 0"));
            let outcome = run_with(&text, b"-9223372036854775808\n99999\n", LIMITS).report.outcome;
            assert!(
                !matches!(&outcome, Outcome::Unmodelled(w) if w.contains("shape")),
                "{call}: {outcome:?}"
            );
        }
    }
}

/// With budgets that stop nothing, a size the host cannot provide is still a
/// typed outcome and not an abort of the machine.
#[test]
fn an_impossible_allocation_is_a_limit_however_large_the_budget() {
    let limits = Limits { steps: u64::MAX, memory: u64::MAX, frames: 8 };
    for size in ["4611686018427387904", "9223372036854775807"] {
        let text = main_with(
            "declare i64 @__twig_alloc_bytes(i64)",
            &format!("  %p = call i64 @__twig_alloc_bytes(i64 {size})\n  ret i64 0"),
        );
        assert_eq!(run_with(&text, b"", limits).report.outcome, Outcome::Unmodelled("no-gc".into()), "{size}");
    }
    let text = main_with("", "  %p = alloca [4294967296 x i8]\n  ret i64 0");
    let small = Limits { memory: 1 << 20, ..limits };
    assert_eq!(run_with(&text, b"", small).report.outcome, Outcome::Limit(Limit::Memory));
}
