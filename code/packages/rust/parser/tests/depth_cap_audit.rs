//! Workspace audit: every language crate that constructs a `GrammarParser`
//! must set a recursion cap in the same construction.
//!
//! The engine's *default* cap is deliberately unbounded (LGE-PARSER-DEPTH):
//! a finite default would silently reject legitimate input for rich grammars.
//! The price of that decision is that every frontend must opt in, otherwise a
//! crafted `((((…` input overflows the native stack, which is an uncatchable
//! abort rather than an `Err`. This test is the mechanical enforcement of
//! "every language parser sets a cap": it scans the production source of
//! every sibling crate and fails on a construction that is not followed, in
//! the same statement, by `.with_max_depth(`.
//!
//! What counts as a construction: `GrammarParser::new(` or
//! `GrammarParser::new_with_trace(`. What is skipped:
//!
//! * the `parser` crate itself (its tests intentionally use the default);
//! * comment lines (`//`, `///`, `//!`), so docs may show the bare form;
//! * everything from the first `#[cfg(test)]` to the end of a file, because
//!   unit tests may intentionally use the unbounded default;
//! * the explicit [`ALLOWLIST`] below, each entry with a reason.

use std::fs;
use std::path::{Path, PathBuf};

/// `(path relative to code/packages/rust, reason)` pairs exempt from the
/// audit. Keep this empty if at all possible; every entry is a hole.
const ALLOWLIST: &[(&str, &str)] = &[];

fn rust_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Blank out comment lines and drop the `#[cfg(test)]` tail, keeping byte
/// offsets irrelevant (we only need line numbers).
fn production_lines(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, line) in src.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("#[cfg(test)]") {
            break;
        }
        if t.starts_with("//") {
            continue;
        }
        // Drop trailing line comments so a `// ... with_max_depth` remark
        // cannot satisfy the check.
        let code = match line.find("//") {
            Some(ix) if !line[..ix].contains('"') => &line[..ix],
            _ => line,
        };
        out.push((i + 1, code.to_string()));
    }
    out
}

/// Offending `(file, line)` constructions in one source text.
fn offenders_in(src: &str) -> Vec<usize> {
    let lines = production_lines(src);
    let mut bad = Vec::new();
    for (idx, (lineno, text)) in lines.iter().enumerate() {
        for pat in ["GrammarParser::new(", "GrammarParser::new_with_trace("] {
            let mut from = 0;
            while let Some(off) = text[from..].find(pat) {
                let start = from + off;
                from = start + pat.len();
                // Gather the statement: scan forward until a `;` at bracket
                // depth 0 (relative to the construction) or the enclosing
                // bracket closes (depth < 0).
                let mut stmt = String::new();
                let mut depth: i32 = 0;
                'scan: for (j, (_, t)) in lines.iter().enumerate().skip(idx) {
                    let s = if j == idx { &t[start..] } else { &t[..] };
                    for ch in s.chars() {
                        match ch {
                            '(' | '[' | '{' => depth += 1,
                            ')' | ']' | '}' => {
                                depth -= 1;
                                if depth < 0 {
                                    break 'scan;
                                }
                            }
                            ';' if depth == 0 => break 'scan,
                            _ => {}
                        }
                        stmt.push(ch);
                    }
                    stmt.push('\n');
                }
                if !stmt.contains(".with_max_depth(") {
                    bad.push(*lineno);
                }
            }
        }
    }
    bad
}

#[test]
fn every_grammar_parser_construction_sets_a_depth_cap() {
    let root = rust_root();
    let mut files = Vec::new();
    for entry in fs::read_dir(&root).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "parser" {
            continue;
        }
        collect_rs(&entry.path().join("src"), &mut files);
    }
    files.sort();
    assert!(files.len() > 100, "scan found suspiciously few files: {}", files.len());

    let mut report = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if ALLOWLIST.iter().any(|(p, _)| *p == rel) {
            continue;
        }
        let Ok(src) = fs::read_to_string(f) else { continue };
        for line in offenders_in(&src) {
            report.push(format!("{rel}:{line}"));
        }
    }
    assert!(
        report.is_empty(),
        "GrammarParser constructed without .with_max_depth(..):\n  {}",
        report.join("\n  ")
    );
}

#[test]
fn the_scanner_flags_and_accepts_the_right_shapes() {
    assert_eq!(offenders_in("let p = GrammarParser::new(t, g);\n"), vec![1]);
    assert!(offenders_in("let p = GrammarParser::new(t, g).with_max_depth(64);\n").is_empty());
    // Multi-line builder chain.
    let multi = "let p = GrammarParser::new(\n  t,\n  g,\n)\n  .with_max_depth(64);\n";
    assert!(offenders_in(multi).is_empty());
    // Comments and cfg(test) tails are skipped.
    assert!(offenders_in("/// GrammarParser::new(t, g)\n").is_empty());
    assert!(offenders_in("fn f() {}\n#[cfg(test)]\nmod t { fn g() { GrammarParser::new(t, g); } }\n").is_empty());
    // A trailing comment mentioning the cap does not satisfy the check.
    assert_eq!(offenders_in("GrammarParser::new(t, g); // with_max_depth(1)\n"), vec![1]);
    // Two constructions, one capped.
    let two = "let a = GrammarParser::new(t, g);\nlet b = GrammarParser::new(t, g).with_max_depth(8);\n";
    assert_eq!(offenders_in(two), vec![1]);
    // new_with_trace is covered.
    assert_eq!(offenders_in("GrammarParser::new_with_trace(t, g, true);\n"), vec![1]);
}
