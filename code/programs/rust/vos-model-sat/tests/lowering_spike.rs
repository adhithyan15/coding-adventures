//! VOS-040d: the Rust-lowering spike (VOS31 section 13).
//!
//! The question is whether `warrant-ir`'s Rust front end can lower any real
//! component helper. The three targets, attempted in order, are the whole
//! `vos-sched-fp-bitmap` file, then `clz8` and `bit_of` extracted by span
//! from the real file at test time, never retyped.
//!
//! Result as run (2026-12-30): all three refuse at PARSE, so there is no
//! lowered helper, no miter, no SAT control, and no differential. Each target
//! below has one `lowering-blocker` test asserting the refusal's kind — the
//! error's phase (parse, never lowering) and the refusal site located
//! structurally — and never the message text. The observed messages are
//! recorded here as data, not assertions: if the front end ever lowers one
//! of these targets, its blocker fails loudly and the spike is re-examined
//! under VOS31 13.1.
//!
//! Observed as run (recorded, not asserted):
//! - whole file: `Unexpected attribute argument: ColonColon` at the
//!   `#![deny(clippy::arithmetic_side_effects)]` line;
//! - `clz8`, `bit_of`: `Expected item, found Const` at the slice's first
//!   token (the subset grammar has no `const fn` items).
//!
//! Reach: the component and the front end are dev-dependencies only, and
//! neither's `src` nor `Cargo.toml` is edited (VOS31 13.3). An edit to
//! either selects these tests through the dependency edge (the VOS-D058
//! pattern).

use coding_adventures_warrant_ir::rust_subset::parse_rust_file;

/// The real component file, read at test time. What is lowered (or refused)
/// is this file's text, not a copy.
const SOURCE: &str = include_str!("../../../../packages/rust/vos-sched-fp-bitmap/src/lib.rs");

/// Extract one helper by span: from its `const fn` header to the
/// brace-matched close. Strings, chars, and comments cannot end the span
/// early (a brace inside any of those is not code).
fn extract_helper<'a>(source: &'a str, header: &str) -> &'a str {
    let start = source
        .find(header)
        .unwrap_or_else(|| panic!("spike precondition: no {header}"));
    let bytes = source.as_bytes();
    let mut i = start;
    while bytes[i] != b'{' {
        i += 1;
    }
    // 0 code, 1 line comment, 2 block comment, 3 string, 4 char.
    let mut mode = 0u8;
    let mut depth = 0usize;
    let mut saw_star = false;
    while i < bytes.len() {
        let b = bytes[i];
        match mode {
            0 => match b {
                b'/' if bytes.get(i + 1) == Some(&b'/') => mode = 1,
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    mode = 2;
                    saw_star = false;
                    i += 1;
                }
                b'"' => mode = 3,
                b'\'' => mode = 4,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &source[start..i + 1];
                    }
                }
                _ => {}
            },
            1 => {
                if b == b'\n' {
                    mode = 0;
                }
            }
            2 => {
                if b == b'/' && saw_star {
                    mode = 0;
                }
                saw_star = b == b'*';
            }
            3 => {
                if b == b'"' {
                    mode = 0;
                }
            }
            4 => {
                if b == b'\'' {
                    mode = 0;
                }
            }
            _ => unreachable!("spike extractor modes are 0-4"),
        }
        i += 1;
    }
    panic!("spike precondition: unbalanced braces after {header}");
}

/// The line of `SOURCE` holding a byte offset (1-based, like the spans).
fn line_of(source: &str, offset: usize) -> &str {
    source[..offset].rsplit('\n').next().unwrap_or("")
}

#[test]
fn whole_file_is_refused_at_parse_on_an_attribute_argument() {
    match parse_rust_file(SOURCE) {
        Ok(_) => panic!("lowering-blocker FIRED: the whole file now parses; re-examine the spike under VOS31 13.1"),
        Err(e) => {
            // Kind, structurally: the refusal site is an inner-attribute
            // line (the attribute-argument shape the subset grammar
            // rejects), not just anywhere in the file.
            let line = line_of(SOURCE, e.span.start);
            assert!(
                line.starts_with("#!["),
                "blocker moved: whole-file refusal is no longer on an inner-attribute line, got line {line:?}"
            );
        }
    }
}

#[test]
fn clz8_is_refused_at_parse_on_the_const_item() {
    let helper = extract_helper(SOURCE, "const fn clz8");
    match parse_rust_file(helper) {
        Ok(_) => {
            panic!("lowering-blocker FIRED: clz8 now parses; re-examine the spike under VOS31 13.1")
        }
        Err(e) => {
            // Kind, structurally: the refusal is the slice's very first
            // token — the `const` qualifier the subset grammar cannot open
            // an item with.
            assert_eq!(
                e.span.start, 0,
                "blocker moved: clz8 refusal is no longer at the item qualifier"
            );
        }
    }
}

#[test]
fn bit_of_is_refused_at_parse_on_the_const_item() {
    let helper = extract_helper(SOURCE, "const fn bit_of");
    match parse_rust_file(helper) {
        Ok(_) => panic!(
            "lowering-blocker FIRED: bit_of now parses; re-examine the spike under VOS31 13.1"
        ),
        Err(e) => {
            // Kind, structurally: same as clz8 — the `const` qualifier.
            assert_eq!(
                e.span.start, 0,
                "blocker moved: bit_of refusal is no longer at the item qualifier"
            );
        }
    }
}
