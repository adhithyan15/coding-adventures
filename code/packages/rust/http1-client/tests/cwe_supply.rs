//! CWE-1104: what ships to a customer is repo-owned. The shipped closure of
//! this crate is walked from its manifest, `path =` by `path =`, through every
//! normal and build dependency table, and anything with no path is reported.
//! Dev-dependencies do not ship and are not followed.
//!
//! The walker reads the small part of TOML a manifest uses for dependencies,
//! and fails closed: a shipped dependency it cannot place on disk is reported.
//! It is handed the way to read a manifest, so that its own controls run on
//! manifests held in memory.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects
)]

use std::collections::{BTreeMap, BTreeSet};

/// The characters of `text` that are not part of a quoted string, the quotes
/// themselves left out. In a `"` string a backslash takes the next character
/// with it; a `'` string has no escapes.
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

/// A dotted key (`target.'cfg(unix)'.dependencies`) as its parts.
fn key(text: &str) -> Vec<String> {
    split(text, '.')
        .iter()
        .map(|part| part.trim_matches(['"', '\'']).to_string())
        .collect()
}

/// Every `full.dotted.key = value` of a manifest, section names included.
///
/// Panics, rather than leaving lines unread, on what it cannot follow: a
/// string over several lines, or a bracket that never closes.
fn entries(manifest: &str) -> Vec<(Vec<String>, String)> {
    let mut out = Vec::new();
    let mut section = Vec::new();
    let mut pending = String::new();
    assert!(
        !manifest.contains("\"\"\"") && !manifest.contains("'''"),
        "a multi-line string is not followed"
    );
    for line in manifest.lines() {
        // A comment runs from the first `#` outside a string.
        let end = unquoted(line).find(|&(_, c)| c == '#');
        pending.push_str(end.map_or(line, |(i, _)| &line[..i]));
        // A value that spans lines is joined until its brackets close.
        if depth(&pending) > 0 {
            continue;
        }
        let whole = std::mem::take(&mut pending);
        if let Some(name) = whole.strip_prefix('[') {
            section = key(name.trim_matches(['[', ']']));
            // A table with nothing in it still names its dependency.
            out.push((section.clone(), String::new()));
        } else if let Some((left, value)) = whole.split_once('=') {
            let mut full = section.clone();
            full.extend(key(left.trim()));
            out.push((full, value.trim().to_string()));
        }
    }
    assert!(pending.is_empty(), "a bracket never closes: {pending:?}");
    out
}

/// The `path =` of each shipped dependency of one manifest, `None` for one that
/// does not come from a directory here.
fn shipped(manifest: &str) -> BTreeMap<String, Option<String>> {
    let mut found: BTreeMap<String, (Option<String>, bool)> = BTreeMap::new();
    for (full, value) in entries(manifest) {
        let full: Vec<String> = full.iter().map(|part| part.replace('_', "-")).collect();
        let table = match full.first().map(String::as_str) {
            Some("target") => 2,
            _ => 0,
        };
        let kind = full.get(table).map(String::as_str);
        if !matches!(kind, Some("dependencies" | "build-dependencies")) {
            continue;
        }
        let rest = &full[table + 1..];
        let Some(name) = rest.first() else {
            // The whole table written as one value cannot be placed.
            if !value.is_empty() {
                found.entry("(inline table)".into()).or_default();
            }
            continue;
        };
        let dependency = found.entry(name.clone()).or_default();
        let mut fields = Vec::new();
        match (rest.get(1), value.strip_prefix('{')) {
            (Some(field), _) => fields.push((field.clone(), value.clone())),
            (None, Some(table)) => {
                for pair in split(table.trim_end_matches('}'), ',') {
                    if let Some((field, value)) = pair.split_once('=') {
                        fields.push((field.trim().into(), value.trim().to_string()));
                    }
                }
            }
            (None, None) => {}
        }
        for (field, value) in fields {
            match field.as_str() {
                "path" => dependency.0 = Some(value.trim_matches(['"', '\'']).into()),
                "git" => dependency.1 = true,
                _ => {}
            }
        }
    }
    found
        .into_iter()
        .map(|(name, (path, git))| (name, path.filter(|_| !git)))
        .collect()
}

/// A directory the host named, respelled with `/`, the one separator `join`
/// splits at.
///
/// Cargo writes `CARGO_MANIFEST_DIR` the host's way. On Windows that is
/// `D:\a\repo\http1-client`, which holds no `/` at all: `join` would take it
/// for a single part, the first `..` of a manifest would throw all of it away,
/// and the walk would look for `http-core/Cargo.toml` under whatever directory
/// the test happened to run in. Windows accepts `/` in such a path, so
/// respelling it loses nothing. The separator is handed in rather than looked
/// up, so that the Windows case is tested on every host.
fn slashed(directory: &str, separator: char) -> String {
    directory.replace(separator, "/")
}

