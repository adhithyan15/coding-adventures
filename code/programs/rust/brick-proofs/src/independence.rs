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

/// `r"`, `r#"`, `r##"` ... at `i` (and not an identifier ending in `r`).
fn raw_string_at(b: &[char], i: usize) -> bool {
    if i > 0 && (b[i - 1].is_alphanumeric() || b[i - 1] == '_') {
        return false;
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

/// The names of the dependencies a `Cargo.toml` declares, in any dependency table: `[dependencies]`,
/// `[dev-dependencies]`, `[build-dependencies]`, `[target.<cfg>.<kind>]`, and the dotted forms
/// `[dependencies.<name>]`.  A small reader of the subset the repository's manifests use; text it
/// cannot read is an `Err` (fail closed), never a panic.
pub fn manifest_deps(text: &str) -> Result<BTreeSet<String>, String> {
    let mut deps = BTreeSet::new();
    let mut in_deps = false;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(inner) = line.strip_prefix('[') {
            let Some(header) = inner.strip_suffix(']') else {
                return Err(format!("line {}: a table header without `]`", n + 1));
            };
            let header = header.trim_start_matches('[').trim_end_matches(']').trim();
            let parts: Vec<&str> = header.split('.').map(str::trim).collect();
            let kind = |s: &str| {
                matches!(
                    s,
                    "dependencies" | "dev-dependencies" | "build-dependencies"
                )
            };
            // `[dependencies.foo]`: the dependency is named by the header itself.
            if parts.len() >= 2 && kind(parts[parts.len() - 2]) {
                deps.insert(parts[parts.len() - 1].trim_matches('"').to_string());
                in_deps = false;
            } else {
                in_deps = parts.last().is_some_and(|s| kind(s));
            }
            continue;
        }
        if in_deps {
            let Some((name, _)) = line.split_once('=') else {
                return Err(format!("line {}: a dependency line without `=`", n + 1));
            };
            let name = name.trim().trim_matches('"');
            if name.is_empty() {
                return Err(format!("line {}: an empty dependency name", n + 1));
            }
            deps.insert(name.to_string());
        }
    }
    Ok(deps)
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
/// of `builders` (`(crate name, manifest text)`) to `brick-models`.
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
