//! No message, label or token this crate can print contains a forbidden word (VER18 8.6).
//!
//! Two nets, because each has holes the other covers:
//!
//! ```text
//!   static  (this file)          every string literal of src/*.rs, decoded the way the
//!                                compiler decodes it, alone and joined with its neighbours
//!   runtime (tests/common)       every `Failure` any suite provokes has its `Display` checked
//!                                by the wrappers all suites call the engine through
//! ```
//!
//! The static scan cannot see a word assembled from constants at run time
//! (`format!("{A}{B}")` with `A = "pro"` and `B = "ved"` declared elsewhere); the runtime check
//! sees it when the message is produced. The runtime check sees only messages a test provokes;
//! the static scan reads every literal whether or not a test reaches it.
//!
//! What the scan does, in order:
//!
//! 1. **Lex** the file: comments dropped (block comments nest), string literals **decoded**
//!    (`\n`, `\x70`, `\u{70}`, and a `\` at the end of a line, which joins the next line minus
//!    its leading white space), raw strings taken verbatim, char literals and lifetimes
//!    stepped over.
//! 2. **Drop test modules only**: `#[cfg(test)] mod name { ... }`, matched brace for brace on
//!    the token stream. Anything after the module is scanned, and a `#[cfg(test)]` on anything
//!    that is not a module hides nothing.
//! 3. **Check** every literal, and every run of two to four neighbouring literals of one
//!    statement joined in source order and in reverse (`concat!("a", "b")`,
//!    `format!("{}{}", "a", "b")`, `format!("{1}{0}", "b", "a")`), with `{...}` placeholders
//!    removed, white space collapsed, and `_` read as a space (a label token).

use hw_proof::labels::{forbidden_word_in, FORBIDDEN_WORDS};
use std::fs;
use std::path::Path;

/// One token of a Rust source file, as far as this scan needs to tell them apart.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    /// A string literal, decoded.
    Lit(String),
    /// An identifier or keyword.
    Word(String),
    /// Any other character that is not white space.
    Punct(char),
}

/// Decode the escape that starts at `b[*j] == '\\'`, appending to `s`; leaves `*j` on the last
/// character of the escape.
fn escape(b: &[char], j: &mut usize, s: &mut String) {
    *j += 1;
    let Some(&c) = b.get(*j) else { return };
    match c {
        'n' => s.push('\n'),
        't' => s.push('\t'),
        'r' => s.push('\r'),
        '0' => s.push('\0'),
        'x' => {
            let hex: String = b.iter().skip(*j + 1).take(2).collect();
            if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                s.push(ch);
            }
            *j += 2;
        }
        'u' => {
            // \u{h...}: up to six hex digits (underscores allowed) between braces.
            let mut k = *j + 2;
            let mut hex = String::new();
            while k < b.len() && b[k] != '}' {
                if b[k] != '_' {
                    hex.push(b[k]);
                }
                k += 1;
            }
            if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                s.push(ch);
            }
            *j = k;
        }
        '\n' | '\r' => {
            // A line continuation: the newline and the next line's leading white space vanish.
            while b.get(*j + 1).is_some_and(|c| c.is_whitespace()) {
                *j += 1;
            }
        }
        other => s.push(other), // \\ \" \'
    }
}

/// The tokens of `src`.
fn lex(src: &str) -> Vec<Tok> {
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
            let mut depth = 1;
            i += 2;
            while i < b.len() && depth > 0 {
                if b[i] == '/' && b.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if b[i] == '*' && b.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if c == '"' {
            let mut j = i + 1;
            let mut s = String::new();
            while j < b.len() && b[j] != '"' {
                if b[j] == '\\' {
                    escape(&b, &mut j, &mut s);
                } else {
                    s.push(b[j]);
                }
                j += 1;
            }
            out.push(Tok::Lit(s));
            i = j + 1;
        } else if c == '\'' {
            // A char literal ('x', '\n', '\u{70}', '"') or a lifetime ('a).
            if b.get(i + 1) == Some(&'\\') {
                let mut j = i + 3;
                while j < b.len() && b[j] != '\'' {
                    j += 1;
                }
                i = j + 1;
            } else if b.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
                i += 1;
            }
            let word: String = b[start..i].iter().collect();
            // A raw string: r"..."  r#"..."#  br"..."  (any number of hashes), verbatim.
            let raw = matches!(word.as_str(), "r" | "br" | "cr");
            let mut j = i;
            while raw && b.get(j) == Some(&'#') {
                j += 1;
            }
            if raw && b.get(j) == Some(&'"') {
                let hashes = j - i;
                let start = j + 1;
                let mut k = start;
                while k < b.len()
                    && !(b[k] == '"' && (0..hashes).all(|h| b.get(k + 1 + h) == Some(&'#')))
                {
                    k += 1;
                }
                out.push(Tok::Lit(b[start..k.min(b.len())].iter().collect()));
                i = k + 1 + hashes;
            } else {
                out.push(Tok::Word(word));
            }
        } else {
            if !c.is_whitespace() {
                out.push(Tok::Punct(c));
            }
            i += 1;
        }
    }
    out
}

