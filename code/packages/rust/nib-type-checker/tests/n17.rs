//! NIB00 N17: the conversion built-ins (14a) and the refusal of mixed
//! precedence, `nib.E28-mixed-precedence` (14b).
//!
//! Every row mirrors one of the reference interpreter's own tests
//! (`nib-semantics/tests/n17.rs`), so the production frontend and the oracle
//! are held to the same table:
//!
//! * built-in signatures, result types, and nesting;
//! * misuse: arity E07, argument type E08, literal range E01, wrong result
//!   use E02;
//! * the function namespace: E11 for a global, E12 for a local, E09 for the
//!   name used as a value, E24 / E18 for a call in a constant position;
//! * every E28 shape, refused and accepted, including parentheses at every
//!   depth.

use nib_type_checker::check_source;

/// The id of the first refusal, or `None` if the program is accepted.
fn id_of(src: &str) -> Option<String> {
    let r = check_source(src);
    if r.ok {
        assert!(r.errors.is_empty(), "ok with errors: {src}");
        None
    } else {
        let msg = &r
            .errors
            .first()
            .expect("a refusal has a diagnostic")
            .message;
        Some(msg.split(':').next().unwrap_or("").to_string())
    }
}

fn refused(src: &str, id: &str) {
    assert_eq!(
        id_of(src).as_deref(),
        Some(format!("nib.{id}").as_str()),
        "{src}"
    );
}

fn accepted(src: &str) {
    assert_eq!(id_of(src), None, "{src}");
}

/// `fn main() -> u8 { BODY }`.
fn body(b: &str) -> String {
    format!("fn main() -> u8 {{ {b} }}")
}

// ---- 14a: accepted uses --------------------------------------------------------

#[test]
fn every_builtin_has_its_signature() {
    accepted(&body(
        "let a: u4 = lo(1); let b: u4 = hi(1); let c: u8 = widen(1); let d: u4 = digit(1); return 0;",
    ));
    // Boundary literals that fit the parameter type.
    accepted(&body(
        "let a: u4 = lo(255); let b: u4 = hi(0xFF); let c: u8 = widen(15); let d: u4 = digit(9); return 0;",
    ));
}

#[test]
fn builtin_result_types_are_exact() {
    for bad in [
        "let a: u8 = lo(1); return 0;",
        "let a: u8 = hi(1); return 0;",
        "let a: u4 = widen(1); return 0;",
        "let a: u8 = digit(1); return 0;",
        "let a: bcd = digit(1); return 0;",
        "let a: bool = lo(1); return 0;",
    ] {
        refused(&body(bad), "E02-type-mismatch");
    }
}

#[test]
fn builtins_nest_and_combine_with_operators() {
    accepted(&body("return widen(hi(0xAB)) + widen(lo(0xAB));"));
    accepted(&body("return widen(lo(widen(hi(0xAB))));"));
    accepted(&body("return widen(digit(9)) + 1;"));
    accepted(&body("let x: u8 = 0xAB; return widen(hi(x)) << 1;"));
    accepted(&body("let x: u8 = 0xAB; return (widen(lo(x)) & 3) + 1;"));
    accepted(&body(
        "let x: u8 = 0xAB; if lo(x) > hi(x) { return 1; } return 0;",
    ));
    accepted(&body("let x: u8 = 0xAB; return widen(~lo(x));"));
    accepted(&body("let x: u4 = 3; return widen(x +? 15);"));
    // As an argument of a user function, and a user function as an argument.
    accepted(
        "fn twice(a: u4) -> u4 { return a +% a; } \
         fn main() -> u8 { return widen(twice(hi(0x35))) + widen(twice(lo(0x35))); }",
    );
    // Parentheses around the argument and around the call.
    accepted(
        "fn f(a: u4) -> u4 { return a; } \
         fn main() -> u8 { let a: u4 = f((lo((0xFF)))); return widen(a); }",
    );
    // A call statement of a built-in parses; its value is discarded.
    accepted(&body("lo(1); hi(2); widen(3); digit(4); return 0;"));
}

