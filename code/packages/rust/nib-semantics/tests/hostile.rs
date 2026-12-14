//! Hostile input: `check` must never panic, overflow the stack, or hang,
//! whatever the bytes (NIB00 N15, N16, and the catalogue row for E27).
//!
//! `std::panic::catch_unwind` is used here only to *detect* a panic, which then
//! fails the test with the offending input.  The result of each call must be
//! either an accepted program (which is then run with a small budget) or a
//! `Refusal`; nothing else is possible, and the point is that control returns.

mod common;
use common::*;
use nib_semantics::{check, check_bytes, run, Outcome, RefusalId};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Check (and, if accepted, run) `bytes`; fail if anything panics.
fn survive(bytes: &[u8]) -> Result<(), RefusalId> {
    let label = || String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).into_owned();
    let r = catch_unwind(AssertUnwindSafe(|| match check_bytes(bytes) {
        Ok(p) => {
            // Any accepted program must also run without a panic.
            let _ = run(&p, 100_000);
            Ok(())
        }
        Err(r) => Err(r.id),
    }));
    match r {
        Ok(v) => v,
        Err(_) => panic!("PANIC on input (first 200 bytes): {:?}", label()),
    }
}

/// A tiny deterministic generator (xorshift64*), so failures are reproducible.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..3000 {
        let len = match round % 4 {
            0 => rng.below(8),
            1 => rng.below(64),
            2 => rng.below(512),
            _ => rng.below(4096),
        };
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let _ = survive(&bytes);
    }
    // Every single byte value, alone and after a valid prefix.
    for b in 0..=255u8 {
        let _ = survive(&[b]);
        let mut v = b"fn main() -> u8 { return 0; } ".to_vec();
        v.push(b);
        let _ = survive(&v);
        let mut w = b"fn main() -> u8 { // ".to_vec();
        w.push(b);
        w.extend_from_slice(b"\n return 0; }");
        let _ = survive(&w);
    }
}

#[test]
fn random_ascii_never_panics() {
    let mut rng = Rng(42);
    let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789_ \n\t(){};:,=+-%?&|^~!<>.*/\"#$@[]x";
    for _ in 0..3000 {
        let len = rng.below(300);
        let bytes: Vec<u8> = (0..len)
            .map(|_| alphabet[rng.below(alphabet.len())])
            .collect();
        let _ = survive(&bytes);
    }
}

/// Token soup: random sequences of real tokens, which reach deep into the
/// parser and the checker (most random bytes die in the lexer).
#[test]
fn random_token_soup_never_panics() {
    let toks = [
        "fn", "main", "f", "g", "(", ")", "{", "}", ";", ":", ",", "=", "->", "u4", "u8", "bcd",
        "bool", "let", "x", "y", "static", "const", "return", "if", "else", "for", "in", "..",
        "true", "false", "0", "1", "15", "16", "255", "256", "0xFF", "+", "-", "+%", "+?", "&",
        "|", "^", "~", "!", "<<", ">>", "==", "!=", "<", ">", "<=", ">=", "&&", "||", "while",
        "mut", "*", "/", "%", "break",
    ];
    let mut rng = Rng(7);
    let mut accepted = 0;
    for _ in 0..20_000 {
        let n = 1 + rng.below(40);
        let src: Vec<&str> = (0..n).map(|_| toks[rng.below(toks.len())]).collect();
        if survive(src.join(" ").as_bytes()).is_ok() {
            accepted += 1;
        }
    }
    let _ = accepted;
}