/// Does `t` begin with the tokens of `#[cfg(test)]`?
fn is_cfg_test(t: &[Tok]) -> bool {
    let want = ["#", "[", "cfg", "(", "test", ")", "]"];
    t.len() >= want.len()
        && want.iter().zip(t).all(|(w, tok)| match tok {
            Tok::Word(s) => s == w,
            Tok::Punct(c) => w.len() == 1 && w.starts_with(*c),
            Tok::Lit(_) => false,
        })
}

/// `toks` without its `#[cfg(test)] mod name { ... }` blocks (and nothing else).
fn without_test_modules(toks: &[Tok]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let is_mod = is_cfg_test(&toks[i..])
            && matches!(toks.get(i + 7), Some(Tok::Word(w)) if w == "mod")
            && matches!(toks.get(i + 8), Some(Tok::Word(_)))
            && toks.get(i + 9) == Some(&Tok::Punct('{'));
        if !is_mod {
            out.push(toks[i].clone());
            i += 1;
            continue;
        }
        let mut depth = 0usize;
        i += 9;
        loop {
            match toks.get(i) {
                Some(Tok::Punct('{')) => depth += 1,
                Some(Tok::Punct('}')) => depth -= 1,
                Some(_) => {}
                None => return out, // unbalanced: nothing after it to scan
            }
            i += 1;
            if depth == 0 {
                break;
            }
        }
    }
    out
}

/// The forms of one candidate text a printed message could take.
fn normal_forms(text: &str) -> Vec<String> {
    // `{...}` placeholders removed: `"pro{}ved"` prints with whatever fills the hole, and an
    // empty fill is the worst case. Kept too, in case the braces are literal.
    let mut bare = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => bare.push(c),
            _ => {}
        }
    }
    let collapse = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    for s in [text.to_string(), bare] {
        let s = collapse(&s);
        out.push(collapse(&s.replace('_', " ")));
        out.push(s);
    }
    out
}

/// The texts in `src` that carry a forbidden word: single literals and joined neighbours.
/// With `defines_words`, a literal that **is** a forbidden word is the definition of the list
/// (`labels.rs`) and is left out, alone and in joins.
fn offending(src: &str, defines_words: bool) -> Vec<String> {
    let toks = without_test_modules(&lex(src));
    // Runs of literals: a run ends at `;`, `{` or `}` (the end of a statement or a block).
    let mut runs: Vec<Vec<String>> = vec![Vec::new()];
    for t in toks {
        match t {
            Tok::Lit(s) if defines_words && FORBIDDEN_WORDS.contains(&s.as_str()) => {
                runs.push(Vec::new());
            }
            Tok::Lit(s) => runs.last_mut().unwrap().push(s),
            Tok::Punct(';' | '{' | '}') => runs.push(Vec::new()),
            _ => {}
        }
    }
    let mut bad = Vec::new();
    let mut check = |text: String| {
        if normal_forms(&text)
            .iter()
            .any(|f| forbidden_word_in(f).is_some())
        {
            bad.push(text);
        }
    };
    for run in &runs {
        for lit in run {
            check(lit.clone());
        }
        for size in 2..=4usize {
            for win in run.windows(size) {
                check(win.concat());
                let mut rev = win.to_vec();
                rev.reverse();
                check(rev.concat());
            }
        }
    }
    bad
}

fn lits(src: &str) -> Vec<String> {
    lex(src)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Lit(s) => Some(s),
            _ => None,
        })
        .collect()
}

#[test]
fn the_lexer_finds_literals_and_skips_comments() {
    let l = lits(
        "let a = \"x y\"; // \"no\"\n/* \"no\" /* \"nested\" */ \"no\" */ let b = r#\"raw \"q\"\"#; let c = '\"'; let d: &'static str = br\"b\\n\";",
    );
    assert_eq!(l, vec!["x y", "raw \"q\"", "b\\n"]);
    // Char literals with escapes and quotes do not open a string.
    assert_eq!(
        lits("['\\'', '\\\\', '\\u{70}', '\"', 'x']; \"after\""),
        vec!["after"]
    );
}

