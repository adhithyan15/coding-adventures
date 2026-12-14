//! NIB00 N17: the conversion built-ins (14a) and the refusal of mixed
//! precedence, E28 (14b).  Both were accepted by the owner on 2026-12-14.
//!
//! Layout: lexing and parsing hygiene, every built-in on boundary values,
//! misuse refusals (arity, argument type, literal range, name clashes), the
//! built-ins nested inside expressions, and every E28 shape, refused and
//! accepted.

mod common;
use common::*;
use nib_semantics::RefusalId::*;
use nib_semantics::{call, run, CallOutcome, Outcome, Ty};

// ---- 14a: values ---------------------------------------------------------------

/// Run `return widen(EXPR);` style bodies: the value of a `u4`-typed built-in
/// call, seen through `widen` so `main` can return it as a `u8`.
fn u4_of(call_src: &str) -> u8 {
    run_body(&format!("let r: u4 = {call_src}; return widen(r);"))
}

#[test]
fn lo_is_the_low_nibble_on_boundary_values() {
    for (x, want) in [
        (0u8, 0u8),
        (15, 15),
        (16, 0),
        (0xAB, 11),
        (0xF0, 0),
        (0xFF, 15),
        (255, 15),
    ] {
        assert_eq!(u4_of(&format!("lo({x})")), want, "lo({x})");
    }
}

#[test]
fn hi_is_the_high_nibble_on_boundary_values() {
    for (x, want) in [
        (0u8, 0u8),
        (15, 0),
        (16, 1),
        (0xAB, 10),
        (0xF0, 15),
        (0xFF, 15),
        (255, 15),
    ] {
        assert_eq!(u4_of(&format!("hi({x})")), want, "hi({x})");
    }
}

#[test]
fn widen_is_zero_extension_on_boundary_values() {
    for x in [0u8, 1, 9, 15] {
        assert_eq!(run_body(&format!("return widen({x});")), x, "widen({x})");
    }
}

#[test]
fn digit_is_the_bcd_value_on_boundary_values() {
    for x in [0u8, 1, 9] {
        assert_eq!(u4_of(&format!("digit({x})")), x, "digit({x})");
    }
}

#[test]
fn builtins_agree_with_their_definitions_for_every_input() {
    // One program per built-in, called through `call` on every value of the
    // parameter type (256, 256, 16 and 10 inputs).
    let src = "
fn flo(x: u8) -> u4 { return lo(x); }
fn fhi(x: u8) -> u4 { return hi(x); }
fn fwiden(x: u4) -> u8 { return widen(x); }
fn fdigit(x: bcd) -> u4 { return digit(x); }
fn main() -> u8 { return 0; }";
    let p = accept(src);
    let ask = |f: &str, ty: Ty, n: u8| match call(&p, f, &[val(ty, n)], 10_000) {
        CallOutcome::Returned { value: Some(v), .. } => v,
        other => panic!("unexpected {other:?}"),
    };
    for x in 0..=255u8 {
        assert_eq!(ask("flo", Ty::U8, x), val(Ty::U4, x % 16));
        assert_eq!(ask("fhi", Ty::U8, x), val(Ty::U4, x / 16));
    }
    for x in 0..=15u8 {
        assert_eq!(ask("fwiden", Ty::U4, x), val(Ty::U8, x));
    }
    for x in 0..=9u8 {
        assert_eq!(ask("fdigit", Ty::Bcd, x), val(Ty::U4, x));
    }
}

#[test]
fn builtin_result_types_are_exact() {
    // Each result is usable at exactly its type and at no other (E02).
    accept(&body("let a: u4 = lo(1); let b: u4 = hi(1); let c: u8 = widen(1); let d: u4 = digit(1); return 0;"));
    for bad in [
        "let a: u8 = lo(1); return 0;",
        "let a: u8 = hi(1); return 0;",
        "let a: u4 = widen(1); return 0;",
        "let a: u8 = digit(1); return 0;",
        "let a: bcd = digit(1); return 0;",
    ] {
        assert_eq!(refusal_of(&body(bad)), E02TypeMismatch, "{bad}");
    }
}