#[test]
fn a_nested_builtin_with_the_wrong_inner_type_is_e08() {
    // lo(lo(x)): the inner call is a u4, the outer wants a u8.
    refused(&body("return widen(lo(lo(1)));"), "E08-arg-type");
    // widen(widen(x)): the inner is a u8, the outer wants a u4.
    refused(&body("return widen(widen(1));"), "E08-arg-type");
    // digit(lo(x)): u4 where bcd is wanted.
    refused(&body("return widen(digit(lo(1)));"), "E08-arg-type");
    accepted(&body("return widen(lo(widen(hi(0xAB))));"));
}

#[test]
fn builtin_calls_are_typed_in_the_recorded_types() {
    let r = check_source(&body("let a: u4 = lo(0xAB); return widen(a);"));
    assert!(r.ok);
    // At least one recorded type is U4 (the `lo` call) and one U8 (`widen`).
    let kinds: Vec<_> = r.typed_ast.types.values().collect();
    assert!(kinds.contains(&&nib_type_checker::NibType::U4));
    assert!(kinds.contains(&&nib_type_checker::NibType::U8));
}

// ---- 14a: misuse ---------------------------------------------------------------

#[test]
fn builtin_arity_is_e07() {
    for call in [
        "lo()",
        "hi()",
        "widen()",
        "digit()",
        "lo(1, 2)",
        "hi(1, 2)",
        "widen(1, 2)",
        "digit(1, 2)",
        "lo(1, 2, 3)",
    ] {
        let ty = if call.starts_with("widen") {
            "u8"
        } else {
            "u4"
        };
        refused(
            &body(&format!("let a: {ty} = {call}; return 0;")),
            "E07-arity",
        );
    }
}

#[test]
fn builtin_argument_type_is_e08() {
    for (decl, init, call, ty) in [
        ("u4", "1", "lo(x)", "u4"),
        ("u4", "1", "hi(x)", "u4"),
        ("u8", "1", "widen(x)", "u8"),
        ("u4", "1", "digit(x)", "u4"),
        ("bcd", "1", "lo(x)", "u4"),
        ("bool", "true", "hi(x)", "u4"),
        ("u8", "1", "digit(x)", "u4"),
        ("bcd", "1", "widen(x)", "u8"),
        ("bool", "true", "widen(x)", "u8"),
        ("bool", "true", "digit(x)", "u4"),
    ] {
        refused(
            &body(&format!(
                "let x: {decl} = {init}; let a: {ty} = {call}; return 0;"
            )),
            "E08-arg-type",
        );
    }
    // A bool literal where a number is wanted.
    refused(&body("let a: u4 = lo(true); return 0;"), "E08-arg-type");
    // A comparison is a bool, so it is E08 too.
    refused(&body("let a: u4 = lo(1 == 1); return 0;"), "E08-arg-type");
    // A void call as an argument is E23, as for any call.
    refused(
        "fn v() { } fn main() -> u8 { let a: u4 = lo(v()); return 0; }",
        "E23-void-value",
    );
}

#[test]
fn builtin_literal_out_of_range_is_e01() {
    refused(&body("let a: u4 = lo(300); return 0;"), "E01-literal-range");
    refused(&body("let a: u4 = hi(256); return 0;"), "E01-literal-range");
    refused(
        &body("let a: u8 = widen(16); return 0;"),
        "E01-literal-range",
    );
    refused(
        &body("let a: u4 = digit(10); return 0;"),
        "E01-literal-range",
    );
}

#[test]
fn a_builtin_call_is_never_a_constant_expression() {
    refused(
        "const K: u4 = lo(0xAB); fn main() -> u8 { return 0; }",
        "E24-nonconst-init",
    );
    refused(
        "static s: u4 = hi(0xAB); fn main() -> u8 { return 0; }",
        "E24-nonconst-init",
    );
    refused(
        &body("for i: u4 in 0..lo(1) { } return 0;"),
        "E18-for-bound-nonconst",
    );
    refused(
        &body("for i: u8 in widen(1)..3 { } return 0;"),
        "E18-for-bound-nonconst",
    );
}