#[test]
fn the_lexer_decodes_literals_the_way_the_compiler_does() {
    // A line continuation joins the two halves with nothing between them.
    assert_eq!(lits("\"pro\\\n        ved\""), vec!["proved"]);
    assert_eq!(lits("\"pro\\\r\n\t ved\""), vec!["proved"]);
    // Hex and Unicode escapes are the characters they name.
    assert_eq!(lits("\"\\x70roved\""), vec!["proved"]);
    assert_eq!(lits("\"\\u{70}roved \\u{00_70}\""), vec!["proved p"]);
    assert_eq!(lits("\"a\\n\\t\\\\\\\"b\\0\""), vec!["a\n\t\\\"b\0"]);
    // An unterminated literal ends the file without a panic.
    assert_eq!(lits("\"open \\"), vec!["open "]);
    assert_eq!(lits("r#\"open"), vec!["open"]);
}

#[test]
fn every_way_of_hiding_a_word_from_the_scan_is_caught() {
    for (why, src) in [
        ("a plain literal", "f(\"it is Proved\");"),
        ("a line continuation", "f(\"pro\\\n   ved\");"),
        ("a hex escape", "f(\"\\x70roved\");"),
        ("a unicode escape", "f(\"\\u{70}roved\");"),
        ("a raw string", "f(r##\"veri\"fied\"## , r\"silicon\");"),
        ("concat!", "f(concat!(\"pro\", \"ved\"));"),
        ("concat! in three", "f(concat!(\"fab\", \"rica\", \"ted\"));"),
        ("format! arguments", "f(format!(\"{}{}\", \"pro\", \"ved\"));"),
        (
            "format! arguments, reversed",
            "f(format!(\"{1}{0}\", \"ved\", \"pro\"));",
        ),
        ("a placeholder inside the word", "f(format!(\"pro{}ved\", \"\"));"),
        ("a named placeholder", "f(format!(\"veri{x:?}fied\"));"),
        ("white space runs", "f(\"proof  of\\n correctness\");"),
        ("a label token", "f(\"proof_of_correctness\");"),
        ("a split phrase", "f(concat!(\"proof of\", \" correctness\"));"),
        (
            "after a test module",
            "#[cfg(test)]\nmod tests { fn t() { let _ = \"}\"; let _ = '{'; } }\nfn g() { f(\"silicon\"); }",
        ),
        (
            "under a cfg(test) that is not a module",
            "#[cfg(test)]\nuse x::y;\nfn g() { f(\"shipped\"); }",
        ),
        (
            "under a cfg(test) on a function",
            "#[cfg(test)]\nfn g() { f(\"shipped\"); }",
        ),
    ] {
        assert!(!offending(src, false).is_empty(), "{why} was missed");
    }
}

#[test]
fn honest_code_is_not_reported() {
    for src in [
        // Comments, and the inside of a test module, are never printed.
        "// proved\n/* verified */ fn f() { g(\"checked\"); }",
        "#[cfg(test)]\nmod tests { fn t() { g(\"proved\"); } }\nfn f() { g(\"ok\"); }",
        // Neighbours in different statements are not joined.
        "let a = \"pro\"; let b = \"ved\";",
        "fn a() { g(\"pro\") } fn b() { g(\"ved\") }",
        // Words that only resemble the list.
        "g(\"improvement\", \"very\", \"field\");",
    ] {
        assert_eq!(offending(src, false), Vec::<String>::new(), "{src}");
    }
    // The file that defines the list may spell each word once, exactly; nothing more.
    let list = "pub const W: [&str; 2] = [\"proved\", \"silicon\"];";
    assert!(!offending(list, false).is_empty());
    assert!(offending(list, true).is_empty());
    assert!(!offending("const L: &str = \"is proved\";", true).is_empty());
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
        let src = fs::read_to_string(&path).unwrap();
        count += lits(&src).len();
        // `labels.rs` is where the words are defined: its list entries are exempt, exactly.
        let bad = offending(&src, name == "labels.rs");
        assert!(
            bad.is_empty(),
            "{name}: these literals (or joined neighbours) carry a forbidden word: {bad:?}"
        );
        scanned += 1;
    }
    assert!(scanned >= 10, "scanned {scanned} files");
    assert!(count > 100, "scanned only {count} literals");
}
