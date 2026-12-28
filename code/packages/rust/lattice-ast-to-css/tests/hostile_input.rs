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
    MAX_EXPANSION_DEPTH, MAX_EXPANSION_WORK, MAX_SCOPE_BYTES, MAX_VALUE_BYTES,
};
use coding_adventures_lattice_ast_to_css::{transform_lattice, transform_lattice_minified, Transformer};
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
const SCOPE: (&str, usize) = ("live scope bytes", MAX_SCOPE_BYTES);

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

// ===========================================================================
// Scopes: shared, not copied
// ===========================================================================
//
// A child scope used to be a deep copy of every scope above it.  Memory and
// time were then (bytes declared) x (blocks entered), and neither factor was
// charged.  The two shapes below are the ones that broke it.

/// `count` local variables, each a copy of one `value_len`-byte string,
/// followed by `depth` nested rules.
fn large_locals_under_nested_rules(value_len: usize, count: usize, depth: usize) -> String {
    let mut decls = format!("$a: {};\n", "a".repeat(value_len));
    for i in 0..count {
        decls.push_str(&format!("$v{i}: $a;\n"));
    }
    let nested = nest_in("", "y {\n", "}\n", depth, "k: v;\n", "");
    format!("x {{\n{decls}{nested}}}\n")
}

/// Run the transformer itself, so that its scope-byte peak can be read.
fn transform_measured(src: &str) -> (Result<(), LatticeError>, usize) {
    let ast = coding_adventures_lattice_parser::try_parse_lattice(src).expect("parses");
    let mut transformer = Transformer::new();
    let result = transformer.transform(ast).map(|_| ());
    (result, transformer.peak_scope_bytes())
}

/// 80 KB of source that asked for more than 6 GB and aborted the process.
#[test]
fn large_locals_under_nested_blocks_are_refused_with_bounded_memory() {
    let src = large_locals_under_nested_rules(60_000, 1800, 36);
    let (result, peak) = on_small_stack(move || transform_measured(&src));
    match result {
        Err(LatticeError::LimitExceeded { what, limit }) => {
            assert_eq!((what, limit), SCOPE);
        }
        other => panic!("expected the scope limit, got {other:?}"),
    }
    assert!(peak <= MAX_SCOPE_BYTES, "peak {peak}");
}

/// The same shape small enough to compile: nesting must not multiply the
/// bytes that are alive.
#[test]
fn nesting_does_not_multiply_live_scope_bytes() {
    let flat = large_locals_under_nested_rules(10_000, 100, 1);
    let deep = large_locals_under_nested_rules(10_000, 100, 36);
    let ((flat_result, flat_peak), (deep_result, deep_peak)) =
        on_small_stack(move || (transform_measured(&flat), transform_measured(&deep)));
    flat_result.expect("fits");
    deep_result.expect("fits");
    assert!(flat_peak > 100 * 10_000, "{flat_peak}");
    assert_eq!(flat_peak, deep_peak);
}

/// A binding's bytes come back when its scope ends, or when it is replaced, so
/// a loop may rebind far more than the limit over its lifetime.
#[test]
fn released_bindings_do_not_count_against_the_scope_limit() {
    let src = format!(
        "$a: {};\n@for $i from 1 through 1000 {{ .c {{ $b: $a; $b: $a; k: v; }} }}",
        "a".repeat(30_000)
    );
    let (result, peak) = transform_measured(&src);
    result.expect("1000 short-lived 30 KB bindings are about 60 MB in total");
    assert!(peak < 200_000, "{peak}");
}

/// Thousands of globals and a long loop: 43 KB of source that ran for three
/// minutes, because every iteration copied every global uncharged.  It now
/// costs what the work budget says it costs.
#[test]
fn many_globals_under_a_long_loop_cost_only_the_work_charged() {
    let mut src = String::new();
    for i in 0..4000 {
        src.push_str(&format!("$v{i}: a;\n"));
    }
    src.push_str("x { @for $i from 1 through 100000 { k: v; } }\n");
    match transform_measured(&src).0 {
        Ok(()) => {}
        Err(LatticeError::LimitExceeded { what, limit }) => assert_eq!((what, limit), WORK),
        Err(other) => panic!("unexpected {other:?}"),
    }
}

/// The one copy left is writing to a frame that is still shared: `!global`
/// from inside a function, whose scope holds on to the globals.  It copies an
/// entry per global, so it must be charged per entry.
#[test]
fn repeated_global_writes_from_a_function_are_charged_per_entry() {
    let mut src = String::new();
    for i in 0..4000 {
        src.push_str(&format!("$v{i}: a;\n"));
    }
    src.push_str("@function f() { $v0: b !global; @return 1; }\n");
    src.push_str("x { @for $i from 1 through 100000 { k: f(); } }\n");
    assert_limit(src, WORK);
}

