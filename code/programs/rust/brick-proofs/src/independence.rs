//! # The independence tests of the models (ING05 section 2.7)
//!
//! A model is trustworthy only if it was **not derived from the builder it checks**.  Three
//! mechanical tests keep it so; this module is all three, as functions over *text* (so a planted
//! defect is a string, and the real run reads the real files):
//!
//! 1. **Manifest edges** ([`manifest_deps`], [`check_edges`]): `brick-models` must not depend on
//!    `hnl-builder` or any `hnl-bricks-*` crate, and none of those may depend on `brick-models`.
//!    A dependency of any kind counts (normal, dev, build, target-specific).
//! 2. **Source scan** ([`builder_names`]): no model file may *name* a builder (`hnl_builder`,
//!    `hnl_bricks_*`, `NetlistBuilder`) in code.  Comments and string literals are skipped first,
//!    so a model may say in prose how it differs from the builder.
//! 3. **File list** ([`model_imports`], [`check_file_list`]): the files the `spec` digest covers
//!    must be exactly the files the model imports (itself, plus any `crate::models::<m>` or
//!    `super::<m>` it uses).  A file left out of the digest could change without changing the
//!    claim; a file listed and never used would make the claim change for nothing.
//!
//! None of this is a proof of independence, only the cheap, mechanical half of it.  The other half
//! is that two different hands wrote them (ING05 2.7, provenance in the contract).

use std::collections::BTreeSet;

/// Crate names a model must not depend on, and that must not depend on `brick-models`.
pub fn is_builder_crate(name: &str) -> bool {
    name == "hnl-builder" || name.starts_with("hnl-bricks-")
}

/// Rust identifiers (underscore spelling) a model file must not name.
pub fn is_builder_ident(ident: &str) -> bool {
    ident == "hnl_builder" || ident == "NetlistBuilder" || ident.starts_with("hnl_bricks_")
}