// ---- 14a: nested inside expressions -------------------------------------------

#[test]
fn builtins_nest_inside_expressions() {
    // `lo` and `hi` take a u8 and give a u4; `widen` goes back.
    assert_eq!(run_body("return widen(hi(0xAB)) + widen(lo(0xAB));"), 21);
    assert_eq!(run_body("return widen(lo(widen(hi(0xAB)))) ;"), 10);
    assert_eq!(run_body("return widen(digit(9)) + 1;"), 10);
    // A built-in as an operand of every kind of operator, and as an argument
    // of a user function and of another built-in.
    assert_eq!(run_body("let x: u8 = 0xAB; return widen(hi(x)) << 1;"), 20);
    assert_eq!(
        run_body("let x: u8 = 0xAB; return (widen(lo(x)) & 3) + 1;"),
        4
    );
    assert_eq!(
        run_body("let x: u8 = 0xAB; if lo(x) > hi(x) { return 1; } return 0;"),
        1
    );
    assert_eq!(
        run_body("let x: u8 = 0xAB; if hi(x) == 10 && lo(x) == 11 { return 1; } return 0;"),
        1
    );
    assert_eq!(run_body("let x: u8 = 0xAB; return widen(~lo(x));"), 4);
    assert_eq!(run_body("let x: u4 = 3; return widen(x +? 15);"), 15);
    let src = "
fn twice(a: u4) -> u4 { return a +% a; }
fn main() -> u8 { return widen(twice(hi(0x35))) + widen(twice(lo(0x35))); }";
    assert_eq!(run_full(src), (16, statics(&[])));
    // In a `for` body and as the value of a static assignment.
    let src = "
static acc: u8 = 0;
fn main() -> u8 {
    for i: u8 in 0..4 { acc = acc + widen(lo(i * 0)); }
    return acc;
}";
    // `*` is not in v1 (E25): the unused example above must be refused.
    assert_eq!(refusal_of(src), E25NotInV1);
    let src = "
static acc: u8 = 0;
fn main() -> u8 {
    for i: u8 in 0..20 { acc = acc + widen(hi(i)); }
    return acc;
}";
    // hi(i) is 0 for 0..16 and 1 for 16..20: 4 in total.
    assert_eq!(run_full(src), (4, statics(&[("acc", 4)])));
}

#[test]
fn builtin_arguments_are_evaluated_left_to_right_with_side_effects_first() {
    // The argument is a call with a visible effect on a static: the effect
    // happens once, before the built-in is applied.
    let src = "
static n: u8 = 0;
fn bump() -> u8 { n = n + 1; return n + 0xF0; }
fn main() -> u8 { return widen(lo(bump())) + widen(hi(bump())); }";
    // bump() = 0xF1 then 0xF2: lo = 1, hi = 15.
    assert_eq!(run_full(src), (16, statics(&[("n", 2)])));
}

#[test]
fn builtin_calls_are_not_call_graph_edges() {
    // main -> f -> g is depth 2; adding built-in calls at every level must not
    // push it to 3 (N10, N17), and must not make anything recursive.
    let src = "
fn g(x: u8) -> u4 { return lo(x); }
fn f(x: u8) -> u4 { return hi(widen(g(x)) + x); }
fn main() -> u8 { return widen(f(0x21)); }";
    // g(0x21) = 1; hi(1 + 0x21 = 0x22) = 2.
    assert_eq!(run_full(src), (2, statics(&[])));
}

#[test]
fn builtin_calls_cost_fuel_like_any_expression() {
    let p = accept(&body("return widen(lo(0xFF));"));
    assert!(matches!(run(&p, 1_000_000), Outcome::Finished { .. }));
    assert!(matches!(run(&p, 1), Outcome::OutOfFuel));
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
    ] {
        let ty = if call.starts_with("widen") {
            "u8"
        } else {
            "u4"
        };
        assert_eq!(
            refusal_of(&body(&format!("let a: {ty} = {call}; return 0;"))),
            E07Arity,
            "{call}"
        );
    }
}