/// One `@if` whose condition looks `$name` up `terms` times.
fn long_condition(name: &str, terms: usize) -> String {
    format!("@if {name}{} {{ k: v; }}", format!(" and {name}").repeat(terms - 1))
}

/// A value the evaluator looks up is a copy too.  There is no loop here and
/// the condition is small, so only the charge per lookup can spend the budget:
/// 3000 lookups of 60 KB are about 2.8 million units.  The control is the same
/// stylesheet with a tiny value, which shows that everything else is far under.
#[test]
fn evaluator_lookups_of_large_values_are_charged() {
    let src = |len: usize| {
        format!("$a: {};\nx {{ {} }}", "a".repeat(len), long_condition("$a", 3000))
    };
    transform_lattice(&src(1)).expect("the condition alone is cheap");
    assert_limit(src(60_000), WORK);
}

/// A parameter bound to 250 copies of a large variable was 15 MB, and each of
/// the 20000 lookups in the `@if` copied all of it, uncharged: 24 seconds for
/// 200 KB of source.  A parameter is now held to the value limit, and the
/// lookups of one that fits are charged.
#[test]
fn long_condition_over_a_large_argument_is_refused() {
    let big = "a".repeat(60_000);
    let condition = long_condition("$p", 20_000);
    for (copies, expected) in [(250, VALUE), (1, WORK)] {
        let args = "$a ".repeat(copies);
        assert_limit(
            format!("$a: {big};\n@mixin m($p) {{ {condition} }}\nx {{ @include m({args}); }}"),
            expected,
        );
    }
}

/// `@else if` conditions go the same way as `@if`.
#[test]
fn else_if_lookups_are_charged() {
    let condition = long_condition("$a", 3000).replacen("@if", "@if 0 { } @else if", 1);
    assert_limit(format!("$a: {};\nx {{ {condition} }}", "a".repeat(60_000)), WORK);
}

/// Each level of `@if` used to copy every branch below it, uncharged, on every
/// loop iteration: 10 KB of source ran for 39 seconds before the work limit.
/// The body is now copied once per iteration, and paid for, at any depth.
#[test]
fn nested_control_flow_does_not_recopy_its_body() {
    let src = |depth: usize, iterations: usize| {
        let unused = format!("@if 0 {{ {} }}", "k: v;".repeat(2000));
        let body = nest_in("", "@if 1 {", "}", depth, &unused, "");
        format!("x {{ @for $i from 1 through {iterations} {{ {body} }} }}")
    };
    assert_limit(src(25, 100), WORK);

    // Twenty-four more levels add only their own few nodes to each iteration.
    let (shallow, deep) = on_small_stack(move || {
        let work = |source: String| {
            let ast = coding_adventures_lattice_parser::try_parse_lattice(&source).expect("parses");
            let mut transformer = Transformer::new();
            transformer.transform(ast).expect("fits in the budget");
            transformer.expansion_work()
        };
        (work(src(1, 10)), work(src(25, 10)))
    });
    assert!(deep < shallow + shallow / 5, "{shallow} then {deep}");
}

/// The "did you mean" hint compared the whole of two 100 KB names.
#[test]
fn long_unknown_mixin_name_gets_no_quadratic_suggestion() {
    let src = format!(
        "@mixin {} {{ }} x {{ @include {}; }}",
        "a".repeat(100_000),
        "b".repeat(100_000)
    );
    match error_of(src) {
        LatticeError::UndefinedMixin { suggestion, .. } => assert_eq!(suggestion, None),
        other => panic!("expected an undefined mixin, got {other:?}"),
    }
}

/// Sharing frames must not change what a name means.
#[test]
fn scoping_rules_survive_sharing() {
    for (src, expected) in [
        // A local write does not reach the outer scope.
        ("$c: red; a { $c: blue; x: $c; } b { x: $c; }", "a{x:blue;}b{x:red;}"),
        // `!default` sees an inherited name and leaves it alone.
        ("$c: red; a { $c: blue !default; x: $c; }", "a{x:red;}"),
        // Rules see the globals as they were when expansion began.
        ("$c: red; a { $c: blue !global; x: $c; } b { x: $c; }", "a{x:red;}b{x:red;}"),
        // A function called afterwards sees the `!global` write.
        (
            "$c: red; @function f() { @return $c; } a { $c: blue !global; x: f(); }",
            "a{x:blue;}",
        ),
        // `@content` sees the scope of the `@include`, not of the mixin.
        (
            "@mixin m { $c: green; @content; } a { $c: blue; @include m { x: $c; } }",
            "a{x:blue;}",
        ),
    ] {
        let css = transform_lattice_minified(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert_eq!(css.trim(), expected, "{src}");
    }
}