/// Blank out comments, string literals and character literals, keeping line structure.  A small
/// lexer: `//` to end of line, `/* ... */` (nested), `"..."` with escapes, `r#"..."#`, and `'x'`
/// (a lifetime `'a` is told from a character by what follows).
fn code_only(text: &str) -> String {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < b.len() && b[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0usize;
            while i < b.len() {
                if b[i] == '/' && b.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if b[i] == '*' && b.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(b[i]));
                    i += 1;
                }
            }
        } else if c == 'r' && matches!(next, Some('"') | Some('#')) && raw_string_at(&b, i) {
            let mut hashes = 0;
            let mut j = i + 1;
            while b.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            // j is at the opening quote; blank through the closing quote and hashes.
            out.extend(std::iter::repeat_n(' ', j - i + 1));
            i = j + 1;
            while i < b.len() {
                if b[i] == '"' && (0..hashes).all(|k| b.get(i + 1 + k) == Some(&'#')) {
                    out.extend(std::iter::repeat_n(' ', 1 + hashes));
                    i += 1 + hashes;
                    break;
                }
                out.push(blank(b[i]));
                i += 1;
            }
        } else if c == '"' {
            out.push(' ');
            i += 1;
            while i < b.len() && b[i] != '"' {
                if b[i] == '\\' && i + 1 < b.len() {
                    out.push(' ');
                    i += 1;
                }
                out.push(blank(b[i]));
                i += 1;
            }
            if i < b.len() {
                out.push(' ');
                i += 1;
            }
        } else if c == '\'' && is_char_literal(&b, i) {
            out.push(' ');
            i += 1;
            while i < b.len() && b[i] != '\'' {
                if b[i] == '\\' && i + 1 < b.len() {
                    out.push(' ');
                    i += 1;
                }
                out.push(blank(b[i]));
                i += 1;
            }
            if i < b.len() {
                out.push(' ');
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The code of `text` as its tokens joined by single spaces (comments and literals blanked), for
/// comparing a file with a fixed text: `code_text(a) == code_text(b)` means the same code.
pub fn code_text(text: &str) -> String {
    let toks = tokens(&code_only(text));
    let words: Vec<&str> = toks.iter().map(|t| t.text.as_str()).collect();
    words.join(" ")
}

/// `r"`, `r#"`, `r##"` ... at `i` (and not an identifier ending in `r`).
fn raw_string_at(b: &[char], i: usize) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    if i > 0 && ident(b[i - 1]) {
        // `br"..."` and `cr"..."` are raw byte and C strings: the `r` after a lone `b` or `c`
        // opens a raw string; any other identifier character before it makes `r` part of a name.
        let prefix = matches!(b[i - 1], 'b' | 'c') && (i == 1 || !ident(b[i - 2]));
        if !prefix {
            return false;
        }
    }
    let mut j = i + 1;
    while b.get(j) == Some(&'#') {
        j += 1;
    }
    b.get(j) == Some(&'"')
}

/// Whether the `'` at `i` opens a character literal (`'x'`, `'\n'`) and not a lifetime (`'a`).
fn is_char_literal(b: &[char], i: usize) -> bool {
    matches!(
        (b.get(i + 1), b.get(i + 2)),
        (Some('\\'), _) | (Some(_), Some('\''))
    )
}

/// The identifiers of the code of `text` (comments and literals blanked), in order.
fn identifiers(text: &str) -> Vec<String> {
    let code = code_only(text);
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in code.chars() {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The builder names a model file's *code* mentions, sorted and without repeats.
///
/// ```
/// use brick_proofs::independence::builder_names;
/// assert!(builder_names("// we do not use NetlistBuilder here\nfn f() {}").is_empty());
/// assert_eq!(builder_names("use hnl_builder::NetlistBuilder;"), ["NetlistBuilder", "hnl_builder"]);
/// ```
pub fn builder_names(text: &str) -> Vec<String> {
    let set: BTreeSet<String> = identifiers(text)
        .into_iter()
        .filter(|i| is_builder_ident(i))
        .collect();
    set.into_iter().collect()
}

/// The model files `text` imports: `crate::models::<m>`, `crate::models::{<m>, ...}` and
/// `super::<m>` paths, as `<m>.rs`.  (`self`, `super::super` and a glob import of the whole `models`
/// module name no file.)
pub fn model_imports(text: &str) -> BTreeSet<String> {
    // Whitespace around `::` removed, so `crate :: models :: x` and a path split over lines read
    // the same; whitespace elsewhere is kept so that `use crate` does not glue into `usecrate`.
    let mut code = code_only(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    while code.contains(" ::") || code.contains(":: ") {
        code = code.replace(" ::", "::").replace(":: ", "::");
    }
    let mut out = BTreeSet::new();
    for head in ["crate::models::", "super::"] {
        let mut from = 0;
        while let Some(at) = code[from..].find(head) {
            let start = from + at;
            from = start + head.len();
            // `foo_crate::models::` is not `crate::models::`
            let prev = code[..start].chars().next_back();
            if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = &code[from..];
            let items: Vec<&str> = match rest.strip_prefix('{') {
                Some(group) => group.split('}').next().unwrap_or("").split(',').collect(),
                None => vec![rest],
            };
            for item in items {
                let name: String = item
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() && !is_keyword(&name) {
                    out.insert(format!("{name}.rs"));
                }
            }
        }
    }
    out
}

fn is_keyword(w: &str) -> bool {
    matches!(w, "self" | "super" | "crate" | "mod" | "use" | "as")
}

/// Why a model file list is not the set of files the model imports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileListError {
    /// The brick's own model file (`<name>.rs`) is not in the list.
    OwnFileMissing(String),
    /// A file the model imports is not in the list (its edits would not change the claim).
    NotCovered(String),
    /// A file is in the list that no listed file imports (and is not the brick's own).
    NotImported(String),
}

/// Compare the listed `files` (`(name, text)`) with the files the model imports.  `own` is the
/// brick's own model file name.  The expected set is `own` plus the imports of every listed file.
pub fn check_file_list(own: &str, files: &[(String, String)]) -> Result<(), FileListError> {
    let listed: BTreeSet<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    if !listed.contains(own) {
        return Err(FileListError::OwnFileMissing(own.to_string()));
    }
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    wanted.insert(own.to_string());
    for (_, text) in files {
        wanted.extend(model_imports(text));
    }
    if let Some(missing) = wanted.iter().find(|w| !listed.contains(w.as_str())) {
        return Err(FileListError::NotCovered(missing.clone()));
    }
    if let Some(extra) = listed.iter().find(|l| !wanted.contains(**l)) {
        return Err(FileListError::NotImported((*extra).to_string()));
    }
    Ok(())
}

// ------------------------------------------------------------------ hidden imports --

/// One token of the code of a file: an identifier (letters, digits, `_`) or one punctuation
/// character, with its character position in the text.
struct Tok {
    text: String,
    at: usize,
}

/// The tokens of `code` (comments and literals already blanked).
fn tokens(code: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut start = 0;
    for (i, c) in code.chars().enumerate() {
        if c.is_alphanumeric() || c == '_' {
            if cur.is_empty() {
                start = i;
            }
            cur.push(c);
        } else {
            if !cur.is_empty() {
                out.push(Tok {
                    text: std::mem::take(&mut cur),
                    at: start,
                });
            }
            if !c.is_whitespace() {
                out.push(Tok {
                    text: c.to_string(),
                    at: i,
                });
            }
        }
    }
    if !cur.is_empty() {
        out.push(Tok {
            text: cur,
            at: start,
        });
    }
    out
}

fn is_word(t: &str) -> bool {
    t.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Whether tokens `i` and `i + 1` are `::`.
fn colons(t: &[Tok], i: usize) -> bool {
    t.get(i).is_some_and(|x| x.text == ":") && t.get(i + 1).is_some_and(|x| x.text == ":")
}

/// How many tokens a scan looks ahead of where it started (a group, an attribute).  A construct
/// that does not close within the window is refused rather than scanned to the end of the file
/// again and again (that would be quadratic in the file size).
const LOOKAHEAD: usize = 512;

/// What follows `crate::models::` or `super::` at token `i`: a plain module name, or a group
/// `{a, b::c}` of them.  Returns what is wrong, or `None`.
fn path_tail_problem(t: &[Tok], i: usize) -> Option<&'static str> {
    match t.get(i).map(|x| x.text.as_str()) {
        Some("*") => Some("a glob import hides which model files are used"),
        Some("{") => {
            // The group runs to its `}`; every item must start with a plain module name.
            let mut depth = 0usize;
            let mut item_start = true;
            let mut closed = false;
            for x in t[i..].iter().take(LOOKAHEAD) {
                match x.text.as_str() {
                    "{" => {
                        depth += 1;
                        if depth > 1 {
                            return Some("a nested import group hides which model files are used");
                        }
                        item_start = true;
                    }
                    "}" => {
                        closed = true;
                        break;
                    }
                    "," => item_start = true,
                    "*" => return Some("a glob import hides which model files are used"),
                    w if item_start => {
                        if !is_word(w) || matches!(w, "self" | "super" | "crate") {
                            return Some("an import group item is not a plain model file name");
                        }
                        item_start = false;
                    }
                    _ => {}
                }
            }
            (!closed).then_some("an import group that does not close within the scan window")
        }
        Some(w) if is_word(w) && !matches!(w, "self" | "super" | "crate") => None,
        _ => Some("the path does not name a model file"),
    }
}

/// The ways a model file can use code from **somewhere else without saying so**, as readable
/// messages (empty: none).  `own` is the file's own name.
///
/// A model's file list is only as good as the scan that finds what the model imports, so every
/// construct that pulls in code the scan cannot see is refused outright:
///
/// * `#[path = "..."]` (also inside `cfg_attr`), `include!`, and `include_str!`/`include_bytes!`
///   of anything but the file's own name (the one literal `FILES` needs);
/// * `extern crate`, and `mod name;` (an out-of-line module loads another file);
/// * a `crate` path that is not `crate::models::<module>` (including `use crate as c`,
///   `use crate::{...}`, `use crate::models as m` and `use crate::models::*`);
/// * a `super` path that is not `super::<module>`, and any glob, `self`, nested or aliased-away
///   import group.
///
/// ```
/// use brick_proofs::independence::hidden_imports;
/// assert!(hidden_imports("a.rs", "use crate::models::b::x;").is_empty());
/// assert!(!hidden_imports("a.rs", "use super::*;").is_empty());
/// assert!(!hidden_imports("a.rs", "use crate::models as m;").is_empty());
/// ```
pub fn hidden_imports(own: &str, text: &str) -> Vec<String> {
    let code = code_only(text);
    let orig: Vec<char> = text.chars().collect();
    if code.chars().count() != orig.len() {
        return vec!["the lexer lost track of the text".to_string()];
    }
    let t = tokens(&code);
    let mut found = Vec::new();
    for i in 0..t.len() {
        let w = t[i].text.as_str();
        match w {
            "#" => {
                let mut j = i + 1;
                if t.get(j).is_some_and(|x| x.text == "!") {
                    j += 1;
                }
                if t.get(j).is_some_and(|x| x.text == "[") {
                    let mut depth = 0usize;
                    let mut closed = false;
                    for x in t[j..].iter().take(LOOKAHEAD) {
                        match x.text.as_str() {
                            "[" => depth += 1,
                            "]" => {
                                depth -= 1;
                                if depth == 0 {
                                    closed = true;
                                    break;
                                }
                            }
                            "path" => {
                                found.push(
                                    "#[path] loads a module from a file the scan cannot see"
                                        .to_string(),
                                );
                                break;
                            }
                            _ => {}
                        }
                    }
                    if !closed {
                        found.push(
                            "an attribute that does not close within the scan window".to_string(),
                        );
                    }
                }
            }
            "macro_rules" | "macro" | "$" => {
                found.push(format!(
                    "`{w}`: a macro can write any of the above, and the scan does not expand macros"
                ));
            }
            "include" | "include_str" | "include_bytes"
                if t.get(i + 1).is_some_and(|x| x.text == "!") =>
            {
                let literal = include_literal(&orig, t.get(i + 2));
                let own_str = w == "include_str" && literal.as_deref() == Some(own);
                if !own_str {
                    found.push(format!(
                        "{w}! pulls in a file the scan cannot see (only include_str!({own:?}) is allowed)"
                    ));
                }
            }
            "extern" if t.get(i + 1).is_some_and(|x| x.text == "crate") => {
                found.push("extern crate".to_string());
            }
            "mod" if t.get(i + 2).is_some_and(|x| x.text == ";") => {
                found.push("`mod name;` loads another file".to_string());
            }
            "crate" => {
                if t.get(i + 1).is_some_and(|x| x.text == ")") {
                    continue; // pub(crate)
                }
                let on_path = colons(&t, i + 1)
                    && t.get(i + 3).is_some_and(|x| x.text == "models")
                    && colons(&t, i + 4);
                if !on_path {
                    found.push(
                        "a `crate` path that is not crate::models::<module> (an alias, a group or the crate root)"
                            .to_string(),
                    );
                } else if let Some(p) = path_tail_problem(&t, i + 6) {
                    found.push(p.to_string());
                }
            }
            "super" => {
                if t.get(i + 1).is_some_and(|x| x.text == ")") {
                    continue; // pub(super)
                }
                if !colons(&t, i + 1) {
                    found.push("a bare `super`".to_string());
                } else if let Some(p) = path_tail_problem(&t, i + 3) {
                    found.push(p.to_string());
                }
            }
            _ => {}
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The string literal of `include_str!("...")`: `paren` is the token after the `!`.
fn include_literal(orig: &[char], paren: Option<&Tok>) -> Option<String> {
    let paren = paren.filter(|p| p.text == "(")?;
    let mut i = paren.at + 1;
    while orig.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    if orig.get(i) != Some(&'"') {
        return None;
    }
    i += 1;
    let mut lit = String::new();
    while let Some(&c) = orig.get(i) {
        if c == '"' {
            break;
        }
        if c == '\\' {
            return None;
        }
        lit.push(c);
        i += 1;
    }
    i += 1;
    while orig.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    (orig.get(i) == Some(&')')).then_some(lit)
}

/// Identifiers a brick's builder file may not use: they are how a specification is written
/// (`Spec`, `Pred`, the I/O of a specification, the bit-vector domain), so a file that never
/// names them cannot define one.  This is an **allow-list by exclusion**: the model of a brick
/// comes from `brick-models`, and the builder file only names it.
pub const MODEL_IDENTS: [&str; 7] = [
    "Spec",
    "Pred",
    "SpecIo",
    "SpecOut",
    "NativeIo",
    "NativeOut",
    "BvDomain",
];

/// What a **brick source file** (`src/bricks/<name>.rs`) must not contain, as readable messages
/// (empty: none).  `own` is the brick's model module (`ripple_adder`).
///
/// * none of [`MODEL_IDENTS`] (a model written here, by `impl Spec for`, a closure bound with
///   `let` and given to `with_native`, a path-qualified trait: all need one of these words);
/// * no macro definition (`macro_rules`, `macro`, `$`), no `mod` (inline or out of line), no
///   `#[path]`, no `include!`-family macro: each can hide code from this scan;
/// * and the file must **name** its model from `brick_models::models::<own>`.
///
/// ```
/// use brick_proofs::independence::brick_source_problems;
/// let ok = "use brick_models::models::adder::{native, AdderModel};";
/// assert!(brick_source_problems("adder", ok).is_empty());
/// assert!(!brick_source_problems("adder", "impl hw_proof::Spec for M {}").is_empty());
/// assert!(!brick_source_problems("adder", "fn f() {}").is_empty());
/// ```
pub fn brick_source_problems(own: &str, text: &str) -> Vec<String> {
    let t = tokens(&code_only(text));
    let mut found = Vec::new();
    for (i, x) in t.iter().enumerate() {
        let w = x.text.as_str();
        if MODEL_IDENTS.contains(&w) {
            found.push(format!(
                "`{w}`: the model of a brick is written in brick-models, not in its builder file"
            ));
        }
        match w {
            "with_env_parts" | "from_parts" => found.push(format!(
                "`{w}` takes closures: an environment or a model written here (use a Pred or a model of brick-models)"
            )),
            "macro_rules" | "macro" | "$" | "mod" | "extern" => found.push(format!(
                "`{w}` can hide code from the scan (no macro, module or extern crate in a builder file)"
            )),
            "include" | "include_str" | "include_bytes"
                if t.get(i + 1).is_some_and(|y| y.text == "!") =>
            {
                found.push(format!("{w}! pulls in a file the scan cannot see"));
            }
            "#" => {
                let mut j = i + 1;
                if t.get(j).is_some_and(|y| y.text == "!") {
                    j += 1;
                }
                if t.get(j).is_some_and(|y| y.text == "[")
                    && t[j..]
                        .iter()
                        .take(LOOKAHEAD)
                        .take_while(|y| y.text != "]")
                        .any(|y| y.text == "path")
                {
                    found.push("#[path] loads code from a file the scan cannot see".to_string());
                }
            }
            _ => {}
        }
    }
    // The names brought in by `use brick_models::models::<own>::{a, b}` (or `::a;`).
    let mut imported: BTreeSet<&str> = BTreeSet::new();
    for (i, w) in t.windows(7).enumerate() {
        let path = ["brick_models", ":", ":", "models", ":", ":", own];
        if w.iter().map(|x| x.text.as_str()).eq(path) {
            let tail = &t[i + 7..];
            if tail.len() >= 3 && tail[0].text == ":" && tail[1].text == ":" {
                if tail[2].text == "{" {
                    imported.extend(
                        tail[3..]
                            .iter()
                            .take(LOOKAHEAD)
                            .take_while(|x| x.text != "}")
                            .filter(|x| is_word(&x.text))
                            .map(|x| x.text.as_str()),
                    );
                } else if is_word(&tail[2].text) {
                    imported.insert(tail[2].text.as_str());
                }
            }
        }
    }
    // A native form is a call of something `brick-models` provides: `.with_native(native(w))`.
    for (i, x) in t.iter().enumerate() {
        if x.text == "with_native" {
            let ok = t.get(i + 1).is_some_and(|y| y.text == "(")
                && t.get(i + 2)
                    .is_some_and(|y| imported.contains(y.text.as_str()))
                && t.get(i + 3).is_some_and(|y| y.text == "(");
            if !ok {
                found.push(
                    "`with_native` must be given a call of a function imported from brick_models"
                        .to_string(),
                );
            }
        }
    }
    found.extend(brick_path_problems(own, &t, &imported));
    let named = t.windows(7).any(|w| {
        w[0].text == "brick_models"
            && w[1].text == ":"
            && w[2].text == ":"
            && w[3].text == "models"
            && w[4].text == ":"
            && w[5].text == ":"
            && w[6].text == own
    });
    if !named {
        found.push(format!(
            "the file never names its model `brick_models::models::{own}`"
        ));
    }
    found.sort();
    found.dedup();
    found
}

/// Where, outside a brick file, a specification is *implemented* (`impl <path>Spec for X`,
/// `impl <path>Pred for X`) or its trait renamed (`Spec as S`), as readable messages.  Comments and
/// string literals do not count (the text is lexed first), and a bound (`impl<S: Spec> T for X`)
/// is not an implementation.  Used on the modules of this crate and on the crates a brick may
/// import from: a model is written in `brick-models`, nowhere else.
pub fn model_impls(text: &str) -> Vec<String> {
    let t = tokens(&code_only(text));
    let mut found = Vec::new();
    for (i, x) in t.iter().enumerate() {
        let w = x.text.as_str();
        if matches!(w, "Spec" | "Pred") && t.get(i + 1).is_some_and(|y| y.text == "as") {
            found.push(format!("`{w} as ...` renames the trait of a specification"));
        }
        if w != "impl" {
            continue;
        }
        let mut j = i + 1;
        let mut depth = 0usize;
        let mut path: Vec<&str> = Vec::new();
        let mut generics = t.get(j).is_some_and(|y| y.text == "<");
        for y in t[j..].iter().take(LOOKAHEAD) {
            let yt = y.text.as_str();
            match yt {
                "<" => depth += 1,
                ">" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        generics = false;
                    }
                }
                "{" | ";" | "," | ")" | "where" if depth == 0 && !generics => break,
                "for" if depth == 0 && !generics => {
                    if path.iter().any(|p| matches!(*p, "Spec" | "Pred")) {
                        found.push("an `impl ... Spec/Pred for` outside brick-models".to_string());
                    }
                    break;
                }
                _ if depth == 0 && !generics && is_word(yt) => path.push(yt),
                _ => {}
            }
            j += 1;
        }
        let _ = j;
    }
    found.sort();
    found.dedup();
    found
}

/// Names a brick file may start a path with without importing them: the prelude and the
/// primitive types.
const PRELUDE: [&str; 33] = [
    "Self", "Vec", "String", "Option", "Result", "Box", "Some", "None", "Ok", "Err", "Default",
    "From", "Into", "Iterator", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32",
    "i64", "i128", "isize", "f32", "f64", "char", "str", "bool", "ToString", "Clone",
];

/// Words that introduce a name; a name that is imported from `brick-models` may not be
/// re-introduced by any of them (it would shadow the import).
const BINDERS: [&str; 13] = [
    "let", "mut", "fn", "static", "const", "ref", "for", "struct", "enum", "type", "trait",
    "union", "as",
];

/// The crates a path in a brick file may start at, or `None` if `t[i..]` (the first segment of a
/// path) starts somewhere else.  `crate` must continue `::kit`, `brick_models` must continue
/// `::models::<own>`.
fn path_root_allowed(t: &[Tok], i: usize, own: &str) -> bool {
    let word = |k: usize| t.get(i + k).map(|x| x.text.as_str());
    match word(0) {
        Some("crate") => colons(t, i + 1) && word(3) == Some("kit"),
        Some("brick_models") => {
            colons(t, i + 1)
                && word(3) == Some("models")
                && colons(t, i + 4)
                && word(6) == Some(own)
        }
        Some("brick_kit" | "hw_proof" | "std" | "core" | "alloc") => true,
        Some(w) => w.starts_with("hnl_"),
        None => false,
    }
}

/// The path and binding rules of a brick source file (see [`brick_source_problems`]).
///
/// * Every `use` starts at an allowed root (`crate::kit`, `brick_kit`,
///   `brick_models::models::<own>`, `hnl_*`, `hw_proof`, `std`, `core`, `alloc`) and has no glob;
///   `super::`, `self::`, a leading `::` and any other `crate::` module are refused.
/// * A path written inline (`other::Thing::new()`) must start at a name the file imported, at an
///   allowed root, at a prelude name or at a type the file defines: a fully qualified path
///   cannot reach what a `use` would have refused.
/// * A name imported from the own model module is not re-bound (`let`, `fn`, `static`, `const`,
///   `as`, a closure or pattern binding); a lower-case one (a function) is only ever called.
/// * No `move` (a closure that carries a model in).
fn brick_path_problems(own: &str, t: &[Tok], imported: &BTreeSet<&str>) -> Vec<String> {
    let mut found = Vec::new();
    let mut introduced: BTreeSet<&str> = BTreeSet::new();
    let mut in_use = vec![false; t.len()];
    // `use` declarations
    let mut i = 0;
    while i < t.len() {
        if t[i].text == "use" {
            let end = t[i..]
                .iter()
                .take(4 * LOOKAHEAD)
                .position(|x| x.text == ";");
            let Some(len) = end else {
                // reported once; the rest of the file is not scanned for more
                found.push("a `use` that does not end within 2048 tokens".to_string());
                break;
            };
            let span = i + 1..i + len;
            for k in span.clone() {
                in_use[k] = true;
                if is_word(&t[k].text) && t[k].text != "self" && !colons(t, k + 1) {
                    introduced.insert(t[k].text.as_str());
                }
            }
            in_use[i] = true;
            if !path_root_allowed(t, i + 1, own) {
                let first = t.get(i + 1).map_or("", |x| x.text.as_str());
                found.push(format!(
                    "`use {first}...`: a brick file may import only from crate::kit, brick_kit, brick_models::models::{own}, hnl_*, hw_proof, std, core and alloc"
                ));
            }
            if span.clone().any(|k| t[k].text == "*") {
                found.push("a glob import hides what is imported".to_string());
            }
            i += len;
        }
        i += 1;
    }
    // locally defined names
    let mut local: BTreeSet<&str> = BTreeSet::new();
    for (k, x) in t.iter().enumerate() {
        if matches!(
            x.text.as_str(),
            "struct" | "enum" | "type" | "trait" | "fn" | "const" | "static"
        ) {
            if let Some(n) = t.get(k + 1).filter(|n| is_word(&n.text)) {
                local.insert(n.text.as_str());
            }
        }
    }
    for (k, x) in t.iter().enumerate() {
        let w = x.text.as_str();
        if w == "move" {
            found.push(
                "`move`: a closure that carries a value in is not read by this scan".to_string(),
            );
        }
        if in_use[k] {
            continue;
        }
        let prev = k.checked_sub(1).map(|p| t[p].text.as_str());
        if imported.contains(w) {
            if prev.is_some_and(|p| BINDERS.contains(&p)) {
                found.push(format!(
                    "`{w}` is imported from brick-models and re-bound here"
                ));
            }
            let lower = w.chars().next().is_some_and(|c| c.is_lowercase());
            if lower && t.get(k + 1).map(|y| y.text.as_str()) != Some("(") {
                found.push(format!(
                    "`{w}` (a function of brick-models) is used other than by calling it"
                ));
            }
        }
        // the first segment of an inline path
        let mid_path = k >= 2 && t[k - 1].text == ":" && t[k - 2].text == ":";
        if is_word(w) && colons(t, k + 1) && !mid_path && prev != Some(".") {
            let ok = path_root_allowed(t, k, own)
                || imported.contains(w)
                || introduced.contains(w)
                || local.contains(w)
                || PRELUDE.contains(&w);
            if !ok {
                found.push(format!(
                    "the path `{w}::...` starts outside the allowed roots (a model must come from brick_models::models::{own})"
                ));
            }
        }
        // a path with a leading `::`
        if w == ":" && colons(t, k) && !mid_path && prev != Some(":") && !prev.is_some_and(is_word)
        {
            if let Some(n) = t.get(k + 2) {
                if !path_root_allowed(t, k + 2, own) {
                    found.push(format!(
                        "the path `::{}...` starts outside the allowed roots",
                        n.text
                    ));
                }
            }
        }
    }
    found
}

// --------------------------------------------------------------------------- manifests --

/// Which dependency table a dependency was declared in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepKind {
    /// `[dependencies]` (also `[target.<cfg>.dependencies]`).
    Normal,
    /// `[dev-dependencies]`.
    Dev,
    /// `[build-dependencies]`.
    Build,
}

/// One dependency of a manifest, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dep {
    /// The key (the name the crate is imported by).
    pub key: String,
    /// `package = "..."`: the real crate name when the key is a rename.
    pub package: Option<String>,
    /// `path = "..."`.
    pub path: Option<String>,
    /// `workspace = true` (or `x.workspace = true`).
    pub workspace: bool,
    /// The table it came from.
    pub kind: DepKind,
    /// Declared in `[workspace.dependencies]`.
    pub in_workspace: bool,
}

impl Dep {
    /// Every name this dependency can be known by: the key, the real package name, and the name
    /// of the directory a `path` points at (`../hnl-builder` is `hnl-builder` whatever the key).
    pub fn names(&self) -> Vec<String> {
        let mut out = vec![self.key.clone()];
        out.extend(self.package.clone());
        if let Some(p) = &self.path {
            let last = p
                .split(['/', '\\'])
                .rfind(|c| !c.is_empty() && *c != "." && *c != "..");
            out.extend(last.map(str::to_string));
        }
        out
    }
}

/// What the program reads from a `Cargo.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// `[package] name`.
    pub name: Option<String>,
    /// Every dependency, in every table.
    pub deps: Vec<Dep>,
    /// The manifest has a `[workspace]` (or `workspace.*`) table: it declares a workspace root.
    pub has_workspace: bool,
}

/// `line` without a trailing `# comment` (a `#` inside a quoted string is not a comment).
fn strip_comment(line: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in line.chars() {
        match quote {
            Some(q) => {
                out.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' && q == '"' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None if c == '#' => break,
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

/// Split `s` at `sep` outside quotes and brackets.
fn split_outside(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut depth = 0i32;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' && q == '"' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            '{' | '[' => {
                depth += 1;
                cur.push(c);
            }
            '}' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            c if c == sep && depth == 0 => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// A dotted TOML key as its segments (`target.'cfg(unix)'.dependencies.x`).
fn split_key(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for seg in split_outside(s, '.') {
        let seg = seg.trim();
        let name = match seg.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let inner = seg[1..]
                    .strip_suffix(q)
                    .ok_or_else(|| "an unterminated quoted key".to_string())?;
                inner.to_string()
            }
            _ => seg.to_string(),
        };
        if name.is_empty() {
            return Err("an empty key".to_string());
        }
        out.push(name);
    }
    Ok(out)
}

/// The text of a TOML string value (`"x"` or `'x'`), if it is one.
fn string_value(v: &str) -> Option<String> {
    let v = v.trim();
    let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inner = v[1..].strip_suffix(q)?;
    Some(inner.to_string())
}

/// The `key = value` pairs of an inline table `{ a = 1, b = "x" }`.
fn inline_pairs(v: &str) -> Result<Vec<(String, String)>, String> {
    let inner = v
        .trim()
        .strip_prefix('{')
        .and_then(|r| r.strip_suffix('}'))
        .ok_or_else(|| "an inline table without its braces".to_string())?;
    let mut out = Vec::new();
    for part in split_outside(inner, ',') {
        if part.trim().is_empty() {
            continue;
        }
        let parts = split_outside(&part, '=');
        if parts.len() < 2 {
            return Err("an inline table entry without `=`".to_string());
        }
        let key = split_key(&parts[0])?.join(".");
        out.push((key, parts[1..].join("=")));
    }
    Ok(out)
}

/// Where in a dotted path a dependency table sits: `dependencies` at the root, under `workspace`,
/// or under `target.<cfg>`.
fn kind_index(full: &[String]) -> Option<(usize, DepKind)> {
    full.iter().enumerate().find_map(|(k, s)| {
        let kind = match s.as_str() {
            "dependencies" => DepKind::Normal,
            "dev-dependencies" => DepKind::Dev,
            "build-dependencies" => DepKind::Build,
            _ => return None,
        };
        let placed =
            k == 0 || (k == 1 && full[0] == "workspace") || (k == 2 && full[0] == "target");
        placed.then_some((k, kind))
    })
}

/// Read a `Cargo.toml`: the package name and every dependency, in `[dependencies]`,
/// `[dev-dependencies]`, `[build-dependencies]`, `[target.<cfg>.<kind>]` and `[workspace.dependencies]`,
/// written as `name = "1"`, `name = { path = ... }`, `[dependencies.name]`, `name.path = ...`, or
/// `dependencies.name = { ... }` at the top.  A small reader of the subset the repository's
/// manifests use; text it cannot read is an `Err` (fail closed), never a panic.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    // TOML spellings this reader does not interpret are refused, not guessed at: a backslash
    // escape can spell a key or a value (`"hnl-b\u0075ilder"`), and a multi-line string can hold
    // what looks like a table header or a dependency line.
    if text.contains('\\') || text.contains("\"\"\"") || text.contains("'''") {
        return Err(
            "a manifest with a backslash or a multi-line string is not read (refused, not guessed)"
                .to_string(),
        );
    }
    let mut manifest = Manifest::default();
    let mut index: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut table: Vec<String> = Vec::new();

    let mut add = |manifest: &mut Manifest,
                   full: &[String],
                   k: usize,
                   kind: DepKind,
                   name: &str,
                   field: Option<(&str, &str)>| {
        let scope = format!("{}\u{1}{name}", full[..=k].join("\u{1}"));
        let at = *index.entry(scope).or_insert_with(|| {
            manifest.deps.push(Dep {
                key: name.to_string(),
                package: None,
                path: None,
                workspace: false,
                kind,
                in_workspace: full[0] == "workspace",
            });
            manifest.deps.len() - 1
        });
        let dep = &mut manifest.deps[at];
        match field {
            Some(("package", v)) => dep.package = string_value(v),
            Some(("path", v)) => dep.path = string_value(v),
            Some(("workspace", v)) => dep.workspace = v.trim() == "true",
            _ => {}
        }
    };

    for (n, raw) in text.lines().enumerate() {
        let line = strip_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let at = |m: String| format!("line {}: {m}", n + 1);
        if let Some(inner) = line.strip_prefix('[') {
            let header = inner.trim_start_matches('[');
            let Some(header) = header.trim_end().strip_suffix(']') else {
                return Err(at("a table header without `]`".to_string()));
            };
            let header = header.trim_end_matches(']');
            table = split_key(header).map_err(&at)?;
            manifest.has_workspace |= table.first().is_some_and(|f| f == "workspace");
            if let Some((k, kind)) = kind_index(&table) {
                if let Some(name) = table.get(k + 1) {
                    add(&mut manifest, &table, k, kind, name, None);
                }
            }
            continue;
        }
        let parts = split_outside(line, '=');
        if parts.len() < 2 {
            if kind_index(&table).is_some() && !line.starts_with(['"', '\'', ']']) {
                return Err(at("a dependency line without `=`".to_string()));
            }
            continue; // a continuation of a multi-line value elsewhere
        }
        let value = parts[1..].join("=");
        let keysegs = match split_key(&parts[0]) {
            Ok(k) => k,
            Err(e) if kind_index(&table).is_some() => return Err(at(e)),
            Err(_) => continue,
        };
        let full: Vec<String> = table.iter().cloned().chain(keysegs).collect();
        manifest.has_workspace |= full.first().is_some_and(|f| f == "workspace");
        if full == ["package", "name"] {
            manifest.name = string_value(&value);
            continue;
        }
        let Some((k, kind)) = kind_index(&full) else {
            continue;
        };
        let rest = &full[k + 1..];
        match rest.len() {
            0 => {
                for (name, v) in inline_pairs(&value).map_err(&at)? {
                    add(&mut manifest, &full, k, kind, &name, None);
                    if v.trim().starts_with('{') {
                        for (f, fv) in inline_pairs(&v).map_err(&at)? {
                            add(&mut manifest, &full, k, kind, &name, Some((&f, &fv)));
                        }
                    }
                }
            }
            1 => {
                add(&mut manifest, &full, k, kind, &rest[0], None);
                if value.trim().starts_with('{') {
                    for (f, fv) in inline_pairs(&value).map_err(&at)? {
                        add(&mut manifest, &full, k, kind, &rest[0], Some((&f, &fv)));
                    }
                }
            }
            _ => add(
                &mut manifest,
                &full,
                k,
                kind,
                &rest[0],
                Some((&rest[1], &value)),
            ),
        }
    }
    Ok(manifest)
}

/// The tables a crate manifest of `brick-models` may have.  Anything else (`[lib]`, `[[bin]]`,
/// `[[example]]`, `[[test]]`, `[[bench]]`, `[target]`, `[features]`, `[workspace]`, `[patch]`,
/// a top-level `build = ...`) can name another crate root or another build.
pub const MANIFEST_TABLES: [&str; 4] = ["package", "dependencies", "dev-dependencies", "lints"];

/// Keys of `[package]` that change what cargo compiles.
pub const PACKAGE_KEYS_REFUSED: [&str; 8] = [
    "build",
    "autobins",
    "autoexamples",
    "autotests",
    "autobenches",
    "autolib",
    "workspace",
    "links",
];

/// What in a `Cargo.toml` can name another crate root or another build, as readable messages.
///
/// Every table header and every `key = ...` line is read with the same reader as
/// [`parse_manifest`] (so `[ lib ]`, `["lib"]`, `[[ bin ]]`, `lib . path`, `"build" = ...` and a
/// top-level `lib = { path = ... }` are all seen as what they are), and its **first segment**
/// must be one of [`MANIFEST_TABLES`]; inside `[package]` the keys in
/// [`PACKAGE_KEYS_REFUSED`] are refused.  Text the reader cannot read is itself a problem.
pub fn manifest_layout_problems(text: &str) -> Vec<String> {
    if let Err(e) = parse_manifest(text) {
        return vec![e];
    }
    let mut found = Vec::new();
    let mut table: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = strip_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let full: Vec<String> = if let Some(inner) = line.strip_prefix('[') {
            let header = inner.trim_start_matches('[').trim_end();
            let Some(header) = header.strip_suffix(']') else {
                found.push(format!("`{line}`: a table header without `]`"));
                continue;
            };
            match split_key(header.trim_end_matches(']')) {
                Ok(k) => {
                    table = k.clone();
                    k
                }
                Err(e) => {
                    found.push(format!("`{line}`: {e}"));
                    continue;
                }
            }
        } else {
            let parts = split_outside(line, '=');
            if parts.len() < 2 {
                continue; // a continuation of a multi-line value
            }
            match split_key(&parts[0]) {
                Ok(k) => {
                    let full: Vec<String> = table.iter().cloned().chain(k).collect();
                    let deps = matches!(
                        full.first().map(String::as_str),
                        Some("dependencies" | "dev-dependencies")
                    );
                    if !deps && parts[1..].join("=").trim_start().starts_with('{') {
                        found.push(format!(
                            "`{line}`: an inline table outside the dependencies can hide keys (`package = {{ build = ... }}`)"
                        ));
                    }
                    full
                }
                Err(_) => continue,
            }
        };
        let first = full.first().map_or("", String::as_str);
        if !MANIFEST_TABLES.contains(&first) {
            found.push(format!(
                "`{line}`: `{first}` is not one of the tables {MANIFEST_TABLES:?} (it could name another crate root or build)"
            ));
        } else if first == "package"
            && full
                .get(1)
                .is_some_and(|k| PACKAGE_KEYS_REFUSED.contains(&k.as_str()))
        {
            found.push(format!(
                "`{line}`: package.{} changes what is compiled",
                full[1]
            ));
        }
    }
    found.sort();
    found.dedup();
    found
}

/// Every name a `Cargo.toml` depends on, in any table (see [`parse_manifest`] and [`Dep::names`]).
pub fn manifest_deps(text: &str) -> Result<BTreeSet<String>, String> {
    Ok(parse_manifest(text)?
        .deps
        .iter()
        .flat_map(Dep::names)
        .collect())
}

/// One forbidden dependency edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    /// The crate that has the dependency.
    pub from: String,
    /// The crate it depends on.
    pub to: String,
}

