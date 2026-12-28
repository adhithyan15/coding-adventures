//! Hostile-input sweep, end to end: Lattice text in, CSS out (issue #21902,
//! LP-4b; epic #21869).
//!
//! # Contract under test
//!
//! > any input yields `Ok` or `Err`; never a panic, never a stack overflow,
//! > never unbounded memory.
//!
//! The parser's sweep (`lattice-parser/tests/hostile_input.rs`) stops at the
//! AST.  Most of what can go wrong with hostile Lattice happens *after* a
//! successful parse, while the compiler expands mixins, loops and built-in
//! functions, so this file drives `transform_lattice` all the way to CSS.
//!
//! A panic fails a test on its own (no `catch_unwind`) and a stack overflow
//! aborts the test binary, so *returning* is the proof.  No wall-clock bound
//! is asserted.

use coding_adventures_lattice_ast_to_css::errors::LatticeError;
use coding_adventures_lattice_ast_to_css::transformer::{
    MAX_EXPANSION_DEPTH, MAX_EXPANSION_WORK, MAX_VALUE_BYTES,
};
use coding_adventures_lattice_ast_to_css::{transform_lattice, transform_lattice_minified};
use hostile_input_mutations::{
    delete_each, duplicate_each, locate_spans, nest_in, prefixes, unterminated_variants,
};

/// Valid stylesheets.  The first eight are the parser sweep's; the rest reach
/// compiler paths those do not (colours, strings, `@while`, `@each`,
/// `@content`, maps).
const FIXTURES: &[&str] = &[
    "$c: red;",
    "h1 { color: red; } a:hover { b: c; }",
    "@mixin b($x, $y: 1) { a: $x; }\n.c { @include b(red); }",
    "@if $t == d { a { b: c; } } @else { a { b: c; } }",
    "@for $i from 1 through 3 { .i { m: 4px; } }",
    "@function s($n) { @return $n * 8px; }",
    "@use \"c\";",
    "a { c: rgb(1, 0, 0); w: 1px + 2px; }",
    "a { c: lighten(#abc, 10%); d: mix(#000000, #ffffff, 50%); }",
    "a { t: type-of(\"x\"); u: unit(1px); n: nth(1, 1); }",
    "$i: 1; @while $i < 3 { a { w: $i; } $i: $i + 1; }",
    "@each $c in red, blue { .x { color: $c; } }",
    "@mixin m { @content; } .a { @include m { b: c; } }",
    "@function f($a) { @return $a; } a { w: f(2px); }",
];

const HOSTILE_SNIPPETS: &[&str] = &[
    "$", "@", "#", "\0", "\u{e9}", "\u{1f600}", "\u{feff}", "\"", "'", "\\", "&", "{", "}", "(",
    ")", "[", "]", "/*", ";", "#{", "//", "@include", "\"#\u{e9}\"", "'\"'", "99999999999999999999",
];

/// Compile both ways; only returning matters.
fn compile(src: &str) {
    let _ = transform_lattice(src);
    let _ = transform_lattice_minified(src);
}

/// Run `f` on a thread with an explicit 2 MiB stack (the default for spawned
/// threads), so a depth limit that trips too late aborts here.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("hostile input must not panic")
}

#[test]
fn fixtures_compile() {
    for src in FIXTURES {
        transform_lattice(src).unwrap_or_else(|e| panic!("fixture must compile: {src:?}: {e}"));
    }
}

#[test]
fn truncation_at_every_prefix() {
    for src in FIXTURES {
        for p in prefixes(src, 1) {
            compile(p);
        }
    }
}

#[test]
fn delete_and_duplicate_each_token() {
    for src in FIXTURES {
        let values: Vec<String> = coding_adventures_lattice_lexer::tokenize_lattice(src)
            .into_iter()
            .map(|t| t.value)
            .collect();
        let refs: Vec<&str> = values.iter().map(String::as_str).collect();
        let spans = locate_spans(src, &refs);
        for m in delete_each(src, &spans).chain(duplicate_each(src, &spans)) {
            compile(&m);
        }
    }
}

