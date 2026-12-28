//! # The dependency scan
//!
//! `barcode-layout-1d` must build where there is no font stack, for instance
//! `wasm32-unknown-unknown`. One innocent line in a `Cargo.toml` could undo that,
//! here or in a crate this one depends on, so this test walks the normal and
//! build dependency closure, `path =` by `path =`, and compares it with an
//! allowlist.
//!
//! ```text
//! barcode-layout-1d
//!   +-- paint-instructions
//!   |     +-- pixel-container
//!   +-- text-interfaces            (traits only, no backend)
//! ```
//!
//! An allowlist, not a blocklist: `text-native` is caught, and so is any other
//! newcomer. `dev-dependencies` never reach a consumer and are not followed.
//!
//! ## A strict subset of TOML
//!
//! This is not a TOML parser. It reads a narrow subset, and whatever is outside
//! it is a finding or a panic, never a guess: a guess that differs from Cargo's
//! lets Cargo build one thing while the test looks at another. The approach is
//! the one `http1-client/tests/cwe_supply.rs` settled on.
//!
//! The subset:
//!
//! * lines that are blank, a comment, a `[table]` or `[[table]]` header, or
//!   `key = value`; a value may run over lines while its brackets are open, and
//!   no line of it after the first may begin with `[`;
//! * brackets are counted only outside strings, and may never close more than
//!   they open;
//! * key parts that are bare (`A-Z a-z 0-9 _ -`) or one pair of quotes round
//!   text with no backslash and no quote of the same kind;
//! * no multi-line strings;
//! * dependencies written under a `[...]` header: a `dependencies`,
//!   `build-dependencies` or `target` key written as a value is refused;
//! * a `path` that is one pair of quotes round text with no quote of either
//!   kind and no backslash, and with no `git` or `workspace` beside it (either
//!   one means the `path` may not be where the crate comes from).
//!
//! Outside the model: `[patch]`, `[replace]` and `.cargo/config.toml`, which
//! can redirect a crate from the workspace level. The reader is also looser
//! than TOML in places (duplicate keys pass), and relies on Cargo refusing to
//! build such a manifest.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};

/// The characters of `text` that are not part of a quoted string. In a `"`
/// string a backslash takes the next character with it; a `'` string has no
/// escapes.
fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let (mut quote, mut escaped) = (None, false);
    text.char_indices().filter(move |&(_, c)| {
        match quote {
            Some(_) if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None => return true,
        }
        false
    })
}

/// How many more brackets `text` opens than it closes.
fn depth(text: &str) -> i32 {
    unquoted(text)
        .map(|(_, c)| match c {
            '[' | '{' => 1,
            ']' | '}' => -1,
            _ => 0,
        })
        .sum()
}