/// Mutate a valid program: flip, delete, duplicate and insert bytes.
#[test]
fn mutated_valid_programs_never_panic() {
    let seeds = [
        "static total: u8 = 0; fn bump(a: bcd) -> bcd { return a + 1; } fn sum() { for i: u8 in 0..9 { total = total + i; } } fn main() -> u8 { sum(); let d: bcd = bump(7); if d < 9 && total > 3 || !(total == 0) { return total; } return 0; }",
        "const K: u4 = 15 + 1; static c: u4 = K; fn tick() { c = c +% 1; } fn main() -> u4 { for n: u8 in 0..20 { tick(); } return c; }",
    ];
    let mut rng = Rng(1234);
    for seed in seeds {
        // The unmutated seeds are valid and run.
        assert!(survive(seed.as_bytes()).is_ok());
        for _ in 0..4000 {
            let mut v = seed.as_bytes().to_vec();
            for _ in 0..1 + rng.below(4) {
                if v.is_empty() {
                    break;
                }
                let i = rng.below(v.len());
                match rng.below(5) {
                    0 => v[i] = rng.next() as u8,
                    1 => {
                        v.remove(i);
                    }
                    2 => {
                        let b = v[i];
                        v.insert(i, b);
                    }
                    3 => v.insert(i, b"(){};+-<>!~&|^=:,"[rng.below(17)]),
                    _ => v.truncate(i),
                }
            }
            let _ = survive(&v);
        }
    }
}