#[test]
fn unterminated_delimiters() {
    let pairs = [('(', ')'), ('{', '}'), ('[', ']'), ('"', '"'), ('\'', '\'')];
    for src in FIXTURES {
        for m in unterminated_variants(src, &pairs) {
            compile(&m);
        }
    }
}

#[test]
fn hostile_snippets_spliced_at_every_char_boundary() {
    for src in [
        "$c: 1; a { b: $c; }",
        "a { c: lighten(#abc, 1%); t: type-of(\"x\"); }",
        "@for $i from 1 through 2 { a { b: $i; } }",
    ] {
        let ends = std::iter::once(src.len());
        for at in src.char_indices().map(|(i, _)| i).chain(ends) {
            for h in HOSTILE_SNIPPETS {
                compile(&format!("{}{h}{}", &src[..at], &src[at..]));
            }
        }
    }
}

#[test]
fn deeply_nested_source() {
    for (open, close) in [("a {", "}"), ("@if 1 {", "}"), ("@media screen {", "}")] {
        let src = nest_in("", open, close, 100_000, "a { b: c }", "");
        on_small_stack(move || compile(&src));
    }
    // Just inside the parser's own cap, so the compiler sees the deepest AST.
    for n in [50, 90, 150, 199] {
        let src = nest_in("", "a {", "}", n, "b: c;", "");
        on_small_stack(move || compile(&src));
    }
}

// ===========================================================================
// Regressions: one per way the sweep (or a reading of the compiler) broke it
// ===========================================================================

/// The error a source must produce, compiled on a 2 MiB stack.
fn error_of(src: String) -> LatticeError {
    on_small_stack(move || transform_lattice(&src).expect_err("hostile source must be refused"))
}

