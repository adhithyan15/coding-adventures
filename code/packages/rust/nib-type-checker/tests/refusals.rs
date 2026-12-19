//! The refusal table for issue #21481: every program the hostile Nib audit
//! found the checker accepting is a row, and each must be refused with a
//! clean `Err` that names the NIB00 rule (`nib.Exx-...`) it breaks.  A panic
//! on any row fails the test.  The positive controls beside it are near-miss
//! programs that MUST still be accepted, so the checker is not simply
//! refusing everything.
//!
//! Source of truth: `code/specs/NIB00-nib-language.md` (the refusal
//! catalogue).  Recursion and call depth (E15, E16) are tracked in #21425 and
//! #21454 and are not rows here.

use nib_type_checker::check_source;
use std::panic::catch_unwind;

/// Run the frontend on `src`; return `Err(first message)` for a refusal.
/// Panics are caught and reported as a failure of the row, never swallowed.
fn run(name: &str, src: &str) -> Result<(), String> {
    let source = src.to_string();
    let result = catch_unwind(move || check_source(&source))
        .unwrap_or_else(|_| panic!("row `{name}`: the checker PANICKED"));
    if result.ok {
        assert!(result.errors.is_empty(), "row `{name}`: ok with errors");
        Ok(())
    } else {
        Err(result
            .errors
            .first()
            .map(|e| e.message.clone())
            .unwrap_or_else(|| panic!("row `{name}`: refused with no diagnostic")))
    }
}