#[test]
fn builtin_argument_type_is_e08() {
    for (decl, call, ty) in [
        ("u4", "lo(x)", "u4"),
        ("u4", "hi(x)", "u4"),
        ("u8", "widen(x)", "u8"),
        ("u4", "digit(x)", "u4"),
        ("bcd", "lo(x)", "u4"),
        ("bool", "hi(x)", "u4"),
        ("u8", "digit(x)", "u4"),
        ("bcd", "widen(x)", "u8"),
        ("bool", "widen(x)", "u8"),
    ] {
        let src = body(&format!(
            "let x: {decl} = 1; let a: {ty} = {call}; return 0;"
        ));
        let src = if decl == "bool" {
            src.replace("= 1;", "= true;")
        } else {
            src
        };
        assert_eq!(refusal_of(&src), E08ArgType, "{src}");
    }
    // A void call is E23, as for any call argument.
    assert_eq!(
        refusal_of("fn v() { } fn main() -> u8 { let a: u4 = lo(v()); return 0; }"),
        E23VoidValue
    );
    // A bool where a number is wanted, as a literal, is E08 too.
    assert_eq!(
        refusal_of(&body("let a: u4 = lo(true); return 0;")),
        E08ArgType
    );
}

#[test]
fn builtin_literal_out_of_range_is_e01() {
    assert_eq!(
        refusal_of(&body("let a: u4 = lo(300); return 0;")),
        E01LiteralRange
    );
    assert_eq!(
        refusal_of(&body("let a: u4 = hi(256); return 0;")),
        E01LiteralRange
    );
    assert_eq!(
        refusal_of(&body("let a: u8 = widen(16); return 0;")),
        E01LiteralRange
    );
    assert_eq!(
        refusal_of(&body("let a: u4 = digit(10); return 0;")),
        E01LiteralRange
    );
    // And the largest literals that do fit are accepted.
    accept(&body(
        "let a: u4 = lo(255); let b: u8 = widen(15); let c: u4 = digit(9); return 0;",
    ));
}

#[test]
fn builtin_names_clash_with_declarations() {
    for name in ["lo", "hi", "widen", "digit"] {
        // A user fn, const or static of that name: E11.
        for decl in [
            format!("fn {name}() {{ }}"),
            format!("const {name}: u8 = 1;"),
            format!("static {name}: u8 = 0;"),
        ] {
            assert_eq!(
                refusal_of(&format!("{decl} fn main() -> u8 {{ return 0; }}")),
                E11DuplicateGlobal,
                "{decl}"
            );
        }
        // Declared after `main` too, and the built-in is the "first" declaration.
        assert_eq!(
            refusal_of(&format!(
                "fn main() -> u8 {{ return 0; }} fn {name}() {{ }}"
            )),
            E11DuplicateGlobal
        );
        // A local of that name: a let, a parameter, a `for` variable, in main or
        // in another function, in a nested block.
        for src in [
            format!("fn main() -> u8 {{ let {name}: u8 = 1; return 0; }}"),
            format!("fn f({name}: u8) -> u8 {{ return 0; }} fn main() -> u8 {{ return 0; }}"),
            format!("fn main() -> u8 {{ for {name}: u8 in 0..2 {{ }} return 0; }}"),
            format!("fn main() -> u8 {{ if true {{ let {name}: u4 = 1; }} return 0; }}"),
        ] {
            assert_eq!(refusal_of(&src), E12DuplicateLocal, "{src}");
        }
        // The name as a value or an assignment target: E09.
        for src in [
            format!("fn main() -> u8 {{ return {name}; }}"),
            format!("fn main() -> u8 {{ {name} = 1; return 0; }}"),
            format!("fn main() -> u8 {{ let a: u8 = {name} + 1; return 0; }}"),
        ] {
            assert_eq!(refusal_of(&src), E09UnknownName, "{src}");
        }
    }
    // Only the exact names are taken: near misses are ordinary identifiers.
    accept("fn lo2() { } const hi_ : u8 = 1; static Widen: u8 = 0; fn main() -> u8 { let digits: u8 = 1; let LO: u8 = 2; return 0; }");
}