fn assert_limit(src: String, expected: (&'static str, usize)) {
    match error_of(src) {
        LatticeError::LimitExceeded { what, limit } => assert_eq!((what, limit), expected),
        other => panic!("expected a {} limit, got {other:?}", expected.0),
    }
}

const DEPTH: (&str, usize) = ("expansion depth", MAX_EXPANSION_DEPTH);
const WORK: (&str, usize) = ("expansion work", MAX_EXPANSION_WORK);
const VALUE: (&str, usize) = ("value length", MAX_VALUE_BYTES);

/// Truncated, unbalanced or unlexable text used to panic inside
/// `parse_lattice`; these are inputs from the sweep above.
#[test]
fn lex_and_parse_errors_are_typed() {
    for src in ["$c: red", "h1 { color: red; ", "a { b: c; } }", "$c: 1; a { b: $c; }\0", "\""] {
        assert!(
            matches!(error_of(src.to_string()), LatticeError::Parse { .. }),
            "{src:?}"
        );
    }
}

/// `#€` is three bytes and one character; the colour code sliced it by byte.
#[test]
fn non_ascii_colour_text_is_a_type_error() {
    let err = error_of("a { c: lighten(\"#\u{20ac}\", 1%); }".to_string());
    assert!(matches!(err, LatticeError::TypeError { .. }), "{err:?}");
}

/// A value that is a single `"` satisfied both "starts with a quote" and "ends
/// with a quote", so `[1..len - 1]` sliced backwards.
#[test]
fn lone_quote_argument_does_not_panic() {
    for src in ["a { t: type-of('\"'); }", "$q: '\"'; a { t: unit($q); }"] {
        compile(src);
    }
}

/// `@for ... through <huge>` overflowed `to + 1`.
#[test]
fn huge_for_bound_is_a_range_error() {
    let err = error_of("@for $i from 1 through 99999999999999999999 { a { b: c; } }".to_string());
    assert!(matches!(err, LatticeError::Range { .. }), "{err:?}");
}

#[test]
fn huge_and_nested_loops_hit_the_work_limit() {
    assert_limit("@for $i from 1 through 1000000000 { }".to_string(), WORK);
    assert_limit(
        "@for $i from 0 to 100000 { @for $j from 0 to 100000 { a { b: $j; } } }".to_string(),
        WORK,
    );
}

/// Each mixin includes the next one twice: 2^40 expansions from 40 lines.
#[test]
fn exponential_mixin_chain_hits_the_work_limit() {
    let mut src = String::from("@mixin m0 { b: c; }\n");
    for i in 1..40 {
        let j = i - 1;
        src.push_str(&format!("@mixin m{i} {{ @include m{j}; @include m{j}; }}\n"));
    }
    src.push_str("a { @include m39; }");
    assert_limit(src, WORK);
}

/// `@content` inside its own content block expanded itself forever.
#[test]
fn self_referential_content_block_hits_the_depth_limit() {
    let src = "@mixin m { @content; } .a { @include m { @content; } }";
    assert_limit(src.to_string(), DEPTH);
}

/// No mixin repeats, so cycle detection cannot help; only depth can.
#[test]
fn long_mixin_chain_hits_the_depth_limit() {
    for body in ["@include m{n};", "a { @include m{n}; }"] {
        let mut src = String::new();
        for i in 0..2000 {
            let next = body.replace("{n}", &(i + 1).to_string());
            src.push_str(&format!("@mixin m{i} {{ {next} }}\n"));
        }
        src.push_str("@mixin m2000 { b: c; }\na { @include m0; }");
        assert_limit(src, DEPTH);
    }
}

/// The same chain through each construct that adds its own stack frames: the
/// depth limit must trip before a 2 MiB stack does, whichever path recurses.
#[test]
fn long_chains_through_every_construct_hit_the_depth_limit() {
    for body in [
        "@if 1 { @include m{n}; }",
        "@for $i from 1 through 1 { @include m{n}; }",
        "@each $c in red { @include m{n}; }",
        "@while 1 == 1 { @include m{n}; }",
        "@include w{i} { @include m{n}; }",
        "@at-root { @include m{n}; }",
        "@media screen { a { @include m{n}; } }",
    ] {
        let mut src = String::new();
        for i in 0..400 {
            // A distinct `@content` wrapper per level, so that cycle detection
            // does not refuse the chain before the depth limit does.
            src.push_str(&format!("@mixin w{i} {{ @content; }}\n"));
            let next = body
                .replace("{n}", &(i + 1).to_string())
                .replace("{i}", &i.to_string());
            src.push_str(&format!("@mixin m{i} {{ {next} }}\n"));
        }
        src.push_str("@mixin m400 { b: c; }\na { @include m0; }");
        assert_limit(src, DEPTH);
    }
}

#[test]
fn long_function_chain_is_refused() {
    let mut src = String::new();
    for i in 0..2000 {
        let j = i + 1;
        src.push_str(&format!("@function f{i}() {{ $x: f{j}(); @return $x; }}\n"));
    }
    src.push_str("@function f2000() { @return 1; }\na { w: f0(); }");
    on_small_stack(move || compile(&src));
}

/// A mixin chain passing `$a $a` doubles an argument at every step.
#[test]
fn doubling_values_hit_the_value_limit() {
    let mut args = String::new();
    for i in 0..30 {
        let j = i + 1;
        args.push_str(&format!("@mixin m{i}($a) {{ @include m{j}($a $a); }}\n"));
    }
    args.push_str("@mixin m30($a) { b: $a; }\na { @include m0(xxxxxxxx); }");
    assert_limit(args, VALUE);
}

/// The limits must not reject what a person would write.
#[test]
fn ordinary_deep_and_looping_stylesheets_still_compile() {
    let nested = nest_in("", "a {", "}", 39, "b: c;", "");
    on_small_stack(move || transform_lattice(&nested).map(|_| ())).expect("39 nested rules: as deep as the parser accepts");
    let looped = "@for $i from 1 through 2000 { .c { w: $i; h: $i; } }";
    transform_lattice(looped).expect("2000 generated rules");
}