/// The forbidden edges: from `brick-models` (its manifest text) to a builder crate, and from any
/// of `builders` (`(crate name, manifest text)`) to `brick-models`.  Direct dependencies only;
/// [`reachable`] follows path dependencies.
pub fn check_edges(
    models_manifest: &str,
    builders: &[(String, String)],
) -> Result<Vec<Edge>, String> {
    let mut edges = Vec::new();
    for dep in manifest_deps(models_manifest)? {
        if is_builder_crate(&dep) {
            edges.push(Edge {
                from: "brick-models".to_string(),
                to: dep,
            });
        }
    }
    for (name, text) in builders {
        if manifest_deps(text)?.contains("brick-models") {
            edges.push(Edge {
                from: name.clone(),
                to: "brick-models".to_string(),
            });
        }
    }
    Ok(edges)
}

/// How many crates [`reachable`] visits (or holds queued) before it gives up.
pub const MAX_CRATES: usize = 512;

/// `p` with `.` and `a/..` removed (no file system access).
fn lexical(p: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if out
                    .components()
                    .next_back()
                    .is_some_and(|l| matches!(l, Component::Normal(_))) =>
            {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Every crate name reachable from the crate in `root` by following **path** dependencies
/// (`read` returns a manifest's text, `Ok(None)` if there is none): the keys, package names and
/// directory names of all dependencies, and the package name of every visited crate.
///
/// What it refuses (an `Err`, never a skip), because each is a way past the scan:
/// * a path dependency whose manifest does not exist;
/// * an absolute path, or any crate that is not under `workspace_root`;
/// * a crate other than the workspace root itself that declares a `[workspace]`, since
///   `workspace = true` is resolved against `workspace_root` and a nested workspace would mean
///   something else;
/// * more than [`MAX_CRATES`] crates visited or queued.
///
/// The root's `[dev-dependencies]` count; those of the crates below it do not (they are not
/// built for a dependent).  **What it does not walk:** registry and git dependencies (they are
/// outside this repository, and a crate on a registry cannot depend on a path crate here).
pub fn reachable(
    root: &std::path::Path,
    workspace_root: &std::path::Path,
    read: &dyn Fn(&std::path::Path) -> Result<Option<String>, String>,
) -> Result<BTreeSet<String>, String> {
    let workspace_root = lexical(workspace_root);
    let workspace = match read(&workspace_root.join("Cargo.toml"))? {
        Some(t) => parse_manifest(&t)?,
        None => Manifest::default(),
    };
    let mut names = BTreeSet::new();
    let mut seen: BTreeSet<std::path::PathBuf> = BTreeSet::new();
    let mut queue: Vec<(std::path::PathBuf, bool)> = Vec::new();
    let enqueue = |dir: std::path::PathBuf,
                   is_root: bool,
                   seen: &mut BTreeSet<std::path::PathBuf>,
                   queue: &mut Vec<(std::path::PathBuf, bool)>|
     -> Result<(), String> {
        if !dir.starts_with(&workspace_root) {
            return Err(format!(
                "{} is not under the packages root {}",
                dir.display(),
                workspace_root.display()
            ));
        }
        // Checked before it is queued, so the queue holds each crate at most once.
        if seen.insert(dir.clone()) {
            if seen.len() > MAX_CRATES {
                return Err(format!("more than {MAX_CRATES} crates are reachable"));
            }
            queue.push((dir, is_root));
        }
        Ok(())
    };
    enqueue(lexical(root), true, &mut seen, &mut queue)?;
    while let Some((dir, is_root)) = queue.pop() {
        let Some(text) = read(&dir.join("Cargo.toml"))? else {
            return Err(format!("{} has no Cargo.toml", dir.display()));
        };
        let manifest = parse_manifest(&text)?;
        if manifest.has_workspace && dir != workspace_root {
            return Err(format!(
                "{} declares a [workspace]: only the packages root may",
                dir.display()
            ));
        }
        names.extend(manifest.name.clone());
        for dep in manifest.deps.iter().filter(|d| !d.in_workspace) {
            if !is_root && dep.kind == DepKind::Dev {
                continue;
            }
            names.extend(dep.names());
            let (path, base) = match (&dep.path, dep.workspace) {
                (Some(p), _) => (Some(p.clone()), dir.clone()),
                (None, true) => {
                    let shared = workspace
                        .deps
                        .iter()
                        .find(|w| w.in_workspace && w.key == dep.key);
                    if let Some(w) = shared {
                        names.extend(w.names());
                    }
                    (shared.and_then(|w| w.path.clone()), workspace_root.clone())
                }
                (None, false) => (None, dir.clone()),
            };
            if let Some(p) = path {
                let path = std::path::Path::new(&p);
                if path.is_absolute() || path.has_root() {
                    return Err(format!("an absolute path dependency {p:?}"));
                }
                enqueue(lexical(&base.join(path)), false, &mut seen, &mut queue)?;
            }
        }
    }
    Ok(names)
}