/// Split at `at`, outside quotes and brackets.
fn split(text: &str, at: char) -> Vec<&str> {
    let (mut pieces, mut start, mut open) = (Vec::new(), 0, 0i32);
    for (i, c) in unquoted(text) {
        match c {
            '[' | '{' => open += 1,
            ']' | '}' => open -= 1,
            _ if c == at && open == 0 => {
                pieces.push(text[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(text[start..].trim());
    pieces
}

/// The text inside `text`, when all of it is one quoted string.
fn unquote(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let inner = text.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inner.contains(quote)).then_some(inner)
}

/// One part of a key, without its quotes.
fn key_part(part: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let name = match unquote(part) {
        Some(inner) if !inner.contains('\\') => Some(inner),
        Some(_) => None,
        None => Some(part).filter(|p| !p.is_empty() && p.chars().all(bare)),
    };
    name.unwrap_or_else(|| panic!("a key outside the subset: {part:?}"))
        .to_string()
}

/// A dotted key (`target.'cfg(unix)'.dependencies`) as its parts.
fn key(text: &str) -> Vec<String> {
    split(text, '.').into_iter().map(key_part).collect()
}

/// `key = value`, cut at the first `=` outside quotes.
fn assignment(text: &str) -> Option<(&str, &str)> {
    let (at, _) = unquoted(text).find(|&(_, c)| c == '=')?;
    Some((text[..at].trim(), text[at + 1..].trim()))
}

/// The name in `[name]` or `[[name]]`.
fn header(line: &str) -> Option<&str> {
    match line.strip_prefix("[[") {
        Some(rest) => rest.strip_suffix("]]"),
        None => line.strip_prefix('[')?.strip_suffix(']'),
    }
}

/// Cargo reads `build_dependencies` as `build-dependencies`.
fn is_dependency_table(part: &str) -> bool {
    matches!(
        part.replace('_', "-").as_str(),
        "dependencies" | "build-dependencies"
    )
}

/// Every `full.dotted.key = value` of a manifest, table names included.
///
/// Panics, rather than leaving lines unread, on anything outside the subset.
fn entries(manifest: &str) -> Vec<(Vec<String>, String)> {
    let mut out = Vec::new();
    let mut section: Vec<String> = Vec::new();
    let mut pending = String::new();
    assert!(
        !manifest.contains("\"\"\"") && !manifest.contains("'''"),
        "a multi-line string is not followed"
    );
    // `lines` ends a line at `\n` or `\r\n`.
    for line in manifest.lines() {
        // A comment runs from the first `#` outside a string.
        let end = unquoted(line).find(|&(_, c)| c == '#');
        let line = end.map_or(line, |(i, _)| &line[..i]);
        assert!(
            pending.is_empty() || !line.trim_start().starts_with('['),
            "a bracket is still open at {line:?}"
        );
        pending.push_str(line);
        // A value that spans lines is joined until its brackets close.
        let open = depth(&pending);
        assert!(open >= 0, "a bracket closes that never opened: {pending:?}");
        if open > 0 {
            continue;
        }
        let joined = std::mem::take(&mut pending);
        let whole = joined.trim();
        if whole.is_empty() {
            continue;
        }
        if whole.starts_with('[') {
            let name = header(whole).unwrap_or_else(|| panic!("not a table: {whole:?}"));
            section = key(name.trim());
            // A table with nothing in it still names its dependency.
            out.push((section.clone(), String::new()));
        } else {
            let (left, value) = assignment(whole).unwrap_or_else(|| panic!("not a key: {whole:?}"));
            let left = key(left);
            // A dependency table written as a key would be read as something
            // else, or not at all.
            let hides = match section.first() {
                None => is_dependency_table(&left[0]) || left[0] == "target",
                Some(first) => first == "target" && section.len() < 3,
            };
            assert!(!hides, "dependencies must be under a header: {whole:?}");
            let mut full = section.clone();
            full.extend(left);
            out.push((full, value.to_string()));
        }
    }
    assert!(pending.is_empty(), "a bracket never closes: {pending:?}");
    out
}

/// The `path =` of each shipped dependency of one manifest, as its value is
/// written, `None` for one that does not come from a directory here.
///
/// A dependency is told apart by the table that names it as well as by its
/// name, so a `path` in one table cannot stand for another.
fn shipped(manifest: &str) -> Vec<(String, Option<String>)> {
    let mut found: BTreeMap<(Vec<String>, String), (Option<String>, bool)> = BTreeMap::new();
    for (full, value) in entries(manifest) {
        let table = if full.first().is_some_and(|part| part == "target") {
            2
        } else {
            0
        };
        if !full
            .get(table)
            .is_some_and(|part| is_dependency_table(part))
        {
            continue;
        }
        let (prefix, rest) = full.split_at(table + 1);
        let Some(name) = rest.first() else {
            continue;
        };
        let dependency = found.entry((prefix.to_vec(), name.clone())).or_default();
        let mut fields = Vec::new();
        match (rest.get(1), value.strip_prefix('{')) {
            (Some(field), _) => fields.push((field.clone(), value.clone())),
            (None, Some(table)) => {
                let table = table
                    .strip_suffix('}')
                    .unwrap_or_else(|| panic!("not an inline table: {value:?}"));
                for pair in split(table, ',') {
                    if pair.is_empty() {
                        continue;
                    }
                    let (field, value) =
                        assignment(pair).unwrap_or_else(|| panic!("not a key: {pair:?}"));
                    fields.push((key(field).remove(0), value.to_string()));
                }
            }
            (None, None) => {}
        }
        for (field, value) in fields {
            match field.as_str() {
                "path" => dependency.0 = Some(value),
                "git" | "workspace" => dependency.1 = true,
                _ => {}
            }
        }
    }
    found
        .into_iter()
        .map(|((_, name), (path, elsewhere))| (name, path.filter(|_| !elsewhere)))
        .collect()
}

/// `base` followed by a manifest's `path =`, with `.` and `..` resolved. Built
/// from [`Path`] components, so a Windows `CARGO_MANIFEST_DIR` works too.
fn join(base: &Path, path: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for part in Path::new(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// What the walk found.
struct Closure {
    /// The directory of every crate reached.
    seen: BTreeSet<PathBuf>,
    /// Every shipped dependency that could not be placed, and every manifest
    /// that could not be read.
    findings: Vec<(PathBuf, String)>,
}

/// Walk the shipped closure of `root`, reading manifests through `read` so the
/// controls can run on manifests held in memory.
fn closure(root: &Path, read: &dyn Fn(&Path) -> io::Result<String>) -> Closure {
    let mut seen = BTreeSet::new();
    let mut findings = Vec::new();
    let mut next = vec![root.to_path_buf()];
    while let Some(directory) = next.pop() {
        if !seen.insert(directory.clone()) {
            continue;
        }
        let Ok(manifest) = read(&directory.join("Cargo.toml")) else {
            findings.push((directory, "(Cargo.toml not read)".to_string()));
            continue;
        };
        for (name, path) in shipped(&manifest) {
            let finding = match path {
                // `\` separates on Windows only, and a TOML escape can spell a
                // directory the raw text does not.
                Some(value) if value.contains('\\') => format!("(backslash in path: {name})"),
                Some(value) => match unquote(&value).filter(|p| !p.contains(['"', '\''])) {
                    Some(path) => {
                        next.push(join(&directory, path));
                        continue;
                    }
                    None => format!("(quote in path: {name})"),
                },
                None => name,
            };
            findings.push((directory.clone(), finding));
        }
    }
    findings.sort();
    Closure { seen, findings }
}

/// Where the in-memory workspace has its crate `name`.
fn at(name: &str) -> PathBuf {
    Path::new("w").join(name)
}

/// A workspace in memory: `(directory, manifest)`, walked from `top`.
fn fixture(crates: &[(&str, &str)]) -> Closure {
    let files: BTreeMap<PathBuf, String> = crates
        .iter()
        .map(|&(name, text)| (at(name).join("Cargo.toml"), text.to_string()))
        .collect();
    closure(&at("top"), &|file| {
        files
            .get(file)
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    })
}

/// `top` as given, with crates named `low` and `text-native` for a path to
/// reach.
fn walk(top: &str) -> Closure {
    fixture(&[("top", top), ("low", ""), ("text-native", "")])
}

/// Whether the walk of `manifest` stops at a panic, both when it is the crate
/// at the top and when it is one below.
fn refused(manifest: &str) -> bool {
    let top = "[dependencies]\nlow = { path = \"../low\" }\n";
    let direct = std::panic::catch_unwind(|| walk(manifest)).is_err();
    let below = std::panic::catch_unwind(|| fixture(&[("top", top), ("low", manifest)])).is_err();
    direct && below
}

/// Whether the walk reaches `text-native` from `top`.
fn reaches_text_native(top: &str) -> bool {
    walk(top).seen.contains(&at("text-native"))
}

/// The one finding most controls expect.
fn only(name: &str) -> Vec<(PathBuf, String)> {
    vec![(at("top"), name.to_string())]
}

#[test]
fn normal_dependency_closure_has_no_native_text_stack() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let found = closure(root, &|file| std::fs::read_to_string(file));
    assert_eq!(found.findings, []);
    let allowed: BTreeSet<PathBuf> = [
        "barcode-layout-1d",
        "paint-instructions",
        "pixel-container",
        "text-interfaces",
    ]
    .into_iter()
    .map(|name| join(root, &format!("../{name}")))
    .collect();
    assert_eq!(found.seen, allowed);
}

/// The same manifests with `\r\n` line endings give the same answer.
#[test]
fn crlf_manifests_read_like_lf_ones() {
    let crlf = |text: &str| text.replace("\r\n", "\n").replace('\n', "\r\n");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lf = closure(root, &|file| std::fs::read_to_string(file));
    let cr = closure(root, &|file| {
        std::fs::read_to_string(file).map(|text| crlf(&text))
    });
    assert_eq!((cr.seen, cr.findings), (lf.seen, lf.findings));

    let top = "[features]\nall = [ # ]\n  \"a\", # [\n] # {\n\
               [dependencies]\nt = { path = \"../text-native\", features = [\n  \"s\",\n] }\n";
    assert!(reaches_text_native(&crlf(top)));
}

/// Negative control: `text-native` is followed in every table that ships,
/// however the table and the entry are spelled.
#[test]
fn control_text_native_is_seen_in_every_shipped_spelling() {
    const P: &str = "path = \"../text-native\"";
    for form in [
        format!("[dependencies]\ntext-native = {{ {P} }}"),
        format!("[dependencies]\n\"text-native\" = {{ {P} }}"),
        format!("[dependencies]\nfonts = {{ package = \"text-native\", {P} }}"),
        format!("[dependencies]\ntext-native.{P}"),
        format!("[dependencies.text-native]\n{P}"),
        format!("[[dependencies.text-native]]\n{P}"),
        format!("[\"dependencies\"]\ntext-native = {{ {P} }}"),
        format!("['dependencies'.'text-native']\n{P}"),
        format!("[ dependencies ] # shipped\ntext-native = {{ {P} }}"),
        format!("[build-dependencies]\ntext-native = {{ {P} }}"),
        format!("[build_dependencies]\ntext-native = {{ {P} }}"),
        format!("[target.'cfg(unix)'.dependencies]\ntext-native = {{ {P} }}"),
        format!("[target.'cfg(target_os = \"linux\")'.dependencies.text-native]\n{P}"),
        format!("[target.x86_64-unknown-linux-gnu.build-dependencies]\ntext-native = {{ {P} }}"),
        format!("[dependencies]\ntext-native = {{ features = [\n  \"a\",\n], {P} }}"),
    ] {
        assert!(reaches_text_native(&format!("{form}\n")), "{form}");
    }
}

/// A bracket inside a string or a comment neither opens nor closes anything,
/// in the manifest asked about or in one below it.
#[test]
fn control_brackets_in_strings_and_comments_hide_nothing() {
    let top = "[dependencies]\nlow = { path = \"../low\" }\n";
    let tail = "\n[dependencies]\ntext-native = { path = \"../text-native\" }\n";
    for preamble in [
        "[package]\ndescription = \"smile :]\"",
        "[package]\ndescription = \"smile :[\"",
        "[package]\ndescription = \"a }\"",
        "[package]\ndescription = 'x {'",
        "[package]\ndescription = \"a \\\" [\"",
        "[package]\nname = \"low\" # [",
        "[package]\nname = \"low\" # ]",
        // A `#` inside a string starts no comment.
        "[features]\nall = [\"#\"]",
        "[features]\nall = [ # ]\n  \"a\", # [\n] # {",
    ] {
        let manifest = format!("{preamble}{tail}");
        assert!(reaches_text_native(&manifest), "{preamble}");
        let found = fixture(&[("top", top), ("low", &manifest), ("text-native", "")]);
        assert!(found.seen.contains(&at("text-native")), "{preamble}");
    }
}

/// What the reader cannot follow stops it. Each would otherwise leave lines
/// unread, or read them as something Cargo would not.
#[test]
fn control_manifests_outside_the_subset_are_refused() {
    const P: &str = "{ path = \"../text-native\" }";
    for manifest in [
        // Dependency tables written as keys.
        format!("dependencies.text-native = {P}\n"),
        format!("\"dependencies\".text-native = {P}\n"),
        format!("dependencies = {{ text-native = {P} }}\n"),
        format!("build-dependencies.text-native = {P}\n"),
        format!("build_dependencies = {{ text-native = {P} }}\n"),
        format!("target.'cfg(unix)'.dependencies.text-native = {P}\n"),
        format!("target = {{ 'cfg(unix)' = {{ dependencies = {{ t = {P} }} }} }}\n"),
        format!("[target]\n'cfg(unix)'.dependencies.text-native = {P}\n"),
        format!("[target]\n'cfg(unix)' = {{ dependencies = {{ t = {P} }} }}\n"),
        format!("[target.'cfg(unix)']\ndependencies.text-native = {P}\n"),
        format!("[target.'cfg(unix)']\ndependencies = {{ text-native = {P} }}\n"),
        // A bracket that closes without opening.
        "[features]\nall = []]\n".to_string(),
        // Brackets still open at a header.
        "[features]\nall = [\n[dependencies]\n]\n".to_string(),
        // Brackets still open at the end.
        "[features]\nall = [\n".to_string(),
        "[dependencies\n".to_string(),
        // Multi-line strings. Each line reads well on its own.
        "[package]\nd = \"\"\"\n[dev-dependencies]\nx = 1\"\"\"\n".to_string(),
        "[package]\nd = '''\n[dev-dependencies]\nx = 1'''\n".to_string(),
        // Lines and keys with no reading.
        "[dependencies] x\n".to_string(),
        "just words\n".to_string(),
        "\u{feff}[dependencies]\n".to_string(),
        "\u{feff}dependencies.libc = \"1\"\n".to_string(),
        "[dependencies]\nnot a key = \"1\"\n".to_string(),
        // Escapes in headers and keys.
        "[\"d\\u0065pendencies\"]\n".to_string(),
        "[target.\"cfg(target_os = \\\"linux\\\")\".dependencies]\n".to_string(),
        "[dependencies]\n\"te\\u0078t\" = \"1\"\n".to_string(),
        "[dependencies]\nx = { \"p\\u0061th\" = \"../low\" }\n".to_string(),
        // An inline table with something after it.
        "[dependencies]\nx = { path = \"../low\" } y\n".to_string(),
    ] {
        assert!(refused(&manifest), "{manifest:?}");
    }
}

/// A dependency with no directory of its own is reported, and a `path` that
/// does not say where the crate comes from is not followed.
#[test]
fn control_a_dependency_that_cannot_be_placed_is_reported() {
    for form in [
        "[dependencies]\nlow = \"1\"",
        "[dependencies]\nlow.version = \"1\"",
        "[dependencies]\nlow.workspace = true",
        "[dependencies.low]\nversion = \"1\"",
        "[dependencies.low]",
        "[dependencies]\nlow = { git = \"https://example.test/low\", path = \"../low\" }",
        "[dependencies.low]\ngit = \"x\"\npath = \"../low\"",
        "[dependencies]\nlow = { workspace = true, path = \"../low\" }",
        "[dependencies]\nlow.\"workspace\" = true\nlow.path = \"../low\"",
        "[dependencies]\nlow = { version = \"1\", \"'path'\" = \"../low\" }",
    ] {
        let found = walk(&format!("{form}\n"));
        assert_eq!(found.findings, only("low"), "{form}");
        assert_eq!(found.seen.len(), 1, "{form}");
    }
}

/// A `path` in one table does not answer for the same name in another.
#[test]
fn control_one_table_does_not_answer_for_another() {
    let top = "[build-dependencies]\nlow = \"1\"\n[dependencies]\nlow = { path = \"../low\" }\n";
    assert_eq!(walk(top).findings, only("low"));
}

/// A path that leads nowhere is not an empty crate.
#[test]
fn control_a_manifest_that_cannot_be_read_is_reported() {
    let found = walk("[dependencies]\ngone = { path = \"../gone\" }\n");
    assert_eq!(
        found.findings,
        vec![(at("gone"), "(Cargo.toml not read)".to_string())]
    );
}

/// A `path` that is not one plain string is reported, not guessed at.
#[test]
fn control_an_unplain_path_is_reported() {
    for (path, finding) in [
        (r#""..\\low""#, "(backslash in path: low)"),
        (r"'..\low'", "(backslash in path: low)"),
        (r#"".\u002e/low""#, "(backslash in path: low)"),
        (r#"'"../low"'"#, "(quote in path: low)"),
        (r#""../low'""#, "(quote in path: low)"),
        ("../low", "(quote in path: low)"),
    ] {
        let found = walk(&format!("[dependencies]\nlow = {{ path = {path} }}\n"));
        assert_eq!(found.findings, only(finding), "{path}");
        assert_eq!(found.seen.len(), 1, "{path}");
    }
}

#[test]
fn control_dev_dependencies_are_not_followed() {
    let top = "# text-native = \"1\"\n[dev-dependencies]\nt = { path = \"../text-native\" }\n\
               [dev-dependencies.u]\nversion = \"1\"\n\
               [target.'cfg(unix)'.dev-dependencies]\nv = \"1\"\n\
               [dependencies]\nlow = { path = \"../low\" } # text-native\n";
    let found = walk(top);
    assert_eq!(found.findings, []);
    assert_eq!(found.seen, BTreeSet::from([at("top"), at("low")]));
}