#[test]
fn builtin_names_clash_with_declarations() {
    for name in ["lo", "hi", "widen", "digit"] {
        for decl in [
            format!("fn {name}() {{ }}"),
            format!("const {name}: u8 = 1;"),
            format!("static {name}: u8 = 0;"),
        ] {
            refused(
                &format!("{decl} fn main() -> u8 {{ return 0; }}"),
                "E11-duplicate-global",
            );
            // Declared after `main` too: the built-in is always the first.
            refused(
                &format!("fn main() -> u8 {{ return 0; }} {decl}"),
                "E11-duplicate-global",
            );
        }
        for src in [
            format!("fn main() -> u8 {{ let {name}: u8 = 1; return 0; }}"),
            format!("fn f({name}: u8) -> u8 {{ return 0; }} fn main() -> u8 {{ return 0; }}"),
            format!("fn main() -> u8 {{ for {name}: u8 in 0..2 {{ }} return 0; }}"),
            format!("fn main() -> u8 {{ if true {{ let {name}: u4 = 1; }} return 0; }}"),
        ] {
            refused(&src, "E12-duplicate-local");
        }
        for src in [
            format!("fn main() -> u8 {{ return {name}; }}"),
            format!("fn main() -> u8 {{ {name} = 1; return 0; }}"),
            format!("fn main() -> u8 {{ let a: u8 = {name} + 1; return 0; }}"),
        ] {
            refused(&src, "E09-unknown-name");
        }
    }
    // Only the exact, lower-case names are taken.
    accepted(
        "fn lo2() { } const hi_: u8 = 1; static Widen: u8 = 0; \
         fn main() -> u8 { let digits: u8 = 1; let LO: u8 = 2; return 0; }",
    );
}

#[test]
fn builtin_names_are_not_syntax_errors() {
    for name in ["lo", "hi", "widen", "digit"] {
        for src in [
            format!("fn main() -> u8 {{ let {name}: u8 = 1; return 0; }}"),
            format!("fn {name}() {{ }} fn main() -> u8 {{ return 0; }}"),
            format!("fn main() -> u8 {{ return {name}; }}"),
            format!("fn main() -> u8 {{ {name} = 1; return 0; }}"),
        ] {
            let id = id_of(&src).expect("refused");
            assert_ne!(id, "nib.E26-syntax", "{src}");
        }
    }
}

#[test]
fn an_unknown_function_is_still_e10_beside_the_builtins() {
    refused(&body("return lo2(1);"), "E10-unknown-function");
    refused(&body("return print(1);"), "E10-unknown-function");
    refused(&body("return Lo(1);"), "E10-unknown-function");
}

// ---- 14b: E28, refused ---------------------------------------------------------

fn e28(expr: &str) {
    refused(
        &body(&format!(
            "let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = {expr}; return d;"
        )),
        "E28-mixed-precedence",
    );
}

fn ok28(expr: &str) {
    accepted(&body(&format!(
        "let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = {expr}; return d;"
    )));
}

#[test]
fn e28_every_pair_of_levels_in_both_directions_and_every_operator() {
    let additive = ["+", "-", "+%", "+?"];
    let shift = ["<<", ">>"];
    let bitwise = ["&", "|", "^"];
    let groups = [&additive[..], &shift[..], &bitwise[..]];
    for (i, g1) in groups.iter().enumerate() {
        for (j, g2) in groups.iter().enumerate() {
            if i == j {
                continue;
            }
            for o1 in *g1 {
                for o2 in *g2 {
                    e28(&format!("a {o1} b {o2} c"));
                    e28(&format!("a {o2} b {o1} c"));
                }
            }
        }
    }
}

