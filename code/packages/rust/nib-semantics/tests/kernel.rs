//! The operator kernel, checked exhaustively against first-principles
//! arithmetic (NIB00 N14, "Operator kernel").
//!
//! For `u4` there are 256 operand pairs and for `u8` 65,536.  For every
//! operator, every pair is run through the interpreter and compared with a
//! value computed *here*, from the definitions in N2 to N5, using plain integer
//! arithmetic and (for the bitwise operators) a bit-by-bit loop.  Nothing in
//! this file calls an interpreter helper, so an error in the interpreter's
//! `apply` cannot be mirrored by the oracle.
//!
//! Per N14 the claim is "tested", with the case counts asserted below; it is
//! not reported as "exhaustive" in the VER31 sense.

mod common;
use common::*;
use nib_semantics::{call, run, CallOutcome, Outcome, Ty, Value};

/// Independent definitions.  `n` is the width in bits, `m` = 2^n.
mod oracle {
    pub fn modulus(n: u32) -> u32 {
        let mut m = 1;
        for _ in 0..n {
            m *= 2;
        }
        m
    }
    pub fn add(a: u32, b: u32, n: u32) -> u32 {
        (a + b) % modulus(n)
    }
    pub fn sub(a: u32, b: u32, n: u32) -> u32 {
        let m = modulus(n);
        if a >= b {
            a - b
        } else {
            m - (b - a) // wraps: 0 - 1 is M - 1
        }
    }
    pub fn sat(a: u32, b: u32, n: u32) -> u32 {
        let top = modulus(n) - 1;
        if a + b > top {
            top
        } else {
            a + b
        }
    }
    /// A bit-wise operation built bit by bit from a truth table.
    pub fn bitwise(a: u32, b: u32, n: u32, table: [u32; 4]) -> u32 {
        let mut out = 0;
        for bit in 0..n {
            let x = (a >> bit) & 1;
            let y = (b >> bit) & 1;
            out |= table[(x * 2 + y) as usize] << bit;
        }
        out
    }
    // Truth tables indexed by (x, y) = 00, 01, 10, 11.
    pub const AND: [u32; 4] = [0, 0, 0, 1];
    pub const OR: [u32; 4] = [0, 1, 1, 1];
    pub const XOR: [u32; 4] = [0, 1, 1, 0];
    pub fn not(a: u32, n: u32) -> u32 {
        (modulus(n) - 1) - a // all N bits flipped
    }
    pub fn shl(a: u32, count: u32, n: u32) -> u32 {
        if count >= n {
            0
        } else {
            let mut v = a;
            for _ in 0..count {
                v *= 2;
            }
            v % modulus(n)
        }
    }
    pub fn shr(a: u32, count: u32, n: u32) -> u32 {
        if count >= n {
            0
        } else {
            let mut v = a;
            for _ in 0..count {
                v /= 2;
            }
            v
        }
    }
}

/// One program with a function per operator over the given type.
fn kernel_program(t: &str) -> String {
    let mut s = String::new();
    for (name, op) in [
        ("add", "+"),
        ("sub", "-"),
        ("addw", "+%"),
        ("adds", "+?"),
        ("and", "&"),
        ("or", "|"),
        ("xor", "^"),
        ("shl", "<<"),
        ("shr", ">>"),
    ] {
        s.push_str(&format!(
            "fn {name}(a: {t}, b: {t}) -> {t} {{ return a {op} b; }}\n"
        ));
    }
    for (name, op) in [
        ("eq", "=="),
        ("ne", "!="),
        ("lt", "<"),
        ("gt", ">"),
        ("le", "<="),
        ("ge", ">="),
    ] {
        s.push_str(&format!(
            "fn {name}(a: {t}, b: {t}) -> bool {{ return a {op} b; }}\n"
        ));
    }
    s.push_str(&format!("fn not(a: {t}) -> {t} {{ return ~a; }}\n"));
    s.push_str("fn main() -> u8 { return 0; }\n");
    s
}

fn call_val(p: &nib_semantics::TypedProgram, f: &str, args: &[Value]) -> Value {
    match call(p, f, args, 1000) {
        CallOutcome::Returned { value: Some(v), .. } => v,
        other => panic!("{f}: {other:?}"),
    }
}

