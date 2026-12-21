//! # An unterminated template leaves the template modes at a bare `}`
//!
//! Issue #21923. In es2015–es2025, `TEMPLATE_HEAD` (`` `${ ``) switches the
//! lexer into the flat `template` mode. There a `}` is first tried as
//! `TEMPLATE_MIDDLE` or `TEMPLATE_TAIL`, and both patterns scan forward for a
//! backtick or another `${`. In an unterminated template neither exists, so
//! each attempt reads to the end of the input, fails, and the `}` falls back
//! to `RBRACE`.
//!
//! The grammars answer that bare `RBRACE` with `set-mode div`:
//!
//! ```text
//! on RBRACE in template     -> set-mode div
//! on RBRACE in template_div -> set-mode div
//! ```
//!
//! Without those rules the lexer stayed in `template`, so every later `}`
//! repeated both forward scans: `n` braces cost O(n²).
//!
//! ## What this binary can and cannot show
//!
//! The generic Rust lexer also keeps a template-depth stack (gap-044b in
//! `lexer/src/grammar_lexer.rs`). While a `}` arrives at the brace depth where
//! the open `${` began, it forces the `template`/`template_div` pattern group
//! whatever the current mode is. Brace depth saturates at zero, so in
//! `` `${ }}}…`` every `}` arrives at depth 0 and still gets the forward scans:
//! that input stays quadratic in this port even with the grammar rules, and
//! the test for it is `#[ignore]`d below until the shared lexer pops the
//! stack at a failed close.
//!
//! The grammar rules do decide every case where the depth no longer matches.
//! `` {`${ }}}…`` opens the substitution at depth 1: the first `}` is tried as
//! MIDDLE/TAIL, fails, lexes as `RBRACE` and drops the depth to 0, and from
//! then on only the mode decides. Before the fix that input was quadratic too
//! (16,000 braces took 470 ms, 100,000 several seconds in release); with it,
//! linear.
//!
//! The deterministic check is the mode after the bare `RBRACE`: in `div` (and
//! in `template_div`, which the depth stack picks at depth 0) a `/` lexes as
//! `SLASH`, but in `template`, which inherits the default patterns where
//! `REGEX` comes first, `/x/` lexes as one `REGEX`.

use std::time::{Duration, Instant};

use coding_adventures_javascript_lexer::tokenize_javascript;

const MODE_VERSIONS: [&str; 11] = [
    "es2015", "es2016", "es2017", "es2018", "es2019", "es2020", "es2021", "es2022", "es2023",
    "es2024", "es2025",
];

