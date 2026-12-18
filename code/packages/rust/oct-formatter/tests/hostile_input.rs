//! Hostile-input sweep (issue #21901, follow-up to LP-4a #21873).
//!
//! Contract: any input yields `Ok`/`Err` (or an empty list); never a panic.
//! A panic fails the test on its own, so returning is the proof.  Nothing here
//! asserts wall-clock time.  Fixtures are valid Oct programs; the
//! `hostile-input-mutations` generators turn them into hostile ones: every
//! prefix, stray `$`/NUL spliced in at every char boundary, and unterminated
//! bracket variants.

use hostile_input_mutations::{prefixes, unterminated_variants};

const FIXTURES: &[&str] = &[
    "fn main() { }",
    "fn main() { let x: u8 = 5; }",
    "fn add(a: u8, b: u8) -> u8 { return a + b; }",
    "fn t() { if 1 == 1 { } else { } }",
    "fn t() { while 1 == 1 { } loop { break; } }",
    "fn t() { out(1, 0); let v: u8 = in(2); }",
    "static counter: u8 = 0;\nfn main() { // note\n }",
];

const HOSTILE: &[&str] = &["$", "\0", "@", "\"", "0x", "\u{1F600}"];

/// Every hostile variant of every fixture, fed to `f`.
fn sweep(f: impl Fn(&str)) {
    for src in FIXTURES {
        for p in prefixes(src, 1) {
            f(p);
        }
        for v in unterminated_variants(src, &[('(', ')'), ('{', '}')]) {
            f(&v);
        }
        for (i, _) in src.char_indices().chain(std::iter::once((src.len(), ' '))) {
            for h in HOSTILE {
                let mut s = String::with_capacity(src.len() + h.len());
                s.push_str(&src[..i]);
                s.push_str(h);
                s.push_str(&src[i..]);
                f(&s);
            }
        }
    }
}


#[test]
fn format_never_panics_on_hostile_text() {
    sweep(|s| {
        let _ = oct_formatter::format(s);
    });
}

#[test]
fn lexical_error_is_reported_as_format_error() {
    assert!(matches!(
        oct_formatter::format("fn main() { $ }"),
        Err(oct_formatter::FormatError::Lex(_))
    ));
    assert!(oct_formatter::format("fn main() { }").is_ok());
}

/// Deep nesting must not blow up the output (security review of #21901):
/// indentation is capped at `MAX_PRINTED_INDENT_LEVELS`, so output stays
/// linear in the input.  Checked by size, never by wall-clock time.
#[test]
fn deep_nesting_output_is_linear_not_quadratic() {
    let n = 20_000;
    let src = format!("fn main() {}{}", "{".repeat(n), "}".repeat(n)); // `{}` are placeholders
    let out = oct_formatter::format(&src).expect("braces lex fine");
    // Each brace sits on its own line with at most cap × width spaces.
    let per_line = oct_formatter::MAX_PRINTED_INDENT_LEVELS * oct_formatter::DEFAULT_INDENT_WIDTH + 2;
    let bound = (2 * n + 4) * per_line + src.len();
    assert!(out.len() <= bound, "output {} bytes exceeds linear bound {}", out.len(), bound);
    // Uncapped it would be roughly n² bytes.
    assert!(out.len() < n * n / 4);
}

#[test]
fn shallow_nesting_is_unchanged_by_the_cap() {
    let out = oct_formatter::format("fn t() { loop { loop { break; } } }").unwrap();
    assert!(out.contains("\n      break;"), "three levels → 6 spaces: {out:?}");
}