#[test]
fn builtin_names_are_not_keywords() {
    // Lexer and parser hygiene (task item 3): `lo hi widen digit` lex as
    // identifiers, so the uses that are *syntactically* identifier uses parse and
    // reach the checker, which gives the semantic id, never E26 (syntax).
    for name in ["lo", "hi", "widen", "digit"] {
        for src in [
            format!("fn main() -> u8 {{ let {name}: u8 = 1; return 0; }}"),
            format!("fn {name}() {{ }} fn main() -> u8 {{ return 0; }}"),
            format!("fn main() -> u8 {{ return {name}; }}"),
            format!("fn main() -> u8 {{ {name} = 1; return 0; }}"),
        ] {
            assert_ne!(refusal_of(&src), E26Syntax, "{src}");
        }
    }
    // A call statement of a built-in parses; its value is discarded.
    accept(&body("lo(1); hi(2); widen(3); digit(4); return 0;"));
    // They are usable inside parentheses and as call arguments of user functions.
    accept("fn f(a: u4) -> u4 { return a; } fn main() -> u8 { let a: u4 = f((lo((0xFF)))); return widen(a); }");
}

// ---- 14b: refused shapes -------------------------------------------------------

fn e28(expr: &str) {
    // Every operand is a `u8` variable, so no other rule can fire.
    let src = body(&format!(
        "let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = {expr}; return d;"
    ));
    assert_eq!(refusal_of(&src), E28MixedPrecedence, "{expr}");
}

fn ok28(expr: &str, want: u8) {
    let src = body(&format!(
        "let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = {expr}; return d;"
    ));
    assert_eq!(run_full(&src), (want, statics(&[])), "{expr}");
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
                    // Whichever of the two binds tighter becomes the child, on
                    // the left or on the right of the other: both orders.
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
    // Operands that are calls or unary operations do not hide the mix.
    e28("a + ~b & c");
    e28("a + b & ~c");
    // In every statement position: return, argument, condition, assignment, bound.
    for src in [
        "let a: u8 = 1; let b: u8 = 2; return a + b & 3;",
        "let a: u8 = 1; let b: u8 = 2; let c: u8 = a; c = a & b + 1; return c;",
        "let a: u8 = 1; let b: u8 = 2; if a + b & 3 == 3 { return 1; } return 0;",
        "let a: u8 = 1; let b: u8 = 2; if (a << 1 + b) == 3 { return 1; } return 0;",
        "let a: u8 = 1; return widen(lo(a + 1 & 3));",
    ] {
        assert_eq!(refusal_of(&body(src)), E28MixedPrecedence, "{src}");
    }
    // Literal-only expressions, which the typing walk never takes apart.
    for src in [
        "let a: u8 = 1 + 2 & 3; return a;",
        "let a: u8 = 1 & 2 + 3; return a;",
        "let a: u8 = 1 << 2 + 3; return a;",
        "let a: u4 = 1 + 2 & 3; return 0;",
        "return 1 + 2 & 3;",
        "if 1 + 2 & 3 == 3 { return 1; } return 0;",
    ] {
        assert_eq!(refusal_of(&body(src)), E28MixedPrecedence, "{src}");
    }
    // In globals and in `for` bounds.
    assert_eq!(
        refusal_of("const K: u8 = 1 + 2 & 3; fn main() -> u8 { return K; }"),
        E28MixedPrecedence
    );
    assert_eq!(
        refusal_of("static s: u8 = 1 & 2 + 3; fn main() -> u8 { return 0; }"),
        E28MixedPrecedence
    );
    assert_eq!(
        refusal_of(&body("for i: u8 in 0..1 + 2 & 3 { } return 0;")),
        E28MixedPrecedence
    );
    // In a function other than `main`, and in dead code.
    assert_eq!(
        refusal_of("fn f(a: u8) -> u8 { return a + 1 & 3; } fn main() -> u8 { return 0; }"),
        E28MixedPrecedence
    );
}