fn exhaustive(t: &str, ty: Ty, n: u32) {
    let p = accept(&kernel_program(t));
    let max = oracle::modulus(n);
    let mut cases = 0u64;
    for a in 0..max {
        let va = val(ty, a as u8);
        let na = call_val(&p, "not", &[va]);
        assert_eq!(na, val(ty, oracle::not(a, n) as u8), "~{a} as {t}");
        cases += 1;
        for b in 0..max {
            let vb = val(ty, b as u8);
            let w = |x: u32| val(ty, x as u8);
            let args = [va, vb];
            let expect: [(&str, Value); 9] = [
                ("add", w(oracle::add(a, b, n))),
                ("sub", w(oracle::sub(a, b, n))),
                ("addw", w(oracle::add(a, b, n))),
                ("adds", w(oracle::sat(a, b, n))),
                ("and", w(oracle::bitwise(a, b, n, oracle::AND))),
                ("or", w(oracle::bitwise(a, b, n, oracle::OR))),
                ("xor", w(oracle::bitwise(a, b, n, oracle::XOR))),
                ("shl", w(oracle::shl(a, b, n))),
                ("shr", w(oracle::shr(a, b, n))),
            ];
            for (f, e) in expect {
                assert_eq!(call_val(&p, f, &args), e, "{f}({a}, {b}) as {t}");
                cases += 1;
            }
            let cmps: [(&str, bool); 6] = [
                ("eq", a == b),
                ("ne", a != b),
                ("lt", a < b),
                ("gt", a > b),
                ("le", a <= b),
                ("ge", a >= b),
            ];
            for (f, e) in cmps {
                assert_eq!(
                    call_val(&p, f, &args),
                    val(Ty::Bool, u8::from(e)),
                    "{f}({a}, {b}) as {t}"
                );
                cases += 1;
            }
        }
    }
    // 16 operator kinds per pair (9 + 6 + the unary row counted once per a).
    assert_eq!(cases, u64::from(max) * u64::from(max) * 15 + u64::from(max));
}

#[test]
fn u4_every_pair_every_operator() {
    exhaustive("u4", Ty::U4, 4); // 256 pairs
}

#[test]
fn u8_every_pair_every_operator() {
    exhaustive("u8", Ty::U8, 8); // 65,536 pairs
}

/// The same u4 kernel through the *literal* path of N1: `A op B` with both
/// operands literal-only, and with one operand a variable (sibling typing).
#[test]
fn u4_every_pair_through_literal_typing() {
    type OpFn = fn(u32, u32) -> u32;
    let ops: [(&str, OpFn); 9] = [
        ("+", |a, b| oracle::add(a, b, 4)),
        ("-", |a, b| oracle::sub(a, b, 4)),
        ("+%", |a, b| oracle::add(a, b, 4)),
        ("+?", |a, b| oracle::sat(a, b, 4)),
        ("&", |a, b| oracle::bitwise(a, b, 4, oracle::AND)),
        ("|", |a, b| oracle::bitwise(a, b, 4, oracle::OR)),
        ("^", |a, b| oracle::bitwise(a, b, 4, oracle::XOR)),
        ("<<", |a, b| oracle::shl(a, b, 4)),
        (">>", |a, b| oracle::shr(a, b, 4)),
    ];
    for a in 0..16u32 {
        for b in 0..16u32 {
            for (op, f) in ops {
                let e = f(a, b) as u8;
                let lit = run_full(&format!(
                    "fn main() -> u4 {{ let r: u4 = {a} {op} {b}; return r; }}"
                ));
                assert_eq!(lit.0, e, "{a} {op} {b} (literal-only)");
                let sib = run_full(&format!(
                    "fn main() -> u4 {{ let x: u4 = {a}; let r: u4 = x {op} {b}; return r; }}"
                ));
                assert_eq!(sib.0, e, "x {op} {b} with x = {a} (sibling)");
                let sib2 = run_full(&format!(
                    "fn main() -> u4 {{ let y: u4 = {b}; let r: u4 = {a} {op} y; return r; }}"
                ));
                assert_eq!(sib2.0, e, "{a} {op} y with y = {b} (sibling, left literal)");
            }
        }
    }
    // Comparisons of two literals are made as u8; with a u4 sibling, as u4.
    for a in 0..16u32 {
        for b in 0..16u32 {
            let r = run_full(&format!(
                "fn main() -> u8 {{ let x: u4 = {a}; if x < {b} {{ return 1; }} return 0; }}"
            ));
            assert_eq!(r.0, u8::from(a < b));
        }
    }
}

/// u8 through the literal path, strided (every pair would be 590k programs).
#[test]
fn u8_sampled_pairs_through_literal_typing() {
    for a in (0..256u32).step_by(17).chain([255]) {
        for b in (0..256u32).step_by(13).chain([255, 7, 8, 9]) {
            for (op, e) in [
                ("+", oracle::add(a, b, 8)),
                ("-", oracle::sub(a, b, 8)),
                ("+?", oracle::sat(a, b, 8)),
                ("+%", oracle::add(a, b, 8)),
                ("&", oracle::bitwise(a, b, 8, oracle::AND)),
                ("|", oracle::bitwise(a, b, 8, oracle::OR)),
                ("^", oracle::bitwise(a, b, 8, oracle::XOR)),
                ("<<", oracle::shl(a, b, 8)),
                (">>", oracle::shr(a, b, 8)),
            ] {
                let r = run_full(&format!(
                    "fn main() -> u8 {{ let r: u8 = {a} {op} {b}; return r; }}"
                ));
                assert_eq!(u32::from(r.0), e, "{a} {op} {b}");
            }
        }
    }
}