/// (row name, program, the NIB00 refusal id suffix it must be refused with)
const REFUSALS: &[(&str, &str, &str)] = &[
    ("return-bool-int", "fn f() -> bool { return 1; } fn main() -> u8 { return 0; }", "E05-return-type"),
    ("return-u4-from-u8", "fn f(x: u8) -> u4 { return x; } fn main() -> u8 { return 0; }", "E05-return-type"),
    ("return-void-value", "fn f() { return 3; } fn main() -> u8 { return 0; }", "E05-return-type"),
    ("return-u8-bool", "fn f() -> u8 { return true; } fn main() -> u8 { return 0; }", "E05-return-type"),
    ("main-no-return", "fn main() -> u8 { }", "E06-missing-return"),
    ("missing-return-one-branch", "fn f(a: u8) -> u8 { if a > 1 { return 1; } } fn main() -> u8 { return f(2); }", "E06-missing-return"),
    ("missing-return-for-only", "fn f() -> u8 { for i: u8 in 0..3 { return 1; } } fn main() -> u8 { return 0; }", "E06-missing-return"),
    ("missing-return-else-falls", "fn f(a: u8) -> u8 { if a > 1 { return 1; } else { let b: u8 = 2; } } fn main() -> u8 { return f(2); }", "E06-missing-return"),
    ("arity-too-few", "fn f(a: u8, b: u8) -> u8 { return a; } fn main() -> u8 { return f(1); }", "E07-arity"),
    ("arity-too-many", "fn f(a: u8) -> u8 { return a; } fn main() -> u8 { return f(1, 2); }", "E07-arity"),
    ("unknown-function", "fn main() -> u8 { return g(); }", "E10-unknown-function"),
    ("unknown-variable", "fn main() -> u8 { return y; }", "E09-unknown-name"),
    ("unknown-assign-target", "fn main() -> u8 { x = 1; return 0; }", "E09-unknown-name"),
    ("self-referential-let", "fn main() -> u8 { let x: u8 = x; return 0; }", "E09-unknown-name"),
    ("function-as-value", "fn f() -> u8 { return 1; } fn main() -> u8 { return f; }", "E09-unknown-name"),
    ("call-a-const", "const K: u8 = 1; fn main() -> u8 { return K(); }", "E10-unknown-function"),
    ("call-a-static", "static s: u8 = 1; fn main() -> u8 { return s(); }", "E10-unknown-function"),
    ("arg-u8-for-u4", "fn f(a: u4) -> u4 { return a; } fn main() -> u8 { let x: u8 = 1; let y: u4 = f(x); return 0; }", "E08-arg-type"),
    ("arg-int-for-bool", "fn f(a: bool) -> bool { return a; } fn main() -> u8 { let b: bool = f(1); return 0; }", "E08-arg-type"),
    ("cmp-u4-u8", "fn f(a: u4, b: u8) -> bool { return a < b; } fn main() -> u8 { return 0; }", "E02-type-mismatch"),
    ("let-bool-int", "fn main() -> u8 { let b: bool = 1; return 0; }", "E02-type-mismatch"),
    ("assign-bool-to-u8", "fn main() -> u8 { let a: u8 = 1; a = true; return 0; }", "E02-type-mismatch"),
    ("if-int-literal", "fn main() -> u8 { if 5 { return 1; } return 0; }", "E04-condition-not-bool"),
    ("if-int-var", "fn main() -> u8 { let x: u8 = 1; if x { return 1; } return 0; }", "E04-condition-not-bool"),
    ("not-int", "fn main() -> u8 { let x: u8 = 1; let b: bool = !x; return 0; }", "E03-operator-type"),
    ("int-and-int", "fn main() -> u8 { let a: u8 = 1; let b: u8 = 2; let c: bool = a && b; return 0; }", "E03-operator-type"),
    ("void-as-value", "fn g() { } fn main() -> u8 { let x: u8 = g(); return x; }", "E23-void-value"),
    ("u8-256", "fn main() -> u8 { let a: u8 = 256; return 0; }", "E01-literal-range"),
    ("u8-300", "fn main() -> u8 { let a: u8 = 300; return 0; }", "E01-literal-range"),
    ("return-300", "fn main() -> u8 { return 300; }", "E01-literal-range"),
    ("bcd-15", "fn main() -> u8 { let d: bcd = 15; return 0; }", "E01-literal-range"),
    ("bcd-10", "fn main() -> u8 { let d: bcd = 10; return 0; }", "E01-literal-range"),
    ("u4-16", "fn main() -> u8 { let a: u4 = 16; return 0; }", "E01-literal-range"),
    ("for-u4-0-16", "fn main() -> u8 { for i: u4 in 0..16 { } return 0; }", "E01-literal-range"),
    ("for-u8-0-256", "fn main() -> u8 { for i: u8 in 0..256 { } return 0; }", "E01-literal-range"),
    ("huge-literal", "fn main() -> u8 { let a: u8 = 99999999999999999999999; return 0; }", "E01-literal-range"),
    ("dup-fn", "fn f() { } fn f() { } fn main() -> u8 { return 0; }", "E11-duplicate-global"),
    ("dup-static", "static s: u8 = 1; static s: u8 = 2; fn main() -> u8 { return 0; }", "E11-duplicate-global"),
    ("dup-const-static", "const A: u8 = 1; static A: u8 = 2; fn main() -> u8 { return 0; }", "E11-duplicate-global"),
    ("dup-fn-const", "fn f() { } const f: u8 = 1; fn main() -> u8 { return 0; }", "E11-duplicate-global"),
    ("dup-main", "fn main() -> u8 { return 0; } fn main() -> u8 { return 1; }", "E11-duplicate-global"),
    ("dup-param", "fn f(a: u8, a: u8) -> u8 { return a; } fn main() -> u8 { return 0; }", "E12-duplicate-local"),
    ("dup-let", "fn main() -> u8 { let a: u8 = 1; let a: u8 = 2; return 0; }", "E12-duplicate-local"),
    ("let-same-as-param", "fn f(a: u8) -> u8 { let a: u8 = 1; return a; } fn main() -> u8 { return 0; }", "E12-duplicate-local"),
    ("let-same-as-for-var", "fn main() -> u8 { for i: u8 in 0..3 { let i: u8 = 9; } return 0; }", "E12-duplicate-local"),
    ("local-named-fn", "fn f() -> u8 { return 1; } fn main() -> u8 { let f: u8 = 2; return 0; }", "E12-duplicate-local"),
    ("assign-const", "const K: u8 = 1; fn main() -> u8 { K = 2; return 0; }", "E13-assign-const"),
    ("assign-loop-var", "fn main() -> u8 { for i: u8 in 0..3 { i = 1; } return 0; }", "E14-assign-loop-var"),
    ("bcd-sub", "fn main() -> u8 { let a: bcd = 5; let b: bcd = a - 1; return 0; }", "E03-operator-type"),
    ("bcd-wrap-add", "fn main() -> u8 { let a: bcd = 5; let b: bcd = a +% 1; return 0; }", "E03-operator-type"),
    ("bcd-and", "fn main() -> u8 { let a: bcd = 5; let b: bcd = a & 1; return 0; }", "E03-operator-type"),
    ("bcd-shift", "fn main() -> u8 { let a: bcd = 5; let b: bcd = a << 1; return 0; }", "E03-operator-type"),
    ("bcd-not", "fn main() -> u8 { let a: bcd = 5; let b: bcd = ~a; return 0; }", "E03-operator-type"),
    ("while", "fn main() -> u8 { let n: u8 = 0; while n < 3 { n = n + 1; } return n; }", "E25-not-in-v1"),
    ("mul", "fn main() -> u8 { return 2 * 3; }", "E25-not-in-v1"),
    ("div", "fn main() -> u8 { return 6 / 2; }", "E25-not-in-v1"),
    ("rem", "fn main() -> u8 { return 6 % 4; }", "E25-not-in-v1"),
    ("mul-in-const", "const K: u8 = 2 * 3; fn main() -> u8 { return K; }", "E25-not-in-v1"),
    ("block-comment", "fn main() -> u8 { /* note */ return 0; }", "E25-not-in-v1"),
    ("syntax-error-after-star", "fn main() -> u8 { return 2 *; }", "E25-not-in-v1"),
    ("let-mut", "fn main() -> u8 { let mut n: u8 = 0; return n; }", "E25-not-in-v1"),
    ("while-then-syntax-error", "fn main() { while }", "E25-not-in-v1"),
    ("star-in-unparsable-program", "fn main() -> u8 { return 2 * ; }", "E25-not-in-v1"),
    ("let-mut-unparsable", "fn main() -> u8 { let mut n: u8 = 0 return n; }", "E25-not-in-v1"),
    ("while-in-else-block", "fn main() -> u8 { if 1 == 1 { } else { while 1 == 1 { } } return 0; }", "E25-not-in-v1"),
    ("print", "fn main() -> u8 { print(1); return 0; }", "E10-unknown-function"),
    ("main-with-param", "fn main(x: u8) -> u8 { return x; }", "E21-main-signature"),
    ("empty-program", "", "E20-no-main"),
    ("no-main", "fn answer() -> u8 { return 42; }", "E20-no-main"),
    ("for-bound-param", "fn f(n: u8) -> u8 { for i: u8 in 0..n { } return 0; } fn main() -> u8 { return 0; }", "E18-for-bound-nonconst"),
    ("for-bound-let", "fn main() -> u8 { let n: u8 = 3; for i: u8 in 0..n { } return 0; }", "E18-for-bound-nonconst"),
    ("for-bound-static", "static s: u8 = 3; fn main() -> u8 { for i: u8 in 0..s { } return 0; }", "E18-for-bound-nonconst"),
    ("for-bound-call", "fn g() -> u8 { return 3; } fn main() -> u8 { for i: u8 in 0..g() { } return 0; }", "E18-for-bound-nonconst"),
    ("for-bound-loop-var", "fn main() -> u8 { for i: u8 in 0..3 { for j: u8 in 0..i { } } return 0; }", "E18-for-bound-nonconst"),
    ("for-bound-expr-with-let", "fn main() -> u8 { let n: u8 = 1; for i: u8 in 0..n + 2 { } return 0; }", "E18-for-bound-nonconst"),
    ("lex-dollar", "fn main() -> u8 { return $; }", "E26-syntax"),
    ("lex-nul", "fn main() -> u8 { return 0; }\0", "E26-syntax"),
    ("lex-nonascii", "fn main() -> u8 { let é: u8 = 1; return 0; }", "E26-syntax"),
    ("syntax-missing-semicolon", "fn main() -> u8 { let a: u8 = 1 return a; }", "E26-syntax"),
    ("while-as-name", "fn main() -> u8 { let while: u8 = 1; return 0; }", "E26-syntax"),
    ("lex-star-after-error", "fn main() -> u8 { return 2 * $; }", "E26-syntax"),
];