#[test]
fn e28_the_spec_examples_and_deeper_shapes() {
    e28("a + b & c");
    e28("a & b + c");
    e28("a << 1 + b");
    e28("a & b << 1");
    // The offending pair is anywhere in the tree.
    e28("a + b + c & a");
    e28("(a + b) + c & a");
    e28("a + (b + c & a)");
    e28("(a & b + c)");
    e28("a +% (b + c) & a");
    e28("((a + b & c))");
    e28("(((a << 1 + b)))");
    // Operands that are unary operations do not hide the mix.
    e28("a + ~b & c");
    e28("a + b & ~c");
    e28("a << ~b & 1");
    // In every statement position.
    for src in [
        "let a: u8 = 1; let b: u8 = 2; return a + b & 3;",
        "let a: u8 = 1; let b: u8 = 2; let c: u8 = a; c = a & b + 1; return c;",
        "let a: u8 = 1; let b: u8 = 2; if a + b & 3 == 3 { return 1; } return 0;",
        "let a: u8 = 1; let b: u8 = 2; if (a << 1 + b) == 3 { return 1; } return 0;",
        "let a: u8 = 1; return widen(lo(a + 1 & 3));",
        "let a: u8 = 1; if true { if true { return a + 1 & 3; } } return 0;",
    ] {
        refused(&body(src), "E28-mixed-precedence");
    }
    // Literal-only expressions.
    for src in [
        "let a: u8 = 1 + 2 & 3; return a;",
        "let a: u8 = 1 & 2 + 3; return a;",
        "let a: u8 = 1 << 2 + 3; return a;",
        "let a: u4 = 1 + 2 & 3; return 0;",
        "return 1 + 2 & 3;",
        "if 1 + 2 & 3 == 3 { return 1; } return 0;",
    ] {
        refused(&body(src), "E28-mixed-precedence");
    }
    // In globals, `for` bounds, other functions, and dead code.
    refused(
        "const K: u8 = 1 + 2 & 3; fn main() -> u8 { return K; }",
        "E28-mixed-precedence",
    );
    refused(
        "static s: u8 = 1 & 2 + 3; fn main() -> u8 { return 0; }",
        "E28-mixed-precedence",
    );
    refused(
        &body("for i: u8 in 0..1 + 2 & 3 { } return 0;"),
        "E28-mixed-precedence",
    );
    refused(
        "fn f(a: u8) -> u8 { return a + 1 & 3; } fn main() -> u8 { return 0; }",
        "E28-mixed-precedence",
    );
    // As an argument of a user function and of a built-in.
    refused(
        "fn f(x: u8) -> u8 { return x; } fn main() -> u8 { return f(1 + 2 & 3); }",
        "E28-mixed-precedence",
    );
}

#[test]
fn e28_wins_over_a_type_error_in_the_same_expression() {
    // Pins the reference implementation's choice: E28 is decided on the shape
    // of the tree before any typing.  NIB00 leaves the id of a program with
    // two violations unspecified, so a harness must not judge a backend on it.
    refused(
        &body("let x: u4 = 1; let y: u8 = 1; let z: u8 = x + y & 3; return z;"),
        "E28-mixed-precedence",
    );
}

// ---- 14b: E28, accepted --------------------------------------------------------

#[test]
fn e28_same_level_chains_are_accepted() {
    ok28("a + b - c");
    ok28("a +% b +? c");
    ok28("a - b +% c");
    ok28("a & b | c");
    ok28("a | b ^ c");
    ok28("a ^ b & c");
    ok28("a << 1 << 2");
    ok28("a >> 1 << 1");
}

#[test]
fn e28_parenthesised_mixes_are_accepted_in_both_positions() {
    for expr in [
        "(a + b) & c",
        "a + (b & c)",
        "(a & b) + c",
        "a & (b + c)",
        "(a << 1) + b",
        "a + (b << 1)",
        "(a + b) << 1",
        "a << (b + c)",
        "(a & b) << c",
        "a & (b << c)",
        "((a + b)) & c",
        "(((a + b))) & (((c)))",
        "((a + b) & c) + 1",
    ] {
        ok28(expr);
    }
}

