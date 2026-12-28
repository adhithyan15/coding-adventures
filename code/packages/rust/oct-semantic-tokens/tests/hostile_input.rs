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
fn semantic_tokens_never_panics_on_hostile_text() {
    sweep(|s| {
        let _ = oct_semantic_tokens::semantic_tokens(s);
        let _ = oct_semantic_tokens::try_semantic_tokens(s);
    });
}

#[test]
fn lexical_error_gives_empty_list_and_err() {
    assert!(oct_semantic_tokens::semantic_tokens("fn main() { $ }").is_empty());
    assert!(oct_semantic_tokens::try_semantic_tokens("fn main() { $ }").is_err());
    assert!(!oct_semantic_tokens::semantic_tokens("fn main() { }").is_empty());
}
