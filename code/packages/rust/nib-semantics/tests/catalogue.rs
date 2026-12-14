//! One negative test per example of the refusal catalogue of NIB00.
//!
//! Every example in the spec's catalogue table is encoded here with its exact
//! id.  A program starting with `fn`, `static` or `const` is complete (`F`);
//! any other example is the body of `fn main() -> u8 { BODY }` (`B`).  Rows and
//! examples tagged "(if 14a accepted)" or "(if 14b accepted)" depend on N17 and
//! are not implemented (see the crate docs); a test pins that they are *not*
//! treated as refusals of those ids today.

mod common;
use common::*;
use nib_semantics::RefusalId::{self, *};
use nib_semantics::{check, check_bytes};

enum S {
    /// Body of `fn main() -> u8 { ... }`.
    B(&'static str),
    /// A complete program.
    F(&'static str),
}

fn text(s: &S) -> String {
    match s {
        S::B(b) => body(b),
        S::F(f) => f.to_string(),
    }
}

fn expect_all(id: RefusalId, cases: &[S]) {
    for c in cases {
        let src = text(c);
        let got = check(&src).map(|_| ()).map_err(|r| r.id);
        assert_eq!(got, Err(id), "wrong id for:\n{src}");
    }
}

#[test]
fn e01_literal_range() {
    expect_all(
        E01LiteralRange,
        &[
            S::B("let a: u8 = 300; return 0;"),
            S::B("let a: u4 = 16; return 0;"),
            S::B("let d: bcd = 10; return 0;"),
            S::B("if 256 > 255 { return 1; } return 0;"),
            S::B("for i: u8 in 0..256 { } return 0;"),
            S::B("return 300;"),
            S::B("let x: u4 = 0; if x == 16 { return 1; } return 0;"),
            S::B("let x: u4 = 1; let y: u4 = x << 16; return 0;"),
            S::B("let a: u4 = 16 + 0; return 0;"),
            S::B("let a: u8 = 99999999999999999999999; return 0;"),
            // Beyond u64 as well: the value saturates and is still E01.
            S::B("let a: u8 = 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFF; return 0;"),
            // N1 table: the other rows of E01.
            S::B("let a: u4 = 16; return 0;"),
            S::B("for i: u4 in 0..16 { } return 0;"),
            S::B("let b: bcd = 15; return 0;"),
            // The sibling takes the type: 256 does not fit a u8 operand.
            S::B("let x: u8 = 1; let y: u8 = x + 256; return 0;"),
        ],
    );
}

#[test]
fn e02_type_mismatch() {
    expect_all(
        E02TypeMismatch,
        &[
            S::B("let a: u4 = 1; let b: u8 = 2; let c: u8 = a + b; return 0;"),
            S::B("let b: bool = 1; return 0;"),
            S::B("let a: u8 = 1; a = true; return 0;"),
            S::F("const K: u8 = true; fn main() -> u8 { return 0; }"),
            S::F("static s: bool = 1; fn main() -> u8 { return 0; }"),
            S::B("let u: u8 = 1; let w: u4 = u; return 0;"),
            S::F("fn f(a: u4, b: u8) -> bool { return a < b; } fn main() -> u8 { return 0; }"),
            S::B("let a: u8 = 1; let b: bool = a == true; return 0;"),
            S::B("for i: u8 in 0..true { } return 0;"),
            S::B("let t: bool = true; if t == 1 { return 1; } return 0;"),
            // N1 derived table.
            S::B("let b: bool = 1 + 1; return 0;"),
        ],
    );
}

#[test]
fn e03_operator_type() {
    expect_all(
        E03OperatorType,
        &[
            S::B("let a: bcd = 5; let b: bcd = a - 1; return 0;"),
            S::B("let a: bcd = 5; let b: bcd = a +% 1; return 0;"),
            S::B("let a: bcd = 5; let b: bcd = a & 1; return 0;"),
            S::B("let a: bcd = 5; let b: bcd = a << 1; return 0;"),
            S::B("let a: bcd = 5; let b: bcd = ~a; return 0;"),
            S::B("let x: u8 = 1; let b: bool = !x; return 0;"),
            S::B("let b: bool = !5; return 0;"),
            S::B("let t: bool = true; let u: bool = t & t; return 0;"),
            S::B("let a: u8 = 1; let b: u8 = 2; let c: bool = a && b; return 0;"),
            S::B("if 1 && true { return 1; } return 0;"),
            S::B("let t: bool = true; let u: bool = t < t; return 0;"),
            S::B("let t: bool = true; let u: u8 = t + 1; return 0;"),
            S::B("let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: bool = a < b < c; return 0;"),
            // N1 table: `~` on a literal typed bcd.
            S::B("let b: bcd = ~0; return 0;"),
            // The other bcd operators, `|`, `^`, `>>`, and `||` on numbers.
            S::B("let a: bcd = 5; let b: bcd = a | 1; return 0;"),
            S::B("let a: bcd = 5; let b: bcd = a ^ 1; return 0;"),
            S::B("let a: bcd = 5; let b: bcd = a >> 1; return 0;"),
            S::B("let a: u8 = 1; let b: bool = a || true; return 0;"),
            S::B("let t: bool = true; let u: bool = t << t; return 0;"),
            S::B("let t: bool = true; let u: bool = ~t; return 0;"),
            // A literal-only expression on bcd uses a forbidden operator.
            S::B("let b: bcd = 7 - 5; return 0;"),
            S::B("let b: bcd = 7 & 5; return 0;"),
        ],
    );
}

#[test]
fn e04_condition_not_bool() {
    expect_all(
        E04ConditionNotBool,
        &[
            S::B("if 5 { return 1; } return 0;"),
            S::B("let x: u8 = 1; if x { return 1; } return 0;"),
            S::B("if 1 + 1 { return 1; } return 0;"),
        ],
    );
}

#[test]
fn e05_return_type() {
    expect_all(
        E05ReturnType,
        &[
            S::F("fn f() -> bool { return 1; } fn main() -> u8 { return 0; }"),
            S::F("fn f(x: u8) -> u4 { return x; } fn main() -> u8 { return 0; }"),
            S::F("fn f() { return 3; } fn main() -> u8 { return 0; }"),
            S::F("fn f() -> u8 { return true; } fn main() -> u8 { return 0; }"),
            // N1: a literal returned from a void function is E05, not E01.
            S::F("fn f() { return 300; } fn main() -> u8 { return 0; }"),
            // A non-literal returned from a void function.
            S::F("fn f() { let x: u8 = 1; return x; } fn main() -> u8 { return 0; }"),
        ],
    );
}

#[test]
fn e06_missing_return() {
    expect_all(
        E06MissingReturn,
        &[
            S::F("fn main() -> u8 { }"),
            S::F("fn f(a: u8) -> u8 { if a > 1 { return 1; } } fn main() -> u8 { return f(2); }"),
            S::F("fn f() -> u8 { for i: u8 in 0..3 { return 1; } } fn main() -> u8 { return 0; }"),
            // if/else where only one branch returns.
            S::F("fn f(a: u8) -> u8 { if a > 1 { return 1; } else { } } fn main() -> u8 { return 0; }"),
        ],
    );
}

#[test]
fn e07_arity() {
    expect_all(
        E07Arity,
        &[
            S::F("fn f(a: u8, b: u8) -> u8 { return a; } fn main() -> u8 { return f(1); }"),
            S::F("fn f(a: u8) -> u8 { return a; } fn main() -> u8 { return f(1, 2); }"),
            S::F("fn f() -> u8 { return 1; } fn main() -> u8 { return f(1); }"),
        ],
    );
}

#[test]
fn e08_arg_type() {
    expect_all(
        E08ArgType,
        &[
            S::F("fn f(a: u4) -> u4 { return a; } fn main() -> u8 { let x: u8 = 1; let y: u4 = f(x); return 0; }"),
            S::F("fn f(a: bool) -> bool { return a; } fn main() -> u8 { let b: bool = f(1); return 0; }"),
            // N1 derived: a literal where a bool parameter is declared.
            S::F("fn f(a: bool) { } fn main() -> u8 { f(1); return 0; }"),
        ],
    );
}

#[test]
fn e09_unknown_name() {
    expect_all(
        E09UnknownName,
        &[
            S::B("return y;"),
            S::B("x = 1; return 0;"),
            S::B("let x: u8 = x; return 0;"),
            S::F("fn f() -> u8 { return 1; } fn main() -> u8 { return f; }"),
            S::F("fn f() -> u8 { return 1; } fn main() -> u8 { f = 1; return 0; }"),
            // A `for` variable is not visible after the loop (N7).
            S::B("for i: u8 in 0..3 { } return i;"),
            // A `let` of an inner block is not visible after it.
            S::B("if true { let z: u8 = 1; } return z;"),
        ],
    );
}

#[test]
fn e10_unknown_function() {
    expect_all(
        E10UnknownFunction,
        &[
            S::B("return g();"),
            S::B("print(1); return 0;"),
            S::F("const K: u8 = 1; fn main() -> u8 { return K(); }"),
            S::F("static s: u8 = 1; fn main() -> u8 { return s(); }"),
            // 14a is not implemented: `lo` is an ordinary unknown function.
            S::B("let a: u4 = lo(0xAB); return 0;"),
        ],
    );
}

#[test]
fn e11_duplicate_global() {
    expect_all(
        E11DuplicateGlobal,
        &[
            S::F("fn f() { } fn f() { } fn main() -> u8 { return 0; }"),
            S::F("const A: u8 = 1; static A: u8 = 2; fn main() -> u8 { return 0; }"),
            S::F("static s: u8 = 1; static s: u8 = 2; fn main() -> u8 { return 0; }"),
            S::F("fn f() { } const f: u8 = 1; fn main() -> u8 { return 0; }"),
            S::F("fn main() -> u8 { return 0; } fn main() -> u8 { return 1; }"),
        ],
    );
}

#[test]
fn e12_duplicate_local() {
    expect_all(
        E12DuplicateLocal,
        &[
            S::B("let a: u8 = 1; let a: u8 = 2; return 0;"),
            S::F("fn f(a: u8, a: u8) -> u8 { return a; } fn main() -> u8 { return 0; }"),
            S::F("fn f(a: u8) -> u8 { let a: u8 = 1; return a; } fn main() -> u8 { return 0; }"),
            S::B("for i: u8 in 0..3 { let i: u8 = 9; } return 0;"),
            S::F("fn f() -> u8 { return 1; } fn main() -> u8 { let f: u8 = 2; return 0; }"),
            S::F("fn g() -> u8 { return 1; } fn f(g: u8) -> u8 { return g; } fn main() -> u8 { return 0; }"),
            // A `for` variable named like a function, even one declared later.
            S::F("fn main() -> u8 { for g: u8 in 0..3 { } return 0; } fn g() { }"),
        ],
    );
}

#[test]
fn e13_assign_const() {
    expect_all(
        E13AssignConst,
        &[S::F(
            "const K: u8 = 1; fn main() -> u8 { K = 2; return 0; }",
        )],
    );
}

#[test]
fn e14_assign_loop_var() {
    expect_all(
        E14AssignLoopVar,
        &[S::B("for i: u8 in 0..3 { i = 1; } return 0;")],
    );
}

#[test]
fn e15_recursion() {
    expect_all(
        E15Recursion,
        &[
            S::F("fn f(n: u8) -> u8 { return f(n - 1); } fn main() -> u8 { return 0; }"),
            S::F("fn a() -> u8 { return b(); } fn b() -> u8 { return a(); } fn main() -> u8 { return 0; }"),
            S::F("fn f() -> u8 { return f(); } fn main() -> u8 { return f(); }"),
            // A cycle in dead code still counts (N10).
            S::F("fn f() -> u8 { if false { return f(); } return 1; } fn main() -> u8 { return 0; }"),
        ],
    );
}

#[test]
fn e16_call_depth() {
    expect_all(
        E16CallDepth,
        &[S::F(
            "fn d() -> u8 { return 1; } fn c() -> u8 { return d(); } \
             fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }",
        )],
    );
    // The accepted boundary: depth 2.
    accept(
        "fn c() -> u8 { return 1; } fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }",
    );
    // A deep chain that `main` never reaches is not counted (N10).
    accept(
        "fn d() -> u8 { return 1; } fn c() -> u8 { return d(); } fn b() -> u8 { return c(); } \
         fn a() -> u8 { return b(); } fn main() -> u8 { return 0; }",
    );
}

#[test]
fn e17_static_ram() {
    let mut over = String::new();
    for i in 0..=128 {
        over.push_str(&format!("static s{i}: u8 = 0;\n"));
    }
    over.push_str("fn main() -> u8 { return 0; }");
    assert_eq!(refusal_of(&over), E17StaticRam);

    // Boundary: exactly 128 u8 statics, and exactly 256 u4 statics, are fine.
    let mut u8s = String::new();
    for i in 0..128 {
        u8s.push_str(&format!("static s{i}: u8 = 0;\n"));
    }
    u8s.push_str("fn main() -> u8 { return 0; }");
    accept(&u8s);
    let mut u4s = String::new();
    for i in 0..256 {
        u4s.push_str(&format!("static s{i}: u4 = 0;\n"));
    }
    u4s.push_str("fn main() -> u8 { return 0; }");
    accept(&u4s);
    // 257 u4 statics are one nibble too many.
    u4s.insert_str(0, "static extra: bool = false;\n");
    assert_eq!(refusal_of(&u4s), E17StaticRam);
    // Consts are free.
    let mut consts = String::new();
    for i in 0..300 {
        consts.push_str(&format!("const c{i}: u8 = 0;\n"));
    }
    consts.push_str("fn main() -> u8 { return 0; }");
    accept(&consts);
}

#[test]
fn e18_for_bound_nonconst() {
    expect_all(
        E18ForBoundNonconst,
        &[
            S::B("let n: u8 = 3; for i: u8 in 0..n { } return 0;"),
            S::F("static s: u8 = 3; fn main() -> u8 { for i: u8 in 0..s { } return 0; }"),
            S::F("fn f(n: u8) -> u8 { for i: u8 in 0..n { } return 0; } fn main() -> u8 { return 0; }"),
            S::F("fn g() -> u8 { return 3; } fn main() -> u8 { for i: u8 in 0..g() { } return 0; }"),
            S::B("for i: u8 in 0..3 { for j: u8 in 0..i { } } return 0;"),
            // The lower bound too.
            S::B("let n: u8 = 3; for i: u8 in n..9 { } return 0;"),
        ],
    );
}

#[test]
fn e19_for_var_type() {
    expect_all(
        E19ForVarType,
        &[S::B("for i: bool in false..true { } return 0;")],
    );
}

#[test]
fn e20_no_main() {
    expect_all(
        E20NoMain,
        &[
            S::F("fn answer() -> u8 { return 42; }"),
            S::F(""),
            S::F("// only a comment\n"),
            S::F("static s: u8 = 0;"),
        ],
    );
}

#[test]
fn e21_main_signature() {
    expect_all(
        E21MainSignature,
        &[S::F("fn main(x: u8) -> u8 { return x; }")],
    );
}

#[test]
fn e22_call_main() {
    expect_all(
        E22CallMain,
        &[
            S::F("fn main() -> u8 { return main(); }"),
            S::F("fn f() -> u8 { return main(); } fn main() -> u8 { return 0; }"),
            S::F("fn main() { main(); }"),
        ],
    );
}

#[test]
fn e23_void_value() {
    expect_all(
        E23VoidValue,
        &[
            S::F("fn g() { } fn main() -> u8 { let x: u8 = g(); return x; }"),
            S::F("fn g() { } fn h(a: u8) -> u8 { return a; } fn main() -> u8 { return h(g()); }"),
            S::F("fn g() { } fn f() -> u8 { return g(); } fn main() -> u8 { return 0; }"),
            S::F("fn g() { } fn main() -> u8 { let x: u8 = g() + 1; return x; }"),
            // Also as the left operand, a condition, and `return g();` in a void fn.
            S::F("fn g() { } fn main() -> u8 { let x: u8 = 1 + g(); return x; }"),
            S::F("fn g() { } fn main() -> u8 { if g() { } return 0; }"),
            S::F("fn g() { } fn f() { return g(); } fn main() -> u8 { return 0; }"),
            S::F("fn g() { } fn main() -> u8 { let b: bool = !g(); return 0; }"),
            // NIB00 0.2.3: a parenthesised void call is no longer a statement.
            S::F("fn g() { } fn main() -> u8 { (g()); return 0; }"),
            S::F("fn g() { } fn main() -> u8 { ((g())); return 0; }"),
            S::F("fn g() { } fn main() -> u8 { let b: u8 = ~g(); return 0; }"),
        ],
    );
}

#[test]
fn e24_nonconst_init() {
    expect_all(
        E24NonconstInit,
        &[
            S::F("fn f() -> u8 { return 1; } static a: u8 = f(); fn main() -> u8 { return 0; }"),
            S::F("static a: u8 = 1; static b: u8 = a; fn main() -> u8 { return 0; }"),
            S::F("const K: u8 = L; const L: u8 = 1; fn main() -> u8 { return 0; }"),
            // Any call in an initialiser is E24, even of `main` or of nothing.
            S::F("static a: u8 = main(); fn main() -> u8 { return 0; }"),
            S::F("static a: u8 = nosuch(); fn main() -> u8 { return 0; }"),
            S::F("const K: u8 = 1; static a: u8 = K + K; static b: u8 = a + 1; fn main() -> u8 { return 0; }"),
        ],
    );
}

#[test]
fn e25_not_in_v1() {
    expect_all(
        E25NotInV1,
        &[
            S::B("let n: u8 = 0; while n < 3 { n = n + 1; } return n;"),
            S::B("return 2 * 3;"),
            S::B("return 6 / 2;"),
            S::B("return 6 % 4;"),
            S::B("let mut n: u8 = 0; return n;"),
            S::B("/* note */ return 0;"),
            S::B("return 2 *;"),
            // `while` after `;` and after `}` is still a statement start.
            S::B("let n: u8 = 0; if true { } while n < 3 { } return n;"),
        ],
    );
}

#[test]
fn e26_syntax() {
    expect_all(
        E26Syntax,
        &[
            S::B("let a: u8 = 1 return a;"),
            S::B("return $;"),
            S::B("return #;"),
            S::B("return @;"),
            S::B("return \";"),
            S::B("return [;"),
            S::B("let s: u8 = \"hi\"; return 0;"),
            S::B("return -1;"),
            S::B("let é: u8 = 1; return 0;"),
            S::B("return 0X1F;"),
            S::B("return 2 * $;"),
            S::B("let s: u8 = \"a*b\"; return 0;"),
            S::B("return 1.5;"),
            S::B("let x = 1; return 0;"),
            S::B("let a: x = 1; return 0;"),
            S::B("let a: u8[4] = 1; return 0;"),
            S::F("fn f() -> u8 { return; } fn main() -> u8 { return 0; }"),
            S::B("let a: bool = true; if a { } else if a { } return 0;"),
            S::B("let a: u8 = 0; a += 1; return a;"),
            S::B("let a: u8 = 0; return a[0];"),
            // NIB00 0.2.3: a CR that is not followed by LF, inside a comment.
            S::F("fn main() -> u8 { return 0; // x\r return 1;\n}"),
            S::B("for i: u8 in 0..3 { break; } return 0;"),
            S::B("for i: u8 in 0..3 { continue; } return 0;"),
            S::B("let while: u8 = 1; return 0;"),
            S::B("let u8: u8 = 1; return 0;"),
            // More from N15: `0x` alone, reserved words as names.
            S::B("return 0x;"),
            S::B("let bool: u8 = 1; return 0;"),
            S::B("let fn: u8 = 1; return 0;"),
            S::B("let if: u8 = 1; return 0;"),
            S::B("let true: u8 = 1; return 0;"),
            // Non-ASCII outside a comment, bidi controls everywhere.
            S::B("return 0; \u{00e9}"),
            S::B("// a \u{202E} b\nreturn 0;"),
            S::B("return 0; \u{2066}"),
            S::B("// \u{200E}\nreturn 0;"),
            S::B("// \u{FEFF}\nreturn 0;"),
            // BOM at the start of the file, NUL, control bytes, form feed.
            S::F("\u{FEFF}fn main() -> u8 { return 0; }"),
            S::B("return 0;\0"),
            S::B("return\x07 0;"),
            S::B("return\x0c 0;"),
            // Missing pieces and stray tokens.
            S::F("fn main( -> u8 { return 0; }"),
            S::F("fn main() -> u8 { return 0;"),
            S::F("fn main() -> u8 { return 0; } }"),
            S::F("fn main() -> u8 { return (1; }"),
            S::F("fn main() -> u8 { return 1 +; }"),
            S::F("fn main() -> u8 { { } return 0; }"),
            S::F("const K u8 = 1; fn main() -> u8 { return 0; }"),
            S::F("let x: u8 = 1;"),
            S::F("fn main() -> u8 { let a: u8 = 1 let b: u8 = 2; return 0; }"),
            S::F("fn f(a: u8,) { } fn main() -> u8 { return 0; }"),
            S::B("return f(1,);"),
            S::B("for i: u8 in 0..3 return 0;"),
            S::B("for i u8 in 0..3 { } return 0;"),
            S::B("for i: u8 on 0..3 { } return 0;"),
            S::B("for i: u8 in 0 3 { } return 0;"),
            S::B("let a: u8 = 1; a = ; return 0;"),
            S::B("let a: u8 = 1; 1a; return 0;"),
            S::B("return 1 2;"),
            S::B("if { } return 0;"),
        ],
    );
    // Invalid UTF-8 is E26 as well (N15).
    for bad in [
        &b"fn main() -> u8 { return 0; }\xff"[..],
        &b"\xc3\x28"[..],
        &b"\xf0\x28\x8c\x28"[..],
    ] {
        assert_eq!(check_bytes(bad).unwrap_err().id, E26Syntax);
    }
}

#[test]
fn e27_limit() {
    // The catalogue's own test: a million `(`, `0`, a million `)`.
    let n = 1_000_000;
    let src = format!(
        "fn main() -> u8 {{ return {}0{}; }}",
        "(".repeat(n),
        ")".repeat(n)
    );
    let r = check(&src).map(|_| ()).map_err(|r| r.id);
    assert_eq!(r, Err(E27Limit));
    // Each documented limit is reached with E27, never E26 or a panic.
    let deep_blocks = format!(
        "fn main() -> u8 {{ {} return 0; {} }}",
        "if true {".repeat(200),
        "}".repeat(200)
    );
    assert_eq!(refusal_of(&deep_blocks), E27Limit);
    assert_eq!(
        refusal_of(&body(&format!("return {}true;", "!".repeat(5000)))),
        E27Limit
    );
    assert_eq!(
        refusal_of(&body(&format!(
            "return {}0{};",
            "f(".repeat(500),
            ")".repeat(500)
        ))),
        E27Limit
    );
    let long_name = "a".repeat(nib_semantics::limits::MAX_IDENTIFIER_LEN + 1);
    assert_eq!(
        refusal_of(&body(&format!("let {long_name}: u8 = 1; return 0;"))),
        E27Limit
    );
    let big = "x".repeat(nib_semantics::limits::MAX_SOURCE_BYTES + 1);
    assert_eq!(refusal_of(&big), E27Limit);
    assert_eq!(check_bytes(big.as_bytes()).unwrap_err().id, E27Limit);
    // Too large *and* not UTF-8: the size limit is reported, not E26.
    let mut huge = vec![0xFFu8; nib_semantics::limits::MAX_SOURCE_BYTES + 1];
    assert_eq!(check_bytes(&huge).unwrap_err().id, E27Limit);
    huge.truncate(10);
    assert_eq!(check_bytes(&huge).unwrap_err().id, E26Syntax);
    let mut many_fns = String::new();
    for i in 0..=nib_semantics::limits::MAX_FUNCTIONS {
        many_fns.push_str(&format!("fn f{i}() {{ }}\n"));
    }
    assert_eq!(refusal_of(&many_fns), E27Limit);
    let mut many_consts = String::new();
    for i in 0..=nib_semantics::limits::MAX_GLOBALS_PER_KIND {
        many_consts.push_str(&format!("const c{i}: u8 = 0;\n"));
    }
    assert_eq!(refusal_of(&many_consts), E27Limit);
    let many_locals: String = (0..=nib_semantics::limits::MAX_LOCALS)
        .map(|i| format!("let v{i}: u8 = 0;"))
        .collect();
    assert_eq!(
        refusal_of(&body(&format!("{many_locals} return 0;"))),
        E27Limit
    );
    let many_params: String = (0..=nib_semantics::limits::MAX_LOCALS)
        .map(|i| format!("p{i}: u8"))
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(
        refusal_of(&format!(
            "fn f({many_params}) {{ }} fn main() -> u8 {{ return 0; }}"
        )),
        E27Limit
    );
    let stmts = "1;".repeat(nib_semantics::limits::MAX_STATEMENTS_PER_BLOCK + 1);
    assert_eq!(refusal_of(&body(&format!("{stmts} return 0;"))), E27Limit);
    let ops = format!(
        "return 1{};",
        "+1".repeat(nib_semantics::limits::MAX_OPERATORS_PER_EXPR + 1)
    );
    assert_eq!(refusal_of(&body(&ops)), E27Limit);
}

/// Every id of the catalogue has at least one test above (this guards the
/// enumeration `RefusalId::ALL`, and the stable id strings).
#[test]
fn every_id_string_is_stable() {
    let expected = [
        "nib.E01-literal-range",
        "nib.E02-type-mismatch",
        "nib.E03-operator-type",
        "nib.E04-condition-not-bool",
        "nib.E05-return-type",
        "nib.E06-missing-return",
        "nib.E07-arity",
        "nib.E08-arg-type",
        "nib.E09-unknown-name",
        "nib.E10-unknown-function",
        "nib.E11-duplicate-global",
        "nib.E12-duplicate-local",
        "nib.E13-assign-const",
        "nib.E14-assign-loop-var",
        "nib.E15-recursion",
        "nib.E16-call-depth",
        "nib.E17-static-ram",
        "nib.E18-for-bound-nonconst",
        "nib.E19-for-var-type",
        "nib.E20-no-main",
        "nib.E21-main-signature",
        "nib.E22-call-main",
        "nib.E23-void-value",
        "nib.E24-nonconst-init",
        "nib.E25-not-in-v1",
        "nib.E26-syntax",
        "nib.E27-limit",
    ];
    assert_eq!(RefusalId::ALL.len(), expected.len());
    for (id, s) in RefusalId::ALL.iter().zip(expected) {
        assert_eq!(id.as_str(), s);
        assert_eq!(id.to_string(), s);
    }
    let r = check("fn main() -> u8 { return 300; }").unwrap_err();
    assert!(r.to_string().starts_with("nib.E01-literal-range at byte "));
    assert_eq!(r.id_str(), "nib.E01-literal-range");
    let r = check("").unwrap_err();
    assert_eq!(r.to_string(), "nib.E20-no-main: the program has no `main`");
}

/// Single-violation id precedence of N1 (the "Derived ids" table), beyond the
/// examples above.
#[test]
fn n1_derived_ids() {
    let cases: &[(&str, RefusalId)] = &[
        ("fn f(a: bool) { } fn main() -> u8 { f(1); return 0; }", E08ArgType),
        ("fn main() -> u8 { if 1 && true { } return 0; }", E03OperatorType),
        ("fn main() -> u8 { let b: bool = !5; return 0; }", E03OperatorType),
        ("fn main() -> u8 { let t: bool = true; let u: u8 = t + 1; return 0; }", E03OperatorType),
        ("fn main() -> u8 { let b: bool = 1; return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { let a: u8 = 1; a = true; return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { if 1 + 1 { } return 0; }", E04ConditionNotBool),
        ("fn f() -> bool { return 1; } fn main() -> u8 { return 0; }", E05ReturnType),
        ("fn main() -> u8 { let a: u4 = 1; let b: u8 = 2; if a == b { } return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { let a: bool = true; let b: bool = false; if a < b { } return 0; }", E03OperatorType),
        ("fn main() -> u8 { let t: bool = true; if t == 1 { } return 0; }", E02TypeMismatch),
        ("fn g() { } fn main() -> u8 { let x: u8 = g() + 1; return 0; }", E23VoidValue),
        ("fn main() -> u8 { for i: u8 in 0..true { } return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { for i: bool in false..true { } return 0; }", E19ForVarType),
        // The bool loop variable alone is reported; its bounds are not looked at.
        ("fn main() -> u8 { for i: bool in 0..n { } return 0; }", E19ForVarType),
        // Both operands acceptable by themselves but different: E02.
        ("fn main() -> u8 { let a: u4 = 1; let b: u8 = 1; let c: bool = a < b; return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { let a: u4 = 1; let b: u8 = 1; let c: u4 = a << b; return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { let a: bcd = 1; let b: u8 = 1; let c: bool = a == b; return 0; }", E02TypeMismatch),
        ("fn main() -> u8 { let a: bool = true; let b: u8 = 1; let c: bool = a == b; return 0; }", E02TypeMismatch),
        // E15 wins over E16.
        ("fn f() -> u8 { return f(); } fn main() -> u8 { return f(); }", E15Recursion),
        // E22, not E15.
        ("fn main() -> u8 { return main(); }", E22CallMain),
    ];
    for (src, id) in cases {
        let got = check(src).map(|_| ()).map_err(|r| r.id);
        assert_eq!(got, Err(*id), "wrong id for:\n{src}");
    }
}

/// N17 is not implemented: neither proposal changes what is accepted today.
#[test]
fn n17_is_not_implemented() {
    // 14b: `a + b & c` is accepted and means `a + (b & c)` (no E28).
    let (r, _) = run_full(
        "fn main() -> u8 { let a: u8 = 1; let b: u8 = 6; let c: u8 = 3; return a + b & c; }",
    );
    assert_eq!(r, 3); // 1 + (6 & 3) = 1 + 2
                      // 14a: `lo`, `hi`, `widen`, `digit` are ordinary names today.
    accept("fn lo() { } fn main() -> u8 { return 0; }");
    accept("const hi: u8 = 1; fn main() -> u8 { return hi; }");
    accept("fn main() -> u8 { let digit: u8 = 1; return digit; }");
}