#[test]
fn e28_unary_and_comparison_children_between_levels_are_accepted() {
    ok28("~a & b");
    ok28("a + ~b");
    ok28("a & ~b");
    ok28("~a << b");
    // `<`, `==`, `&&`, `||` are parents of the two sides, never one of the three.
    accepted(&body(
        "let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = 3; \
         if a + b < c & d { return 1; } return 0;",
    ));
    accepted(&body(
        "let a: u8 = 1; let b: u8 = 2; if a + b == 3 && a & b == 0 { return 1; } return 0;",
    ));
    accepted(&body(
        "let a: u8 = 1; let b: u8 = 2; if a << 1 == b || a + 1 == b { return 1; } return 0;",
    ));
}

#[test]
fn e28_mixing_through_a_call_argument_is_not_a_direct_operand() {
    ok28("widen(lo(a + b)) + (c & 1)");
    accepted(
        "fn f(x: u8) -> u8 { return x + 1; } \
         fn main() -> u8 { let a: u8 = 6; return f(a & 3) + 1; }",
    );
}

#[test]
fn e28_a_lone_operator_is_not_a_mix() {
    // Regression guard for the wrapper rule: `a << 1` alone sits under an
    // `add_expr` wrapper with a single operand, which must not count as a mix.
    ok28("a << 1");
    ok28("a & b");
    ok28("a + b");
    ok28("(a << 1)");
}

#[test]
fn e28_long_chains_are_walked_without_blowing_up() {
    let ok = ["a"; 200].join(" + ");
    ok28(&ok);
    e28(&format!("{ok} & b"));
    e28(&format!("b & {ok}"));
    // A modest parenthesis nest around a mix is still found.
    let open = "(".repeat(8);
    let close = ")".repeat(8);
    e28(&format!("{open}a + b & c{close}"));
    ok28(&format!("{open}(a + b) & c{close}"));
}

#[test]
fn the_spec_programs_are_accepted() {
    ok28("(a + b) & c");
    ok28("a + (b & c)");
    ok28("a + b - c");
    ok28("a & b | c");
    ok28("~a & b");
}

// ---- the order of a local's name clash against its initialiser --------------

#[test]
fn a_clashing_local_name_is_decided_after_its_initialiser_like_the_oracle() {
    // N7: a `let` is declared at the END of its statement, so an error in the
    // initialiser comes first.  This is the verbatim 0.2.0 text of NIB00
    // Example 2, whose local `hi` is now a built-in name: nib-semantics gives
    // E02 (u8 into u4), not E12.
    refused(
        "fn high_nibble(x: u8) -> u4 { let hi: u4 = (x & 0xF0) >> 4; return hi; } \
         fn main() -> u8 { return high_nibble(0xAB); }",
        "E02-type-mismatch",
    );
    // The same for a `for` variable: a bound error is reported before the clash.
    refused(
        &body("for lo: u4 in 0..16 { } return 0;"),
        "E01-literal-range",
    );
    // With a valid initialiser or bounds the clash is E12 as before.
    refused(&body("let hi: u4 = 1; return 0;"), "E12-duplicate-local");
    refused(
        &body("for lo: u4 in 0..3 { } return 0;"),
        "E12-duplicate-local",
    );
    // A reserved word still wins over everything.
    refused(&body("let u4: u8 = 300; return 0;"), "E26-syntax");
    refused(&body("for u4: u8 in 0..300 { } return 0;"), "E26-syntax");
    refused(&body("for bcd: u8 in 0..3 { } return 0;"), "E26-syntax");
}

#[test]
fn a_reserved_name_beats_e28_like_the_oracle() {
    // In nib-semantics a reserved word is a parse error, so it is E26 even
    // when the same program also mixes precedence levels.
    refused(
        &body("let bool: u4 = lo(1 + 2 & 3); return 0;"),
        "E26-syntax",
    );
    refused(&body("let break: u8 = 1 + 2 & 3; return 0;"), "E26-syntax");
    refused(
        "fn f(continue: u8) -> u8 { return continue + 1 & 3; } fn main() -> u8 { return 0; }",
        "E26-syntax",
    );
    // The type keywords in `type` positions are not names.
    accepted(&body(
        "let a: u4 = 1; let b: bcd = 2; let c: bool = a == 1; return 0;",
    ));
}