#[test]
fn e28_wins_over_a_type_error_in_the_same_expression() {
    // E28 is decided on the shape of the tree before any typing.  This pins
    // the reference implementation's choice only: NIB00 leaves the id of a
    // program with two violations unspecified (catalogue preamble), so a
    // conformance harness must not judge a backend on this case.
    assert_eq!(
        refusal_of(&body(
            "let x: u4 = 1; let y: u8 = 1; let z: u8 = x + y & 3; return z;"
        )),
        E28MixedPrecedence
    );
}

// ---- 14b: accepted shapes ------------------------------------------------------

#[test]
fn e28_same_level_chains_are_accepted() {
    ok28("a + b - c", 0); // (1 + 2) - 3
    ok28("a +% b +? c", 6);
    ok28("a - b +% c", 2); // 1 - 2 wraps to 255; + 3 wraps to 2
    ok28("a & b | c", 3); // (1 & 2) | 3
    ok28("a | b ^ c", 0); // (1 | 2) ^ 3
    ok28("a ^ b & c", 3); // (1 ^ 2) & 3
    ok28("a << 1 << 2", 8); // (1 << 1) << 2
}

#[test]
fn e28_parenthesised_mixes_are_accepted_in_both_positions() {
    ok28("(a + b) & c", 3);
    ok28("a + (b & c)", 3);
    ok28("(a & b) + c", 3);
    ok28("a & (b + c)", 1);
    ok28("(a << 1) + b", 4);
    ok28("a + (b << 1)", 5);
    ok28("(a + b) << 1", 6);
    ok28("a << (b + c)", 32);
    ok28("(a & b) << c", 0);
    // The unary child between two levels: still a mix on the other side.
    e28("a << ~b & 1");
    ok28("a & (b << c)", 0);
    // Redundant and nested parentheses, and parentheses around the whole.
    ok28("((a + b)) & c", 3);
}

#[test]
fn e28_unary_and_comparison_children_between_levels_are_accepted() {
    // `~` is level 8: not part of the rule.
    ok28("~a & b", 2);
    ok28("a + ~b", 254);
    ok28("a & ~b", 1);
}

#[test]
fn e28_levels_separated_by_a_comparison_or_logic_are_accepted() {
    // Two separate operands of `<`: no parent and child between levels 5 and 7.
    let src = body("let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = 3; if a + b < c & d { return 1; } return 0;");
    assert_eq!(run_full(&src).0, 0); // 3 < (3 & 3) is false
    let src =
        body("let a: u8 = 1; let b: u8 = 2; if a + b == 3 && a & b == 0 { return 1; } return 0;");
    assert_eq!(run_full(&src).0, 1);
    let src =
        body("let a: u8 = 1; let b: u8 = 2; if a << 1 == b || a + 1 == b { return 1; } return 0;");
    assert_eq!(run_full(&src).0, 1);
}

#[test]
fn e28_mixing_through_a_call_argument_is_not_a_direct_operand() {
    // The inner expression is an argument, not an operand of the outer `+`.
    ok28("widen(lo(a + b)) + (c & 1)", 4);
    let src = "fn f(x: u8) -> u8 { return x + 1; } fn main() -> u8 { let a: u8 = 6; return f(a & 3) + 1; }";
    assert_eq!(run_full(src).0, 4);
}

#[test]
fn e28_long_chains_do_not_overflow_or_blow_up() {
    // A long same-level chain (the checker walks the arena linearly) is fine,
    // and a mix at the very end of a long chain is still found.
    let ok = ["a"; 200].join(" + ");
    ok28(&ok, 200);
    let bad = format!("{} & b", ok);
    e28(&bad);
    let bad = format!("b & {}", ok);
    e28(&bad);
}

// ---- the first-violation order: names vs E28 ------------------------------------

#[test]
fn n17_programs_from_the_spec_are_accepted() {
    // Row-by-row "Accepted" list of the E28 catalogue entry.
    ok28("(a + b) & c", 3);
    ok28("a + (b & c)", 3);
    ok28("a + b - c", 0);
    ok28("a & b | c", 3);
    ok28("~a & b", 2);
}
