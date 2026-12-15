//! Positive tests: every worked-value table of NIB00, the N5/N6/N7 test
//! programs, the accepted-programs table, and Examples 1 to 5, each compared on
//! the full observable `(r, S)` of N11.

mod common;
use common::*;
use nib_semantics::{call, check, run, run_default, CallOutcome, Outcome, Ty, Value, DEFAULT_FUEL};

/// Evaluate `let r: T = EXPR; return ...` style rows: `T` and an expression
/// give a value in a `fn main() -> T` and the harness reads `r`.
fn typed(ty: &str, expr: &str) -> u8 {
    let (r, s) = run_full(&format!(
        "fn main() -> {ty} {{ let r: {ty} = {expr}; return r; }}"
    ));
    assert!(s.is_empty());
    r
}

// ---- N1: literal typing -----------------------------------------------------

#[test]
fn n1_worked_results() {
    // `x == 15 + 1` with x: u4 = 0: the MLS is u4, 15 + 1 = 0, so true.
    assert_eq!(
        run_body("let x: u4 = 0; if x == 15 + 1 { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("let x: u4 = 1; if x == 15 + 1 { return 1; } return 0;"),
        0
    );
    // `x + (15 + 1)`: u4 gives 5, u8 gives 21.
    assert_eq!(
        run_full("fn main() -> u4 { let x: u4 = 5; return x + (15 + 1); }").0,
        5
    );
    assert_eq!(run_body("let x: u8 = 5; return x + (15 + 1);"), 21);
    // `x < ~0`: u4 15 < 15 false; u8 15 < 255 true.
    assert_eq!(
        run_body("let x: u4 = 15; if x < ~0 { return 1; } return 0;"),
        0
    );
    assert_eq!(
        run_body("let x: u8 = 15; if x < ~0 { return 1; } return 0;"),
        1
    );
    // `x << 15` on u4 is 0; `x << 16` on u8 is 0.
    assert_eq!(
        run_body("let x: u4 = 9; let r: u4 = x << 15; if r == 0 { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("let x: u8 = 9; let r: u8 = x << 16; if r == 0 { return 1; } return 0;"),
        1
    );
    // `3 < 4` is compared as u8.
    assert_eq!(run_body("if 3 < 4 { return 1; } return 0;"), 1);
    // Let initialisers: expected type flows into the MLS.
    assert_eq!(typed("u8", "200 + 100"), 44);
    assert_eq!(typed("u4", "15 + 1"), 0);
    assert_eq!(typed("bcd", "7 + 5"), 2);
    assert_eq!(typed("u4", "~0"), 15);
    // `x + 1 + 2` with x: u4 = 15 is (15 + 1) + 2 = 2.
    assert_eq!(
        run_full("fn main() -> u4 { let x: u4 = 15; return x + 1 + 2; }").0,
        2
    );
}

// ---- N2: wrapping and saturating arithmetic --------------------------------

#[test]
fn n2_worked_values() {
    assert_eq!(typed("u4", "15 + 1"), 0);
    assert_eq!(typed("u4", "0 - 1"), 15);
    assert_eq!(typed("u8", "0 - 1"), 255);
    assert_eq!(typed("u8", "200 + 100"), 44);
    assert_eq!(typed("u4", "15 +% 15"), 14);
    assert_eq!(typed("u4", "15 +? 1"), 15);
    assert_eq!(typed("u8", "250 +? 10"), 255);
    assert_eq!(typed("u4", "7 +? 8"), 15);
    assert_eq!(typed("u8", "3 - 5"), 254);
}

// ---- N3: bcd ----------------------------------------------------------------

#[test]
fn n3_bcd() {
    assert_eq!(typed("bcd", "9 + 1"), 0);
    assert_eq!(typed("bcd", "7 + 5"), 2);
    assert_eq!(typed("bcd", "9 + 9"), 8);
    assert_eq!(typed("bcd", "9 +? 1"), 9);
    assert_eq!(typed("bcd", "7 +? 5"), 9);
    assert_eq!(typed("bcd", "4 +? 3"), 7);
    // Comparisons on bcd, with variables.
    assert_eq!(
        run_body("let a: bcd = 3; let b: bcd = 4; if a < b { if a != b { if b >= a { return 1; } } } return 0;"),
        1
    );
    // bcd through a variable, a parameter, a return and a static.
    let (r, s) = run_full(
        "static acc: bcd = 8; fn add(d: bcd) -> bcd { acc = acc + d; return acc; } \
         fn main() -> bcd { let x: bcd = 5; return add(x); }",
    );
    assert_eq!((r, s), (3, statics(&[("acc", 3)])));
    // A bcd never leaves 0..=9, whatever sequence of + and +? is run on it.
    for a in 0..=9u8 {
        for b in 0..=9u8 {
            let (r, _) = run_full(&format!(
                "fn main() -> bcd {{ let a: bcd = {a}; let b: bcd = {b}; let c: bcd = a + b; let d: bcd = c +? b; return d; }}"
            ));
            assert!(r <= 9);
            assert_eq!(r, (((a + b) % 10) + b).min(9));
        }
    }
}

// ---- N4: bitwise and shifts -------------------------------------------------

#[test]
fn n4_worked_values() {
    assert_eq!(typed("u4", "~5"), 10);
    assert_eq!(typed("u8", "~5"), 250);
    assert_eq!(typed("u8", "0xAB >> 4"), 10);
    assert_eq!(typed("u8", "1 << 7"), 128);
    assert_eq!(typed("u8", "1 << 8"), 0);
    assert_eq!(typed("u4", "15 >> 4"), 0);
    assert_eq!(typed("u4", "9 << 1"), 2);
    assert_eq!(typed("u8", "255 << 4"), 240);
    assert_eq!(typed("u4", "9 << 4"), 0);
    assert_eq!(typed("u4", "9 >> 15"), 0);
    // Bit operations on variables.
    assert_eq!(
        run_body("let a: u8 = 0xF0; let b: u8 = 0x3C; let x: u8 = a & b; let y: u8 = a | b; let z: u8 = a ^ b; if x == 0x30 { if y == 0xFC { if z == 0xCC { return 1; } } } return 0;"),
        1
    );
}

// ---- N5: logic, short-circuit ------------------------------------------------

const BUMP: &str = "static hits: u8 = 0; fn bump() -> bool { hits = hits + 1; return true; } ";

fn main_with(prelude: &str, b: &str) -> (u8, std::collections::BTreeMap<String, u8>) {
    run_full(&format!("{prelude}fn main() -> u8 {{ {b} }}"))
}

#[test]
fn n5_short_circuit() {
    assert_eq!(
        main_with(BUMP, "if false && bump() { return 9; } return hits;"),
        (0, statics(&[("hits", 0)]))
    );
    assert_eq!(
        main_with(BUMP, "if true || bump() { return hits; } return 9;"),
        (0, statics(&[("hits", 0)]))
    );
    assert_eq!(
        main_with(BUMP, "if true && bump() { return hits; } return 9;"),
        (1, statics(&[("hits", 1)]))
    );
    assert_eq!(
        main_with(BUMP, "if false || bump() { return hits; } return 9;"),
        (1, statics(&[("hits", 1)]))
    );
    // Longer chains: skipped operands stay skipped.
    assert_eq!(
        main_with(
            BUMP,
            "if false && bump() && bump() || false && bump() { return 9; } return hits;"
        ),
        (0, statics(&[("hits", 0)]))
    );
}

#[test]
fn n5_comparisons_and_logic() {
    // Comparisons are unsigned and give bool; bool values are first-class.
    let (r, _) = run_full(
        "fn gt(x: u8, y: u8) -> bool { return x > y; } \
         fn main() -> u8 { let b: bool = gt(200, 100); if b == true { if !gt(1, 2) { if (1 < 2) == (3 < 4) { return 1; } } } return 0; }",
    );
    assert_eq!(r, 1);
    // `!`, bool == / !=, a bool main.
    let (r, _) =
        run_full("fn main() -> bool { let a: bool = true; let b: bool = !a; return a != b; }");
    assert_eq!(r, 1);
    let (r, _) = run_full("fn main() -> bool { return false; }");
    assert_eq!(r, 0);
}

// ---- N6: precedence, parentheses, evaluation order ----------------------------

#[test]
fn n6_precedence() {
    // & | ^ bind tighter than + and shifts; shifts tighter than +.  Mixing
    // those levels without parentheses is E28 (N17 14b, see tests/n17.rs), so
    // the parse is observed here through the parenthesised spellings and through
    // the comparison levels, which may sit above any of them.
    assert_eq!(typed("u8", "1 + (6 & 3)"), 3);
    assert_eq!(typed("u8", "(6 & 3) + 1"), 3);
    assert_eq!(typed("u8", "1 + (1 << 2)"), 5);
    assert_eq!(typed("u8", "(1 << 2) + 1"), 5);
    assert_eq!(typed("u8", "(1 + 6) & 3"), 3);
    assert_eq!(typed("u8", "10 - 3 - 2"), 5); // left associative
    assert_eq!(typed("u8", "1 << 1 << 2"), 8);
    assert_eq!(typed("u8", "0xF0 & 0x3C | 0x01"), 0x31); // (a & b) | c
                                                         // Comparison below arithmetic, == below <, && below ==, || lowest.
    assert_eq!(
        run_body(
            "let a: u8 = 1; if a + 1 < 3 + 1 == true && a == 1 || false { return 1; } return 0;"
        ),
        1
    );
    assert_eq!(
        run_body("if true || false && false { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("if (true || false) && false { return 1; } return 0;"),
        0
    );
}

#[test]
fn n6_parentheses_have_the_value_of_the_inside() {
    // The first frontend kept only the first variable inside parentheses.
    assert_eq!(
        run_body("let a: u8 = 1; let b: u8 = 2; let c: u8 = 7; let d: u8 = (a + b) & c; return d;"),
        3
    );
    assert_eq!(
        run_body("let a: u8 = 1; let b: u8 = 6; let c: u8 = 3; let d: u8 = a + (b & c); return d;"),
        3
    );
    assert_eq!(
        run_body("let a: u8 = 7; let b: u8 = 3; let d: u8 = ~(a & b); return d;"),
        252
    );
    assert_eq!(
        run_body("let x: u8 = 4; if !(x == 4) { return 1; } return 0;"),
        0
    );
    assert_eq!(
        run_body("let a: u8 = 8; let b: u8 = 4; if a == (b + 4) { return 1; } return 0;"),
        1
    );
    assert_eq!(run_body("return (((((7)))));"), 7);
}

#[test]
fn n6_evaluation_order() {
    let a_minus_b = "static s: u8 = 0; fn a() -> u8 { s = s + 1; return s; } \
                     fn b() -> u8 { s = s + 10; return s; } \
                     fn main() -> u8 { return a() - b(); }";
    assert_eq!(run_full(a_minus_b), (246, statics(&[("s", 11)])));

    let left_read_first = "static s: u8 = 1; fn f() -> u8 { s = 10; return 5; } \
                           fn main() -> u8 { s = s + f(); return s; }";
    assert_eq!(run_full(left_read_first), (6, statics(&[("s", 6)])));

    let args_in_order = "static s: u8 = 1; fn f() -> u8 { s = 10; return 5; } \
                         fn g(a: u8, b: u8) -> u8 { return a - b; } \
                         fn main() -> u8 { return g(s, f()); }";
    assert_eq!(run_full(args_in_order), (252, statics(&[("s", 10)])));
}

// ---- N7: scope --------------------------------------------------------------

#[test]
fn n7_scope() {
    assert_eq!(
        run_body("let i: u8 = 99; for i: u8 in 0..3 { } return i;"),
        99
    );
    assert_eq!(
        run_body("let c: u8 = 0; for i: u8 in 0..3 { for i: u8 in 0..4 { c = c + 1; } } return c;"),
        12
    );
    // A local hides a static and leaves it untouched.
    assert_eq!(
        run_full("static s: u8 = 5; fn main() -> u8 { let s: u8 = 1; return s; }"),
        (1, statics(&[("s", 5)]))
    );
    // A local hides a const; an inner let hides an outer let for the inner block only.
    assert_eq!(
        run_full("const K: u8 = 5; fn main() -> u8 { let K: u8 = 1; return K; }"),
        (1, statics(&[]))
    );
    assert_eq!(
        run_body("let x: u8 = 1; if true { let x: u8 = 2; x = x + 1; } return x;"),
        1
    );
}

#[test]
fn n7_parameters_are_copies() {
    let (r, _) = run_full(
        "fn bump(a: u8) -> u8 { a = a + 1; return a; } \
         fn main() -> u8 { let v: u8 = 5; let w: u8 = bump(v); if v == 5 { return w; } return 0; }",
    );
    assert_eq!(r, 6);
}

#[test]
fn n7_globals_visible_everywhere_and_calls_before_declaration() {
    // A function may be called before it is declared; globals can be declared
    // after the functions that use them.
    let (r, s) = run_full(
        "fn main() -> u8 { bump(); bump(); return count + K; } \
         fn bump() { count = count + 1; } \
         static count: u8 = 0; const K: u8 = 40;",
    );
    assert_eq!((r, s), (42, statics(&[("count", 2)])));
}

// ---- N8: for loops ---------------------------------------------------------

#[test]
fn n8_for_loops() {
    // Half-open, empty and reversed ranges.
    assert_eq!(
        run_body("let c: u8 = 7; for i: u8 in 5..3 { c = 0; } return c;"),
        7
    );
    assert_eq!(
        run_body("let c: u8 = 7; for i: u8 in 3..3 { c = 0; } return c;"),
        7
    );
    assert_eq!(
        run_body("let c: u8 = 0; for i: u8 in 3..6 { c = c + i; } return c;"),
        12
    );
    // Const bounds, folded constant expressions, hex bounds.
    assert_eq!(
        run_full("const N: u8 = 4; fn main() -> u8 { let c: u8 = 0; for i: u8 in 1..N + 1 { c = c + 1; } return c; }").0,
        4
    );
    assert_eq!(
        run_body("let c: u8 = 0; for i: u8 in 0..0x10 { c = c + 1; } return c;"),
        16
    );
    // u4 and bcd loop variables keep their type; the greatest trip counts.
    assert_eq!(
        run_body("let c: u8 = 0; for i: u4 in 0..15 { c = c + 1; } return c;"),
        15
    );
    assert_eq!(
        run_body("let c: u8 = 0; for i: u8 in 0..255 { c = c + 1; } return c;"),
        255
    );
    assert_eq!(
        run_body("let c: u8 = 0; for i: bcd in 0..9 { c = c + 1; } return c;"),
        9
    );
    // The loop variable is read in the body and has the declared type.
    assert_eq!(
        run_body("let c: u8 = 0; for i: bcd in 0..9 { if i > 7 { c = c + 1; } } return c;"),
        1
    );
    // A return inside a loop leaves the function.
    assert_eq!(
        run_full("fn find() -> u8 { for i: u8 in 0..10 { if i == 4 { return i; } } return 99; } fn main() -> u8 { return find(); }").0,
        4
    );
    // The variable is fresh per loop: not visible, writes to others stay separate.
    assert_eq!(
        run_body("let t: u8 = 0; for i: u8 in 0..3 { let k: u8 = i + 1; t = t + k; } for i: u8 in 0..2 { let k: u8 = 10; t = t + k; } return t;"),
        26
    );
}

// ---- N9: statics and consts ------------------------------------------------

#[test]
fn n9_statics_and_consts() {
    // Declared widths: a u4 static initialised from a literal expression wraps
    // with the declared width.
    assert_eq!(
        run_full("static a: u4 = 15 + 1; static b: u8 = 200 + 100; static c: bcd = 7 + 5; static d: bool = true; fn main() -> u8 { return 0; }"),
        (0, statics(&[("a", 0), ("b", 44), ("c", 2), ("d", 1)]))
    );
    // Consts built from earlier consts; statics from consts.
    assert_eq!(
        run_full("const A: u8 = 3; const B: u8 = A + 4; static s: u8 = B + A; fn main() -> u8 { return s; }"),
        (10, statics(&[("s", 10)]))
    );
    // A static keeps its value across calls and is shared.
    assert_eq!(
        run_full("static n: u8 = 0; fn inc() { n = n + 1; } fn main() -> u8 { inc(); inc(); inc(); return n; }"),
        (3, statics(&[("n", 3)]))
    );
    // A static not reached by main still holds its initialiser.
    assert_eq!(
        run_full("static a: u8 = 9; static b: u4 = 3; fn main() -> u8 { return 1; }"),
        (1, statics(&[("a", 9), ("b", 3)]))
    );
}

// ---- N10: functions ---------------------------------------------------------

#[test]
fn n10_functions() {
    // Void calls as statements; non-void call as a statement discards the value.
    assert_eq!(
        run_full("static n: u8 = 0; fn inc() { n = n + 1; } fn two() -> u8 { inc(); return 2; } fn main() -> u8 { inc(); two(); return n; }"),
        (2, statics(&[("n", 2)]))
    );
    // Depth 2 is allowed and works.
    assert_eq!(
        run_full("fn c(x: u8) -> u8 { return x + 1; } fn b(x: u8) -> u8 { return c(x) + 1; } fn main() -> u8 { return b(1); }").0,
        3
    );
    // The same function many times, also twice in one expression.
    assert_eq!(
        run_full("fn d(x: u8) -> u8 { return x + x; } fn main() -> u8 { return d(d(1)) + d(2); }")
            .0,
        8
    );
    // if/else where both branches return needs no further return.
    assert_eq!(
        run_full("fn f(a: u8) -> u8 { if a > 1 { return 10; } else { return 20; } } fn main() -> u8 { return f(0) + f(5); }").0,
        30
    );
}

// ---- N11: the result of a run -------------------------------------------------

#[test]
fn n11_results() {
    // A void main returns 0; its effects are visible through the statics.
    let p = accept("static s: u8 = 0; fn main() { s = 7; }");
    match run(&p, 1000) {
        Outcome::Finished { r, statics } => {
            assert_eq!(r, val(Ty::U8, 0));
            assert_eq!(statics["s"], val(Ty::U8, 7));
        }
        Outcome::OutOfFuel => panic!(),
    }
    // main -> u4 / bcd / bool carry their types in `r`.
    let p = accept("fn main() -> u4 { return 15; }");
    assert!(matches!(run_default(&p), Outcome::Finished { r, .. } if r == val(Ty::U4, 15)));
    let p = accept("fn main() -> bcd { return 9; }");
    assert!(matches!(run_default(&p), Outcome::Finished { r, .. } if r == val(Ty::Bcd, 9)));
    let p = accept("fn main() -> bool { return true; }");
    assert!(matches!(run_default(&p), Outcome::Finished { r, .. } if r == val(Ty::Bool, 1)));
    // Introspection.
    let p = accept("static a: u8 = 0; const K: u4 = 1; fn f(x: u4, y: bool) -> bcd { return 1; } fn g() { } fn main() { }");
    assert_eq!(p.function_names(), vec!["f", "g", "main"]);
    assert_eq!(p.statics(), vec![("a", Ty::U8)]);
    assert_eq!(
        p.signature("f"),
        Some((vec![Ty::U4, Ty::Bool], Some(Ty::Bcd)))
    );
    assert_eq!(p.signature("g"), Some((vec![], None)));
    assert_eq!(p.signature("zzz"), None);
}

// ---- N16: fuel ------------------------------------------------------------------

const FIVE_LOOPS: &str = "static n: u8 = 0;
fn main() -> u8 {
    for a: u8 in 0..255 { for b: u8 in 0..255 { for c: u8 in 0..255 {
        for d: u8 in 0..255 { for e: u8 in 0..255 { n = n +% 1; } } } } }
    return n;
}";

#[test]
fn n16_not_finished() {
    let p = accept(FIVE_LOOPS);
    assert_eq!(run(&p, 1_000_000), Outcome::OutOfFuel);
    assert_eq!(run(&p, 0), Outcome::OutOfFuel);
    // The default budget is 10^9 and the verdict is the same.
    assert_eq!(DEFAULT_FUEL, 1_000_000_000);
    assert_eq!(run_default(&p), Outcome::OutOfFuel);
}

#[test]
fn n16_a_finishing_program_needs_far_fewer_than_ten_million_steps() {
    // Every corpus program must finish within 10^7 steps; check a loop-heavy one.
    let p = accept("fn main() -> u8 { let c: u8 = 0; for i: u8 in 0..255 { for j: u8 in 0..255 { c = c +% 1; } } return c; }");
    assert!(matches!(run(&p, 10_000_000), Outcome::Finished { .. }));
    // And that exact fuel boundary exists: one step less than needed gives OutOfFuel.
    let q = accept("fn main() -> u8 { return 1; }");
    let mut need = 0;
    while run(&q, need) == Outcome::OutOfFuel {
        need += 1;
    }
    assert!((2..10).contains(&need));
    assert!(matches!(run(&q, need), Outcome::Finished { .. }));
    assert_eq!(run(&q, need - 1), Outcome::OutOfFuel);
    // Running out of fuel during static initialisation is also OutOfFuel.
    let s = accept("static a: u8 = 1 + 2 + 3; fn main() -> u8 { return 0; }");
    assert_eq!(run(&s, 1), Outcome::OutOfFuel);
}

// ---- the accepted-programs table ------------------------------------------------

#[test]
fn accepted_programs_table() {
    assert_eq!(run_body("// caf\u{00e9}\nreturn 0;"), 0);
    assert_eq!(run_body("let mut: u8 = 7; return mut;"), 7);
    assert_eq!(run_body("return 007;"), 7);
    assert_eq!(run_body("return 0xAb;"), 171);
    assert_eq!(
        run_body("let x: u4 = 0; if x == 15 + 1 { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("let x: u4 = 15; if x < ~0 { return 1; } return 0;"),
        0
    );
    assert_eq!(
        run_body("let x: u8 = 15; if x < ~0 { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("let x: u4 = 9; let r: u4 = x << 15; if r == 0 { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("let i: u8 = 99; for i: u8 in 0..3 { } return i;"),
        99
    );
    assert_eq!(
        run_body("let c: u8 = 0; for i: u8 in 0..3 { for i: u8 in 0..4 { c = c + 1; } } return c;"),
        12
    );
    assert_eq!(
        run_body("let c: u8 = 7; for i: u8 in 5..3 { c = 0; } return c;"),
        7
    );
    // Dead code that checks is accepted and never runs.
    assert_eq!(run_body("return 1; let d: u8 = 2;"), 1);
    assert_eq!(
        run_full("static s: u8 = 5; fn main() -> u8 { let s: u8 = 1; return s; }"),
        (1, statics(&[("s", 5)]))
    );
    // 256 u4 statics, each 0.
    let mut src = String::new();
    let mut all = Vec::new();
    for i in 0..256 {
        src.push_str(&format!("static s{i}: u4 = 0;\n"));
        all.push(format!("s{i}"));
    }
    src.push_str("fn main() -> u8 { return 0; }");
    let (r, s) = run_full(&src);
    assert_eq!(r, 0);
    assert_eq!(s.len(), 256);
    assert!(s.values().all(|&v| v == 0));
    assert!(all.iter().all(|k| s.contains_key(k)));
    // A `for` bound built from a const and `~` (constant expression walk).
    assert_eq!(
        run_full("const K: u8 = 252; fn main() -> u8 { let c: u8 = 0; for i: u8 in ~K..K { c = c + 1; } return c; }").0,
        249
    );
    // `0x` followed by a letter beyond f is not hex; `007` has no octal meaning.
    assert_eq!(run_body("return 010;"), 10);
}

#[test]
fn accepted_boundaries() {
    // Largest literals per type.
    assert_eq!(
        run_body("let a: u4 = 15; let b: u8 = 255; let c: bcd = 9; return b;"),
        255
    );
    // CRLF line endings, tabs, a comment at the very end of the source.
    assert_eq!(
        run_full("fn main() -> u8 {\r\n\treturn 1; // end\r\n}// no newline").0,
        1
    );
}

// ---- Examples 1 to 5 --------------------------------------------------------

#[test]
fn example_1_bcd_digit_addition() {
    let src = "
// Decimal add of two digits (N3).
fn bcd_add(a: bcd, b: bcd) -> bcd {
    return a + b;
}

fn bcd_carry(a: bcd, b: bcd) -> bool {
    let s: bcd = a + b;
    return s < a;
}

fn main() -> u8 {
    let d: bcd = bcd_add(7, 5);
    if bcd_carry(7, 5) {
        if d == 2 {
            return 1;      // result: 1
        }
    }
    return 0;
}";
    assert_eq!(run_full(src), (1, statics(&[])));
}

#[test]
fn example_2_nibble_extraction() {
    // The spec's Example 2 (normative form, N17 14a): `hi`, `lo`, `widen`.
    let src = "
fn high_nibble(x: u8) -> u4 {
    return hi(x);
}
fn low_nibble(x: u8) -> u4 {
    return lo(x);
}
fn main() -> u8 {
    return widen(high_nibble(0xAB)) + widen(low_nibble(0xAB));
}";
    assert_eq!(run_full(src), (21, statics(&[])));
}

#[test]
fn example_2_nibble_extraction_0_2_0_form() {
    // The older shift-and-mask spelling gives the same result, r = 21.
    let src = "
fn high_nibble(x: u8) -> u8 { return (x & 0xF0) >> 4; }
fn low_nibble(x: u8) -> u8 { return x & 0x0F; }
fn main() -> u8 { return high_nibble(0xAB) + low_nibble(0xAB); }";
    assert_eq!(run_full(src), (21, statics(&[])));
}

#[test]
fn example_3_counting_loop() {
    let src = "
static total: u8 = 0;
fn sum_digits() {
    for i: u8 in 0..9 {
        total = total + i;
    }
}
fn main() -> u8 {
    sum_digits();
    return total;
}";
    assert_eq!(run_full(src), (36, statics(&[("total", 36)])));
}

#[test]
fn example_4_wrapping_counter() {
    let src = "
static counter: u4 = 0;
fn tick() {
    counter = counter +% 1;  // +% wraps modulo 16 (N2)
}
fn main() -> u4 {
    for cycle: u8 in 0..255 {   // 255 iterations; `cycle` is unused
        tick();
    }
    return counter;             // 255 mod 16 = 15
}";
    assert_eq!(run_full(src), (15, statics(&[("counter", 15)])));
}

#[test]
fn example_5_saturating_accumulator() {
    let src = "
static accumulator: bcd = 0;
fn add_clamped(delta: bcd) {
    accumulator = accumulator +? delta;  // +? clamps at 9, the bcd maximum
}
fn main() -> bcd {
    add_clamped(7);       // 0 +? 7 = 7
    add_clamped(5);       // 7 +? 5 = 12, clamped to 9
    return accumulator;
}";
    assert_eq!(run_full(src), (9, statics(&[("accumulator", 9)])));
}

// ---- the `call` entry point and Value ---------------------------------------

#[test]
fn call_entry_point() {
    let p = accept("static s: u8 = 3; fn add(a: u8, b: u8) -> u8 { s = a + b; return s; } fn v() { } fn main() { }");
    let ok = call(&p, "add", &[val(Ty::U8, 200), val(Ty::U8, 100)], 1000);
    assert_eq!(
        ok,
        CallOutcome::Returned {
            value: Some(val(Ty::U8, 44)),
            statics: [("s".to_string(), val(Ty::U8, 44))].into_iter().collect()
        }
    );
    assert!(matches!(
        call(&p, "v", &[], 100),
        CallOutcome::Returned { value: None, .. }
    ));
    assert!(matches!(
        call(&p, "nope", &[], 100),
        CallOutcome::BadCall(_)
    ));
    assert!(matches!(
        call(&p, "add", &[val(Ty::U8, 1)], 100),
        CallOutcome::BadCall(_)
    ));
    assert!(matches!(
        call(&p, "add", &[val(Ty::U4, 1), val(Ty::U8, 1)], 100),
        CallOutcome::BadCall(_)
    ));
    assert_eq!(
        call(&p, "add", &[val(Ty::U8, 1), val(Ty::U8, 1)], 0),
        CallOutcome::OutOfFuel
    );
    let q = accept("static s: u8 = 1 + 1 + 1; fn f() { } fn main() { }");
    assert_eq!(call(&q, "f", &[], 1), CallOutcome::OutOfFuel);
}

/// `call` starts anywhere, so it must not recurse through a long chain that
/// `main` never reaches (security review, MEDIUM).  `run` is protected by E16.
#[test]
fn call_refuses_a_deep_dead_chain() {
    // MAX_FUNCTIONS functions in all: a chain f0 -> f1 -> ... plus `main`.
    let n = nib_semantics::limits::MAX_FUNCTIONS - 1;
    let mut src = String::new();
    for i in 0..n - 1 {
        src.push_str(&format!("fn f{i}() -> u8 {{ return f{}(); }}\n", i + 1));
    }
    src.push_str(&format!("fn f{}() -> u8 {{ return 1; }}\n", n - 1));
    src.push_str("fn main() -> u8 { return 0; }");
    let p = accept(&src);
    // The chain's start, its second link, and a function two edges from the end.
    let t = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            assert!(matches!(
                call(&p, "f0", &[], 1_000_000),
                CallOutcome::BadCall(_)
            ));
            assert!(matches!(
                call(&p, "f1", &[], 1_000_000),
                CallOutcome::BadCall(_)
            ));
            let last = n - 1;
            // Depth exactly 2 (f{n-3} -> f{n-2} -> f{n-1}) is allowed.
            let ok = call(&p, &format!("f{}", last - 2), &[], 1_000_000);
            assert!(matches!(ok, CallOutcome::Returned { value: Some(v), .. } if v.n == 1));
            assert!(matches!(
                call(&p, &format!("f{}", last - 3), &[], 1_000_000),
                CallOutcome::BadCall(_)
            ));
            // `main` and `run` are unaffected.
            assert!(matches!(run(&p, 1000), Outcome::Finished { .. }));
        })
        .unwrap();
    t.join().expect("no stack overflow");
}

/// `Value`'s fields are public: `call` must not trust them.
#[test]
fn call_rejects_out_of_range_values() {
    let p = accept("fn sub(a: u4, b: u4) -> u4 { return a - b; } fn main() { }");
    for bad in [
        Value { ty: Ty::U4, n: 200 },
        Value { ty: Ty::U4, n: 16 },
        Value { ty: Ty::Bcd, n: 10 },
        Value { ty: Ty::Bool, n: 2 },
    ] {
        assert!(matches!(
            call(&p, "sub", &[bad, val(Ty::U4, 1)], 1000),
            CallOutcome::BadCall(_)
        ));
    }
    let q = accept("fn id(a: bcd) -> bcd { return a; } fn main() { }");
    assert!(matches!(
        call(&q, "id", &[Value { ty: Ty::Bcd, n: 10 }], 100),
        CallOutcome::BadCall(_)
    ));
    assert!(matches!(
        call(&q, "id", &[val(Ty::Bcd, 9)], 100),
        CallOutcome::Returned { .. }
    ));
}

#[test]
fn value_helpers() {
    assert_eq!(Value::new(Ty::U4, 16), None);
    assert_eq!(Value::new(Ty::Bcd, 10), None);
    assert_eq!(Value::new(Ty::Bool, 2), None);
    assert_eq!(Value::new(Ty::U8, 255).map(|v| v.n), Some(255));
    assert_eq!(val(Ty::Bool, 1).to_string(), "true");
    assert_eq!(val(Ty::Bool, 0).to_string(), "false");
    assert_eq!(val(Ty::U4, 7).to_string(), "7:u4");
    assert_eq!(val(Ty::Bcd, 9).to_string(), "9:bcd");
    assert_eq!(Ty::U8.name(), "u8");
    assert_eq!(Ty::Bool.max(), 1);
    assert_eq!(Ty::Bcd.max(), 9);
    assert_eq!(Ty::U4.max(), 15);
    // `check` is also reachable by name for a quick accept test.
    assert!(check("fn main() { }").is_ok());
}

// ---- long chains work (N16 minimums) ------------------------------------------

#[test]
fn guaranteed_minimums_are_accepted() {
    // 1024+ operators in one left-associative chain.
    let sum = format!("return 1{};", "+1".repeat(1500));
    assert_eq!(run_body(&sum), (1501 % 256) as u8);
    let var_sum = format!("let a: u8 = 1; return a{};", "+a".repeat(1500));
    assert_eq!(run_body(&var_sum), (1501 % 256) as u8);
    // A long && chain.
    let and = format!("if true{} {{ return 1; }} return 0;", "&&true".repeat(2000));
    assert_eq!(run_body(&and), 1);
    // Nesting of 64: parens, prefix operators, call args, and blocks together.
    let parens = format!("return {}5{};", "(".repeat(60), ")".repeat(60));
    assert_eq!(run_body(&parens), 5);
    let nots = format!("if {}true {{ return 1; }} return 0;", "!!".repeat(30));
    assert_eq!(run_body(&nots), 1);
    let blocks = format!("{} return 7; {}", "if true {".repeat(60), "}".repeat(60));
    assert_eq!(run_body(&format!("{blocks} return 0;")), 7);
    let calls = format!(
        "fn id(x: u8) -> u8 {{ return x; }} fn main() -> u8 {{ return {}3{}; }}",
        "id(".repeat(60),
        ")".repeat(60)
    );
    // depth 1 only: every id call is a sibling edge to the same function
    assert_eq!(run_full(&calls).0, 3);
    // 256 functions, 64 locals, 1024 statements, 64-character identifiers.
    let mut many = String::new();
    for i in 0..256 {
        many.push_str(&format!("fn f{i}() -> u8 {{ return {}; }}\n", i % 256));
    }
    many.push_str("fn main() -> u8 { return f255(); }");
    assert_eq!(run_full(&many).0, 255);
    let locals: String = (0..64).map(|i| format!("let v{i}: u8 = {i};")).collect();
    assert_eq!(run_body(&format!("{locals} return v63;")), 63);
    let stmts = "1;".repeat(1024);
    assert_eq!(run_body(&format!("{stmts} return 5;")), 5);
    let long = "a".repeat(64);
    assert_eq!(run_body(&format!("let {long}: u8 = 9; return {long};")), 9);
    // 256 consts and 256 statics.
    let mut g = String::new();
    for i in 0..256 {
        g.push_str(&format!(
            "const c{i}: u8 = {};\nstatic s{i}: u4 = 0;\n",
            i % 256
        ));
    }
    g.push_str("fn main() -> u8 { return c255; }");
    assert_eq!(run_full(&g).0, 255);
}
