//! No message, label or token this crate can print contains a forbidden word (VER18 8.6).
//!
//! Every error `Display` is built from string literals in `src/*.rs`, so the test scans every
//! string literal of the library code (comments and `#[cfg(test)]` modules are not printed and
//! are skipped; `labels.rs` is where the words themselves are defined) rather than trusting
//! that the messages a test happens to trigger are the only ones.

use hw_proof::labels::forbidden_word_in;
use std::fs;
use std::path::Path;

/// The string literals of `src`, with comments removed. A small lexer: line and block
/// comments, `"..."` with escapes, `r#"..."#` raw strings, char literals skipped.
fn literals(src: &str) -> Vec<String> {
    let b: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == 'r' && matches!(b.get(i + 1), Some('"') | Some('#')) {
            let mut j = i + 1;
            let mut hashes = 0;
            while b.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
            j += 1;
            let start = j;
            loop {
                if j >= b.len() {
                    break;
                }
                if b[j] == '"' && (0..hashes).all(|h| b.get(j + 1 + h) == Some(&'#')) {
                    break;
                }
                j += 1;
            }
            out.push(b[start..j.min(b.len())].iter().collect());
            i = j + 1 + hashes;
        } else if c == '"' {
            let mut j = i + 1;
            let mut s = String::new();
            while j < b.len() && b[j] != '"' {
                if b[j] == '\\' {
                    j += 1;
                }
                if j < b.len() {
                    s.push(b[j]);
                }
                j += 1;
            }
            out.push(s);
            i = j + 1;
        } else if c == '\'' {
            // A char literal ('x', '\n', '"') or a lifetime: skip a closing quote if it is close.
            if b.get(i + 2) == Some(&'\'') {
                i += 3;
            } else if b.get(i + 1) == Some(&'\\') && b.get(i + 3) == Some(&'\'') {
                i += 4;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

#[test]
fn the_lexer_finds_literals_and_skips_comments() {
    let l = literals(
        "let a = \"x y\"; // \"no\"\n/* \"no\" */ let b = r#\"raw \"q\"\"#; let c = '\"';",
    );
    assert_eq!(l, vec!["x y".to_string(), "raw \"q\"".to_string()]);
}

#[test]
fn no_string_literal_of_the_library_contains_a_forbidden_word() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut scanned = 0;
    let mut count = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name == "labels.rs" {
            continue; // where the forbidden words are defined
        }
        let src = fs::read_to_string(&path).unwrap();
        // Everything from the test module on is test code, never printed by the library.
        let lib = src.split("#[cfg(test)]").next().unwrap();
        for lit in literals(lib) {
            count += 1;
            assert_eq!(
                forbidden_word_in(&lit),
                None,
                "{name}: the literal {lit:?} contains a forbidden word"
            );
        }
        scanned += 1;
    }
    assert!(scanned >= 10, "scanned {scanned} files");
    assert!(count > 100, "scanned only {count} literals");
}