/// The effective type names of `source`'s tokens, space-separated.
fn types(source: &str, version: &str) -> String {
    tokenize_javascript(source, version)
        .unwrap_or_else(|e| panic!("{version} {source:?}: {e}"))
        .iter()
        .map(|t| t.effective_type_name().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_bare_rbrace_in_a_template_mode_switches_to_div() {
    for version in MODE_VERSIONS {
        for (source, want) in [
            ("`${ } /x/", "TEMPLATE_HEAD RBRACE SLASH NAME SLASH EOF"),
            (
                "`${ a } /x/",
                "TEMPLATE_HEAD NAME RBRACE SLASH NAME SLASH EOF",
            ),
            (
                "{`${ } /x/",
                "LBRACE TEMPLATE_HEAD RBRACE SLASH NAME SLASH EOF",
            ),
        ] {
            assert_eq!(
                types(source, version),
                want,
                "{version} {source:?}: a REGEX here means the bare RBRACE stayed in a template mode"
            );
        }
    }
}

/// Positive control: a `}` that closes a substitution still lexes as
/// TEMPLATE_MIDDLE/TAIL, including the cases the depth stack exists for.
#[test]
fn valid_templates_still_lex() {
    let cases = [
        ("`${a}`", "TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF"),
        ("`${}`", "TEMPLATE_HEAD TEMPLATE_TAIL EOF"),
        (
            "`x${a}y${b}z`",
            "TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF",
        ),
        (
            "`${a}` / 2",
            "TEMPLATE_HEAD NAME TEMPLATE_TAIL SLASH NUMBER EOF",
        ),
        (
            "`a${`b${c}d`}e`",
            "TEMPLATE_HEAD TEMPLATE_HEAD NAME TEMPLATE_TAIL TEMPLATE_TAIL EOF",
        ),
        (
            "`${ {a:1}.a }`",
            "TEMPLATE_HEAD LBRACE NAME COLON NUMBER RBRACE DOT NAME TEMPLATE_TAIL EOF",
        ),
        (
            "`${ () => { return 1 } }`",
            "TEMPLATE_HEAD LPAREN RPAREN ARROW LBRACE KEYWORD NUMBER RBRACE TEMPLATE_TAIL EOF",
        ),
    ];
    for version in MODE_VERSIONS {
        for (source, want) in cases {
            assert_eq!(types(source, version), want, "{version} {source:?}");
        }
    }
}

/// Lex `prefix`, `` `${ `` and `n` braces; check the stream; return the time.
fn lex_unterminated(version: &str, prefix: &str, n: usize) -> Duration {
    let source = format!("{prefix}`${{{}", "}".repeat(n));
    let start = Instant::now();
    let tokens =
        tokenize_javascript(&source, version).unwrap_or_else(|e| panic!("{version} n={n}: {e}"));
    let elapsed = start.elapsed();
    let lead = usize::from(!prefix.is_empty());
    assert_eq!(tokens.len(), lead + n + 2, "{version} n={n}: token count");
    assert_eq!(tokens[lead].effective_type_name(), "TEMPLATE_HEAD");
    assert!(
        tokens[lead + 1..=lead + n]
            .iter()
            .all(|t| t.effective_type_name() == "RBRACE"),
        "{version} n={n}: every brace lexes as RBRACE"
    );
    assert_eq!(tokens[lead + n + 1].effective_type_name(), "EOF");
    elapsed
}

/// `{` + `` `${ `` + 100,000 braces, in the oldest and newest edition. The
/// deterministic test above covers all eleven; this one is about cost.
///
/// A 40,000-brace probe runs first so a regression fails in seconds, not at
/// the harness timeout. Measured in a debug build: linear is about 0.9 s at
/// 40,000 braces and 2 s at 100,000. Without the grammar rules the probe
/// alone took 33 s. The bounds (5 s, 30 s) sit well above linear and well
/// below quadratic.
#[test]
fn an_unterminated_substitution_past_its_depth_lexes_in_linear_time() {
    for version in ["es2015", "es2025"] {
        let probe = lex_unterminated(version, "{", 40_000);
        assert!(
            probe < Duration::from_secs(5),
            "{version}: 40,000 braces took {probe:?}; want under 5s (quadratic template retry?)"
        );
        let full = lex_unterminated(version, "{", 100_000);
        eprintln!("{version}: 40,000 braces {probe:?}, 100,000 braces {full:?}");
        assert!(
            full < Duration::from_secs(30),
            "{version}: 100,000 braces took {full:?}; want under 30s (quadratic template retry?)"
        );
    }
}

/// `` `${ `` + 100,000 braces at depth 0. Still quadratic in this port: the
/// lexer's template-depth stack, not the grammar, forces the forward scans
/// here (see the module docs).
#[test]
#[ignore = "quadratic until the shared Rust lexer's template-depth stack stops forcing the template group after a failed close at depth 0 (#21923 follow-up)"]
fn an_unterminated_substitution_at_depth_zero_lexes_in_linear_time() {
    for version in ["es2015", "es2025"] {
        let probe = lex_unterminated(version, "", 40_000);
        assert!(
            probe < Duration::from_secs(5),
            "{version}: 40,000 braces took {probe:?}"
        );
        let full = lex_unterminated(version, "", 100_000);
        assert!(
            full < Duration::from_secs(30),
            "{version}: 100,000 braces took {full:?}"
        );
    }
}