/// (row name, program) that must be ACCEPTED.
const ACCEPTED: &[(&str, &str)] = &[
    ("u4-literal-15", "fn main() -> u8 { let a: u4 = 15; return 0; }"),
    ("for-u4-0-15", "fn main() -> u8 { for i: u4 in 0..15 { } return 0; }"),
    ("for-u8-0-255", "fn main() -> u8 { for i: u8 in 0..255 { } return 0; }"),
    ("bcd-literal-9", "fn main() -> u8 { let d: bcd = 9; return 0; }"),
    ("u8-literal-255", "fn main() -> u8 { let a: u8 = 255; return 0; }"),
    ("typed-call", "fn f(a: u4, b: u8) -> u8 { return b; } fn main() -> u8 { let x: u4 = 1; return f(x, 2); }"),
    ("main-returns-on-every-branch", "fn main() -> u8 { let a: u8 = 1; if a > 0 { return 1; } else { return 2; } }"),
    ("nested-if-else-both-return", "fn f(a: u8) -> u8 { if a > 1 { if a > 2 { return 1; } else { return 2; } } else { return 3; } } fn main() -> u8 { return f(2); }"),
    ("dead-code-after-return", "fn main() -> u8 { return 1; let d: u8 = 2; }"),
    ("void-main", "fn main() { let a: u8 = 1; }"),
    ("void-main-bool-return", "fn main() -> bool { return true; }"),
    ("call-before-declaration", "fn main() -> u8 { return f(); } fn f() -> u8 { return 3; }"),
    ("const-bound", "const N: u8 = 3; fn main() -> u8 { for i: u8 in 0..N { } return 0; }"),
    ("const-expression-bound", "const N: u8 = 3; fn main() -> u8 { for i: u8 in 0..N + 1 { } return 0; }"),
    ("reversed-range", "fn main() -> u8 { let c: u8 = 7; for i: u8 in 5..3 { c = 0; } return c; }"),
    ("local-hides-static", "static s: u8 = 5; fn main() -> u8 { let s: u8 = 1; return s; }"),
    ("local-hides-const-and-assigns", "const K: u8 = 5; fn main() -> u8 { let K: u8 = 1; K = 2; return K; }"),
    ("param-hides-const", "const K: u8 = 5; fn f(K: u8) -> u8 { K = 2; return K; } fn main() -> u8 { return f(1); }"),
    ("for-var-hides-outer", "fn main() -> u8 { let i: u8 = 99; for i: u8 in 0..3 { } return i; }"),
    ("nested-for-same-var", "fn main() -> u8 { let c: u8 = 0; for i: u8 in 0..3 { for i: u8 in 0..4 { c = c + 1; } } return c; }"),
    ("same-name-in-sibling-blocks", "fn main() -> u8 { let a: u8 = 1; if a > 0 { let b: u8 = 1; } else { let b: u8 = 2; } if a > 0 { let b: u8 = 3; } return 0; }"),
    ("inner-let-hides-outer-let", "fn main() -> u8 { let a: u8 = 1; if a > 0 { let a: u8 = 2; } return a; }"),
    ("assign-static-and-param", "static s: u8 = 0; fn f(p: u8) -> u8 { p = 3; s = p; return s; } fn main() -> u8 { return f(1); }"),
    ("assign-after-shadowing-loop-var", "fn main() -> u8 { for i: u8 in 0..3 { let j: u8 = i; j = 1; } return 0; }"),
    ("let-mut-name", "fn main() -> u8 { let mut: u8 = 7; return mut; }"),
    ("shift-and-wrap", "fn main() -> u8 { let a: u8 = 1; let b: u8 = a << 2; let c: u8 = a +% 255; return c; }"),
    ("line-comment-with-star", "// 2 * 3 and while and / are fine in a comment\nfn main() -> u8 { return 0; }"),
    ("bcd-add-and-compare", "fn main() -> u8 { let a: bcd = 7; let b: bcd = 5; let s: bcd = a + b; if s < a { return 1; } return 0; }"),
    ("main-void-call-statement", "fn g() { } fn main() -> u8 { g(); return 0; }"),
    ("call-main-free-chain", "fn c() -> u8 { return 1; } fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }"),
];