#[test]
fn deep_nesting_past_the_limits_is_e27_not_a_crash() {
    let big = 200_000;
    // Parentheses.
    let p = format!(
        "fn main() -> u8 {{ return {}0{}; }}",
        "(".repeat(big),
        ")".repeat(big)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // Unbalanced parentheses: still E27 (the limit is hit before the syntax error).
    let p = format!("fn main() -> u8 {{ return {}0; }}", "(".repeat(big));
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // Prefix operators.
    for op in ["!", "~", "!~"] {
        let p = format!("fn main() -> u8 {{ return {}1; }}", op.repeat(big));
        assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit), "{op}");
    }
    // Blocks, `if`, `for`, `else` chains.
    // Unclosed blocks.
    let p = format!("fn main() -> u8 {{ {}", "if true {".repeat(big));
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // A bare block is not a statement of the grammar: plain E26.
    assert_eq!(
        survive(b"fn main() -> u8 { { } return 0; }"),
        Err(RefusalId::E26Syntax)
    );
    let p = format!(
        "fn main() -> u8 {{ {} return 0; {} }}",
        "if true {".repeat(big),
        "}".repeat(big)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    let p = format!(
        "fn main() -> u8 {{ {} return 0; {} }}",
        "for i: u8 in 0..1 {".repeat(big),
        "}".repeat(big)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // `else { if ... else { if ...` nests one block per link.
    let p = format!(
        "fn main() -> u8 {{ if true {{}} {} return 0; }}",
        "else { if true {} ".repeat(big)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // Call argument lists.
    let p = format!(
        "fn f(a: u8) -> u8 {{ return a; }} fn main() -> u8 {{ return {}0{}; }}",
        "f(".repeat(big),
        ")".repeat(big)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // Mixed nesting, counted together.
    let unit = "(!(f(";
    let p = format!(
        "fn f(a: bool) -> bool {{ return a; }} fn main() -> u8 {{ return {}true{}; }}",
        unit.repeat(big / 4),
        ")))".repeat(big / 4)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
    // The right edge of the right-nested operator tree: `a || (b || (c || ...`.
    let p = format!(
        "fn main() -> u8 {{ if {}true{} {{ }} return 0; }}",
        "true || (".repeat(big),
        ")".repeat(big)
    );
    assert_eq!(survive(p.as_bytes()), Err(RefusalId::E27Limit));
}

/// The nesting limit is hit exactly where documented, and just below it works,
/// including the worst case of every nesting level also holding a full run of
/// precedence levels (the deepest recursion the checker and interpreter see).
#[test]
fn documented_nesting_limit_is_exact_and_stack_safe() {
    let limit = nib_semantics::limits::MAX_NESTING;
    // `fn main() -> u8 {` itself is one nesting level (the function block).
    let at = |n: usize| {
        format!(
            "fn main() -> u8 {{ return {}1{}; }}",
            "(".repeat(n),
            ")".repeat(n)
        )
    };
    assert!(survive(at(limit - 1).as_bytes()).is_ok());
    assert_eq!(survive(at(limit).as_bytes()), Err(RefusalId::E27Limit));

    // Worst case for recursion depth: every parenthesis level is entered on the
    // right of a chain through all the precedence levels, so each nesting level
    // costs the checker and interpreter several nested right operands.
    let chain = "false || false && 1 < 2 == true && 1 + 1 << 1 & 1 == 1 || (";
    let n = limit - 2;
    let src = format!(
        "fn main() -> u8 {{ if {}true{} {{ return 1; }} return 0; }}",
        chain.repeat(n),
        ")".repeat(n)
    );
    // Run on a deliberately small stack: a regression to recursion-by-length,
    // or a large frame, would overflow here.
    let handle = std::thread::Builder::new()
        .stack_size(STACK_BUDGET)
        .spawn(move || {
            let p = check(&src).expect("within the guaranteed minimum of 64");
            assert!(matches!(run(&p, 100_000), Outcome::Finished { .. }));
        })
        .unwrap();
    handle
        .join()
        .expect("no stack overflow at the nesting limit");
}

/// Stack for the limit tests: smaller than the 2 MiB default test thread.
const STACK_BUDGET: usize = 512 * 1024;

#[test]
fn a_one_mebibyte_source() {
    let mib = 1024 * 1024;
    // 1 MiB of comment: accepted, runs.
    let mut s = String::from("fn main() -> u8 { return 3; }\n// ");
    s.push_str(&"x".repeat(mib));
    let p = check(&s).expect("a 1 MiB source is within the guaranteed minimum");
    assert!(matches!(run(&p, 100), Outcome::Finished { .. }));
    // 1 MiB of statements in one function: E27 (statements per block), no panic.
    let mut s = String::from("fn main() -> u8 { ");
    while s.len() < mib {
        s.push_str("1; ");
    }
    s.push_str("return 0; }");
    let r = survive(s.as_bytes());
    assert!(r.is_ok() || r == Err(RefusalId::E27Limit));
    // 1 MiB of `1+1+1...`: one very long left-associative chain.
    let mut s = String::from("fn main() -> u8 { return 1");
    while s.len() < mib {
        s.push_str("+1");
    }
    s.push_str("; }");
    let r = survive(s.as_bytes());
    assert!(r.is_ok() || r == Err(RefusalId::E27Limit));
    // 1 MiB of declarations.
    let mut s = String::new();
    let mut i = 0;
    while s.len() < mib {
        s.push_str(&format!("const c{i}: u8 = 1;\n"));
        i += 1;
    }
    s.push_str("fn main() -> u8 { return 0; }");
    let r = survive(s.as_bytes());
    assert!(r.is_ok() || r == Err(RefusalId::E27Limit));
    // 1 MiB of one token (a single identifier, a single number).
    assert_eq!(
        survive("a".repeat(mib).as_bytes()),
        Err(RefusalId::E27Limit)
    );
    let r = survive(format!("fn main() -> u8 {{ return {}; }}", "9".repeat(mib)).as_bytes());
    assert_eq!(r, Err(RefusalId::E01LiteralRange));
    // 1 MiB of NULs, of 0xFF, of non-ASCII.
    assert_eq!(survive(&vec![0u8; mib]), Err(RefusalId::E26Syntax));
    assert_eq!(survive(&vec![0xFFu8; mib]), Err(RefusalId::E26Syntax));
    assert_eq!(
        survive("é".repeat(mib / 2).as_bytes()),
        Err(RefusalId::E26Syntax)
    );
}

/// A very long chain that *is* within the operator limit, evaluated and
/// checked iteratively: this would overflow the stack if either walked the
/// left spine recursively.
#[test]
fn long_chains_do_not_recurse() {
    let n = 60_000;
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let sum = format!(
                "fn main() -> u8 {{ let a: u8 = 1; return a{}; }}",
                "+a".repeat(n)
            );
            assert_eq!(run_full(&sum).0, ((n + 1) % 256) as u8);
            let lit = format!("fn main() -> u8 {{ return 1{}; }}", "+1".repeat(n));
            assert_eq!(run_full(&lit).0, ((n + 1) % 256) as u8);
            let and = format!(
                "fn main() -> u8 {{ if true{} {{ return 1; }} return 0; }}",
                "&&true".repeat(n)
            );
            assert_eq!(run_full(&and).0, 1);
            let or = format!(
                "fn main() -> u8 {{ if false{} {{ return 1; }} return 0; }}",
                "||false".repeat(n)
            );
            assert_eq!(run_full(&or).0, 0);
            let cmp = format!(
                "fn main() -> u8 {{ if 1 == 1{} {{ return 1; }} return 0; }}",
                "== true".repeat(n)
            );
            // `bool == bool` chain: ((1 == 1) == true) == true ...
            assert_eq!(run_full(&cmp).0, 1);
        })
        .unwrap();
    handle
        .join()
        .expect("no stack overflow on long operator chains");
}

#[test]
fn hostile_lexical_corners() {
    // Every forbidden format character, in code and in comments.
    for c in [
        '\u{FEFF}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}',
        '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    ] {
        let in_comment = format!("// {c}\nfn main() -> u8 {{ return 0; }}");
        assert_eq!(
            refusal_of(&in_comment),
            RefusalId::E26Syntax,
            "U+{:04X} in a comment",
            c as u32
        );
        let in_code = format!("fn main() -> u8 {{ return 0; {c} }}");
        assert_eq!(refusal_of(&in_code), RefusalId::E26Syntax);
    }
    // Other non-ASCII in a comment is fine.
    accept("// caf\u{e9} \u{4e2d}\u{6587} \u{1F600}\nfn main() -> u8 { return 0; }");
    // A comment with a stray control byte is still a comment (nib.tokens: `//[^\n]*`).
    accept("// \x07 \x00 bell\nfn main() -> u8 { return 0; }");
    // `//` inside what looks like an operator run.
    assert_eq!(
        refusal_of("fn main() -> u8 { return 4 / / 2; }"),
        RefusalId::E25NotInV1
    );
    // `+%`, `+?` and `..` are single tokens: `1 +% 2`, `1+?2`, and no `1.5`.
    assert_eq!(run_body("let a: u8 = 1; return a+%2;"), 3);
    assert_eq!(run_body("let a: u8 = 250; return a+?9;"), 255);
    assert_eq!(
        refusal_of("fn main() -> u8 { return 1.5; }"),
        RefusalId::E26Syntax
    );
    assert_eq!(run_body("for i: u8 in 0..3 {} return 1;"), 1);
    // Huge hex and decimal literals: saturate, never overflow.
    assert_eq!(
        refusal_of(&body(&format!("return 0x{};", "F".repeat(5000)))),
        RefusalId::E01LiteralRange
    );
    assert_eq!(
        refusal_of(&body(&format!("return {};", "9".repeat(5000)))),
        RefusalId::E01LiteralRange
    );
    // A literal at 2^64 exactly and just below.
    assert_eq!(
        refusal_of(&body("return 18446744073709551616;")),
        RefusalId::E01LiteralRange
    );
    assert_eq!(
        refusal_of(&body("return 18446744073709551615;")),
        RefusalId::E01LiteralRange
    );
    // Keywords are case-sensitive.
    accept("fn main() -> u8 { let Fn: u8 = 1; let If: u8 = 2; let U8x: u8 = 3; return Fn; }");
    // E25 does not fire for `while` outside a function body or not at a statement start.
    assert_eq!(
        refusal_of("while fn main() -> u8 { return 0; }"),
        RefusalId::E26Syntax
    );
    assert_eq!(
        refusal_of(&body("let x: u8 = 1; x = while; return 0;")),
        RefusalId::E26Syntax
    );
    // `let mut` forms: valid as a name, E25 only with a following name.
    assert_eq!(
        refusal_of(&body("let mut x: u8 = 1; return 0;")),
        RefusalId::E25NotInV1
    );
    assert_eq!(run_body("let mut: u8 = 1; return mut;"), 1);
    accept("fn main() -> u8 { let mut: u8 = 1; mut = 2; return mut; }");
}