/// `base` followed by `path`, with `.` and `..` resolved.
fn join(base: &str, path: &str) -> String {
    let mut parts: Vec<&str> = base.split('/').collect();
    for part in path.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// The crates of the shipped closure of `root`, and every shipped dependency
/// that is not one of them, as `directory: name`.
fn closure(root: &str, read: &dyn Fn(&str) -> String) -> (BTreeSet<String>, Vec<String>) {
    let mut seen = BTreeSet::new();
    let mut foreign = Vec::new();
    let mut next = vec![root.to_string()];
    while let Some(directory) = next.pop() {
        if !seen.insert(directory.clone()) {
            continue;
        }
        for (name, path) in shipped(&read(&format!("{directory}/Cargo.toml"))) {
            match path {
                Some(path) => next.push(join(&directory, &path)),
                None => foreign.push(format!("{directory}: {name}")),
            }
        }
    }
    foreign.sort();
    (seen, foreign)
}

/// A workspace in memory: `(directory, manifest)`.
fn fixture(crates: &[(&str, &str)]) -> (BTreeSet<String>, Vec<String>) {
    let files: BTreeMap<String, String> = crates
        .iter()
        .map(|&(at, text)| (format!("/w/{at}/Cargo.toml"), text.to_string()))
        .collect();
    closure("/w/top", &|path| files[path].clone())
}

#[test]
fn cwe_1104_no_dependency_in_the_shipped_closure_comes_from_a_registry() {
    let root = slashed(env!("CARGO_MANIFEST_DIR"), std::path::MAIN_SEPARATOR);
    let (seen, foreign) = closure(&root, &|path| std::fs::read_to_string(path).unwrap());
    assert_eq!(foreign, Vec::<String>::new());
    let names: Vec<&str> = seen.iter().map(|d| d.rsplit('/').next().unwrap()).collect();
    assert_eq!(names, ["http-core", "http1", "http1-client", "tcp-client", "url-parser"]);
}

/// A Windows directory keeps its parents when a manifest climbs out of it.
#[test]
fn cwe_1104_control_a_windows_directory_is_climbed_one_part_at_a_time() {
    let windows = r"D:\a\repo\top";
    assert_eq!(join(&slashed(windows, '\\'), "../low"), "D:/a/repo/low");
    // Control: unrespelled, the whole directory is lost to the one `..`.
    assert_eq!(join(windows, "../low"), "low");
}

/// Every table form that ships, two crates below the one asked about.
#[test]
fn cwe_1104_control_a_registry_dependency_two_crates_down_is_found() {
    const TOP: &str = "[package]\nname = \"top\"\n\n[dependencies]\nmid = { path = \"../mid\" }\n\n\
                       [dev-dependencies]\nproptest = \"1\"\n";
    const MID: &str = "[dependencies.low]\npath = \"../low\" # one further\n";
    let forms = [
        "[dependencies]\nlibc = \"0.2\"",
        "[dependencies]\nlibc = { version = \"0.2\", features = [\n  \"std\",\n] }",
        "[dependencies.libc]\nversion = \"0.2\"",
        "[dependencies]\nlibc.version = \"0.2\"",
        "dependencies.libc = \"0.2\"",
        "[dependencies]\nlibc = { git = \"https://example.test/libc\", path = \"x\" }",
        "[dependencies]\nlibc.workspace = true",
        "[build-dependencies]\nlibc = \"0.2\"",
        "[build_dependencies]\nlibc = \"0.2\"",
        "[build-dependencies.libc]\nversion = \"0.2\"",
        "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"",
        "[target.\"cfg(target_os = \\\"linux\\\")\".dependencies]\nlibc = \"0.2\"",
        "[target.x86_64-unknown-linux-gnu.dependencies.libc]\nversion = \"0.2\"",
        "[target.'cfg(windows)'.build-dependencies]\nlibc = \"0.2\"",
    ];
    for form in forms {
        let low = format!("{form}\n");
        let (seen, foreign) = fixture(&[("top", TOP), ("mid", MID), ("low", &low)]);
        assert_eq!(foreign, ["/w/low: libc"], "{form}");
        assert_eq!(seen.len(), 3, "{form}");
    }
    // A path dependency in any of those tables is followed, not reported.
    // Its value may run over several lines.
    let low = "[target.'cfg(unix)'.build-dependencies]\nleaf = { features = [\n  \"a\",\n], \
               path = \"../leaf\" }\n";
    let leaf = "[dependencies]\nlibc = \"0.2\"\n";
    let (_, foreign) = fixture(&[("top", TOP), ("mid", MID), ("low", low), ("leaf", leaf)]);
    assert_eq!(foreign, ["/w/leaf: libc"]);
    // Dev-dependencies do not ship, wherever they are written.
    let low = "[dev-dependencies]\nlibc = \"0.2\"\n\n[dev-dependencies.rand]\nversion = \"1\"\n\n\
               [target.'cfg(unix)'.dev-dependencies]\nnix = \"0.1\"\n";
    let (seen, foreign) = fixture(&[("top", TOP), ("mid", MID), ("low", low)]);
    assert_eq!((seen.len(), foreign), (3, Vec::new()));
}

/// Brackets in strings and comments hide nothing, and what cannot be read is a
/// failure, not an empty answer.
#[test]
fn cwe_1104_control_brackets_in_strings_and_comments_hide_nothing() {
    const TOP: &str = "[dependencies]\nlow = { path = \"../low\" }\n";
    let tail = "\n[dependencies]\nlibc = \"0.2\"\n";
    for preamble in [
        "[package]\ndescription = \"x [\"",
        "[package]\ndescription = 'x {'",
        "[package]\ndescription = \"a \\\" [\"",
        "[package]\nname = \"low\" # [",
        "[features]\nall = [ # ]\n  \"a\", # [\n] # {",
    ] {
        let low = format!("{preamble}{tail}");
        let (_, foreign) = fixture(&[("top", TOP), ("low", &low)]);
        assert_eq!(foreign, ["/w/low: libc"], "{preamble}");
    }
    for unreadable in [
        "[features]\nall = [\n",
        "[package]\ndescription = \"\"\"\n[dev-dependencies]\n\"\"\"\n",
        "[package]\ndescription = '''\n[dev-dependencies]\n'''\n",
    ] {
        let low = format!("{unreadable}{tail}");
        let read = std::panic::catch_unwind(|| fixture(&[("top", TOP), ("low", &low)]));
        assert!(read.is_err(), "{unreadable}");
    }
}