fn statics(count: usize, ty: &str) -> String {
    let mut src = String::new();
    for i in 0..count {
        src.push_str(&format!("static s{i}: {ty} = 0; "));
    }
    src.push_str("fn main() -> u8 { return 0; }");
    src
}

/// Programs too long to write out: the RAM budget boundary (NIB00 N12:
/// u4 = 1 nibble, u8 = 2, bcd = 1, bool = 1; at most 256 nibbles = 128 bytes)
/// and the flood of duplicates.
fn generated_refusals() -> Vec<(String, String, &'static str)> {
    let mut rows = vec![
        // NIB00 E27: a million nested parentheses is the implementation
        // limit, not a syntax error (here 5,000 is far past the guard).
        (
            "nesting-limit".to_string(),
            format!(
                "fn main() -> u8 {{ return {}0{}; }}",
                "(".repeat(5000),
                ")".repeat(5000)
            ),
            "E27-limit",
        ),
        // The audit's "170 u8 statics" probe: 340 nibbles.
        (
            "static-ram-170-u8".to_string(),
            statics(170, "u8"),
            "E17-static-ram",
        ),
        // One u8 over: 258 nibbles.
        (
            "static-ram-129-u8".to_string(),
            statics(129, "u8"),
            "E17-static-ram",
        ),
        // One u4 over: 257 nibbles.
        (
            "static-ram-257-u4".to_string(),
            statics(257, "u4"),
            "E17-static-ram",
        ),
        (
            "static-ram-257-bool".to_string(),
            statics(257, "bool").replace("= 0;", "= false;"),
            "E17-static-ram",
        ),
    ];
    // 255 nibbles of u4 plus one u8 = 257.
    let mut mixed = String::new();
    for i in 0..255 {
        mixed.push_str(&format!("static a{i}: u4 = 0; "));
    }
    mixed.push_str("static big: u8 = 0; fn main() -> u8 { return 0; }");
    rows.push(("static-ram-mixed-257".to_string(), mixed, "E17-static-ram"));
    rows
}