/// `bcd`: 100 pairs of `+`, `+?` and the six comparisons (N3), and a count of
/// the refusals for every other operator.
#[test]
fn bcd_every_pair() {
    let p = accept(
        "fn add(a: bcd, b: bcd) -> bcd { return a + b; }
         fn adds(a: bcd, b: bcd) -> bcd { return a +? b; }
         fn eq(a: bcd, b: bcd) -> bool { return a == b; }
         fn ne(a: bcd, b: bcd) -> bool { return a != b; }
         fn lt(a: bcd, b: bcd) -> bool { return a < b; }
         fn gt(a: bcd, b: bcd) -> bool { return a > b; }
         fn le(a: bcd, b: bcd) -> bool { return a <= b; }
         fn ge(a: bcd, b: bcd) -> bool { return a >= b; }
         fn main() -> u8 { return 0; }",
    );
    for a in 0..10u32 {
        for b in 0..10u32 {
            let args = [val(Ty::Bcd, a as u8), val(Ty::Bcd, b as u8)];
            // Decimal wrap by repeated subtraction of ten, not `%`.
            let mut sum = a + b;
            while sum >= 10 {
                sum -= 10;
            }
            assert_eq!(call_val(&p, "add", &args), val(Ty::Bcd, sum as u8));
            let sat = if a + b > 9 { 9 } else { a + b };
            assert_eq!(call_val(&p, "adds", &args), val(Ty::Bcd, sat as u8));
            for (f, e) in [
                ("eq", a == b),
                ("ne", a != b),
                ("lt", a < b),
                ("gt", a > b),
                ("le", a <= b),
                ("ge", a >= b),
            ] {
                assert_eq!(
                    call_val(&p, f, &args),
                    val(Ty::Bool, u8::from(e)),
                    "{f}({a},{b})"
                );
            }
        }
    }
    for op in ["-", "+%", "&", "|", "^", "<<", ">>"] {
        let src = format!(
            "fn f(a: bcd, b: bcd) -> bcd {{ return a {op} b; }} fn main() -> u8 {{ return 0; }}"
        );
        assert_eq!(
            refusal_of(&src).as_str(),
            "nib.E03-operator-type",
            "bcd {op}"
        );
    }
}

/// `bool`: every input of `!`, `&&`, `||`, `==`, `!=`.
#[test]
fn bool_every_pair() {
    let p = accept(
        "fn and(a: bool, b: bool) -> bool { return a && b; }
         fn or(a: bool, b: bool) -> bool { return a || b; }
         fn eq(a: bool, b: bool) -> bool { return a == b; }
         fn ne(a: bool, b: bool) -> bool { return a != b; }
         fn not(a: bool) -> bool { return !a; }
         fn main() -> u8 { return 0; }",
    );
    for a in [false, true] {
        assert_eq!(
            call_val(&p, "not", &[val(Ty::Bool, u8::from(a))]),
            val(Ty::Bool, u8::from(!a))
        );
        for b in [false, true] {
            let args = [val(Ty::Bool, u8::from(a)), val(Ty::Bool, u8::from(b))];
            for (f, e) in [
                ("and", a && b),
                ("or", a || b),
                ("eq", a == b),
                ("ne", a != b),
            ] {
                assert_eq!(
                    call_val(&p, f, &args),
                    val(Ty::Bool, u8::from(e)),
                    "{f}({a},{b})"
                );
            }
        }
    }
    for op in [
        "&", "|", "^", "+", "-", "+%", "+?", "<<", ">>", "<", ">", "<=", ">=",
    ] {
        let src = format!(
            "fn f(a: bool, b: bool) -> bool {{ return a {op} b; }} fn main() -> u8 {{ return 0; }}"
        );
        assert_eq!(
            refusal_of(&src).as_str(),
            "nib.E03-operator-type",
            "bool {op}"
        );
    }
}

/// A full-program run agrees with the direct call for a mixed expression, so
/// the two entry points cannot drift apart.
#[test]
fn run_and_call_agree() {
    let src = "fn f(a: u8, b: u8) -> u8 { return (a +? b) - (a & b) + (b >> 1); } \
               fn main() -> u8 { return f(200, 100); }";
    let p = accept(src);
    let Outcome::Finished { r, .. } = run(&p, 10_000) else {
        panic!()
    };
    let direct = call_val(&p, "f", &[val(Ty::U8, 200), val(Ty::U8, 100)]);
    assert_eq!(r, direct);
    // (200 +? 100) = 255; 200 & 100 = 64; 100 >> 1 = 50; 255 - 64 + 50 = 241
    assert_eq!(r.n, 241);
}