fn generated_accepted() -> Vec<(String, String)> {
    let mut mixed = String::new();
    // 100 u8 (200) + 28 u4 (28) + 28 bcd (28) = exactly 256 nibbles.
    for i in 0..100 {
        mixed.push_str(&format!("static a{i}: u8 = 0; "));
    }
    for i in 0..28 {
        mixed.push_str(&format!("static b{i}: u4 = 0; static c{i}: bcd = 0; "));
    }
    mixed.push_str("fn main() -> u8 { return 0; }");
    vec![
        ("128-u8-statics".to_string(), statics(128, "u8")),
        ("256-u4-statics".to_string(), statics(256, "u4")),
        ("mixed-statics-exactly-256-nibbles".to_string(), mixed),
    ]
}

fn assert_refused_with(name: &str, src: &str, id: &str) {
    match run(name, src) {
        Ok(()) => panic!("row `{name}` was ACCEPTED but NIB00 refuses it as nib.{id}"),
        Err(message) => assert!(
            message.starts_with(&format!("nib.{id}")),
            "row `{name}`: expected nib.{id}, got: {message}"
        ),
    }
}

#[test]
fn every_audit_program_is_refused_with_its_nib00_rule() {
    for (name, src, id) in REFUSALS {
        assert_refused_with(name, src, id);
    }
    for (name, src, id) in generated_refusals() {
        assert_refused_with(&name, &src, id);
    }
}

#[test]
fn near_miss_programs_are_still_accepted() {
    for (name, src) in ACCEPTED {
        if let Err(message) = run(name, src) {
            panic!("row `{name}` must be ACCEPTED but was refused: {message}");
        }
    }
    for (name, src) in generated_accepted() {
        if let Err(message) = run(&name, &src) {
            panic!("row `{name}` must be ACCEPTED but was refused: {message}");
        }
    }
}

/// The audit's flood: 20,000 copies of one function must be refused as E11
/// without quadratic work.  A set makes it linear; the deadline is generous
/// (the parse dominates) but would be missed by an all-pairs comparison.
#[test]
fn twenty_thousand_duplicate_functions_are_refused_quickly() {
    let mut src = String::new();
    for _ in 0..20_000 {
        src.push_str("fn f() { } ");
    }
    src.push_str("fn main() -> u8 { return 0; }");
    let started = std::time::Instant::now();
    assert_refused_with("flood", &src, "E11-duplicate-global");
    let took = started.elapsed();
    assert!(took.as_secs() < 60, "the duplicate flood took {took:?}");
}

/// Garbage, truncated and adversarial text must come back as a value (an
/// `Err`-shaped result or an acceptance), never as a panic.
#[test]
fn hostile_inputs_never_panic() {
    let hostile = [
        "",
        "\u{feff}fn main() { }",
        "fn",
        "fn main(",
        "fn main() -> { }",
        "}}}}",
        "{{{{ while",
        "while while while",
        "let let let",
        "fn main() -> u8 { return 1 +; }",
        "fn main() -> u8 { return (((((((((((((((((((((((((((((1))))))))))))))))))))))))))))); }",
        "static a: u8 = a; static a: u8 = a;",
        "fn main() { for i: u8 in 0..0 { for i: u8 in 0..0 { i = 1; } } }",
        "fn main(a: u8, a: u8, a: u8) { }",
        "fn f() { return f(); } fn main() { f(); }",
        "const K: u8 = K;",
        "\0",
        "fn main() -> u8 { return 18446744073709551616; }",
    ];
    for src in hostile {
        let owned = src.to_string();
        let outcome = catch_unwind(move || check_source(&owned));
        assert!(outcome.is_ok(), "the checker panicked on {src:?}");
    }
}
