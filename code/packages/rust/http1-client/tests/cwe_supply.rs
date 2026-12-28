//! CWE-1104: what ships to a customer is repo-owned. The shipped closure of
//! this crate is walked from its manifest, `path =` by `path =`, through every
//! normal and build dependency table, and anything with no path is reported.
//! Dev-dependencies do not ship and are not followed.
//!
//! The walker reads the small part of TOML a manifest uses for dependencies,
//! and fails closed: a shipped dependency it cannot place on disk is reported.
//! It is handed the way to read a manifest, so that its own controls run on
//! manifests held in memory.
//!
//! Directories are `Path`s, never strings cut at `/`. On Windows
//! `CARGO_MANIFEST_DIR` is `D:\a\...\http1-client`, which holds no `/` at all:
//! treated as one `/`-separated part, the first `..` removes the whole of it
//! and the walk goes looking for `http-core` under the current directory.
//!
//! Run with `--nocapture`, as `BUILD` does, the controls print panic messages.
//! Those are the refusals they ask for; the `test ... ok` line is the result.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects
)]

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};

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

/// `base` followed by the `path =` of a manifest, with `.` and `..` resolved.
/// An absolute `path` replaces `base`, as it does for Cargo. `path` is never
/// one that holds a backslash: `closure` reports those instead.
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
    /// Every shipped dependency with no directory, as `(directory, name)`,
    /// and every manifest that could not be read.
    foreign: Vec<(PathBuf, String)>,
}

/// The name standing for a whole manifest that could not be read.
const UNREAD: &str = "(Cargo.toml not read)";

/// Walk the shipped closure of `root`.
///
/// A manifest that cannot be read hides whatever it depends on, so it is
/// reported beside the foreign dependencies and the answer cannot pass.
///
/// So is a `path =` with a backslash anywhere in its text, which is not
/// followed. The walker would have to guess what it names, and a wrong guess
/// walks one directory while Cargo builds another:
///
/// | written       | Cargo on Unix reads          | Cargo on Windows reads |
/// |---------------|------------------------------|------------------------|
/// | `'..\low'`    | a directory named `..\low`   | `../low`               |
/// | `"..\\low"`   | the same (`\\` is one `\`)    | `../low`               |
/// | `".\u002e/x"` | `../x` (`\u002e` is a `.`)    | `../x`                 |
///
/// The walker does not decode TOML escapes, and every escape begins with a
/// backslash, so one rule covers both hazards. `/` means the same everywhere.
fn closure(root: &Path, read: &dyn Fn(&Path) -> io::Result<String>) -> Closure {
    let mut seen = BTreeSet::new();
    let mut foreign = Vec::new();
    let mut next = vec![root.to_path_buf()];
    while let Some(directory) = next.pop() {
        if !seen.insert(directory.clone()) {
            continue;
        }
        let file = directory.join("Cargo.toml");
        let manifest = match read(&file) {
            Ok(manifest) => manifest,
            Err(error) => {
                eprintln!("cannot read {}: {error}", file.display());
                foreign.push((directory, UNREAD.to_string()));
                continue;
            }
        };
        for (name, path) in shipped(&manifest) {
            match path {
                // `path` is the manifest's own text, quotes removed.
                Some(path) if path.contains('\\') => {
                    let finding = format!("(path with a backslash: {name})");
                    foreign.push((directory.clone(), finding));
                }
                Some(path) => next.push(join(&directory, &path)),
                None => foreign.push((directory.clone(), name)),
            }
        }
    }
    foreign.sort();
    Closure { seen, foreign }
}

/// Where the in-memory workspace has its crate `name`.
fn at(name: &str) -> PathBuf {
    Path::new("/w").join(name)
}

/// A workspace in memory: `(directory, manifest)`.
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

/// The one finding most controls expect: `name`, in the crate `directory`.
fn only(directory: &str, name: &str) -> Vec<(PathBuf, String)> {
    vec![(at(directory), name.to_string())]
}

/// The directory names of the crates reached, in order.
fn names(seen: &BTreeSet<PathBuf>) -> Vec<&str> {
    let mut names: Vec<&str> = seen
        .iter()
        .map(|directory| directory.file_name().unwrap().to_str().unwrap())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn cwe_1104_no_dependency_in_the_shipped_closure_comes_from_a_registry() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let found = closure(root, &|file| std::fs::read_to_string(file));
    assert_eq!(found.foreign, []);
    assert_eq!(
        names(&found.seen),
        [
            "http-core",
            "http1",
            "http1-client",
            "tcp-client",
            "url-parser"
        ]
    );
}

/// Every table form that ships, two crates below the one asked about.
#[test]
fn cwe_1104_control_a_registry_dependency_two_crates_down_is_found() {
    const TOP: &str =
        "[package]\nname = \"top\"\n\n[dependencies]\nmid = { path = \"../mid\" }\n\n\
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
        let found = fixture(&[("top", TOP), ("mid", MID), ("low", &low)]);
        assert_eq!(found.foreign, only("low", "libc"), "{form}");
        assert_eq!(found.seen.len(), 3, "{form}");
    }
    // A path dependency in any of those tables is followed, not reported.
    // Its value may run over several lines.
    let low = "[target.'cfg(unix)'.build-dependencies]\nleaf = { features = [\n  \"a\",\n], \
               path = \"../leaf\" }\n";
    let leaf = "[dependencies]\nlibc = \"0.2\"\n";
    let found = fixture(&[("top", TOP), ("mid", MID), ("low", low), ("leaf", leaf)]);
    assert_eq!(found.foreign, only("leaf", "libc"));
    // Dev-dependencies do not ship, wherever they are written.
    let low = "[dev-dependencies]\nlibc = \"0.2\"\n\n[dev-dependencies.rand]\nversion = \"1\"\n\n\
               [target.'cfg(unix)'.dev-dependencies]\nnix = \"0.1\"\n";
    let found = fixture(&[("top", TOP), ("mid", MID), ("low", low)]);
    assert_eq!((found.seen.len(), found.foreign), (3, Vec::new()));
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
        let found = fixture(&[("top", TOP), ("low", &low)]);
        assert_eq!(found.foreign, only("low", "libc"), "{preamble}");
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

/// A checkout or an editor may end lines with `\r\n`. The walk of the real
/// manifests, and of fixtures whose values and comments span lines, must give
/// the answer it gives for `\n`.
#[test]
fn cwe_1104_crlf_manifests_read_like_lf_ones() {
    let crlf = |text: &str| text.replace("\r\n", "\n").replace('\n', "\r\n");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lf = closure(root, &|file| std::fs::read_to_string(file));
    let cr = closure(root, &|file| {
        std::fs::read_to_string(file).map(|t| crlf(&t))
    });
    assert_eq!((cr.seen, cr.foreign), (lf.seen, lf.foreign));

    let top = "[dependencies]\nlow = { path = \"../low\" } # [\n";
    let low = "[features]\nall = [ # ]\n  \"a\", # [\n] # {\n\
               [dependencies]\nlibc = { version = \"0.2\", features = [\n  \"std\",\n] }\n";
    let found = fixture(&[("top", &crlf(top)), ("low", &crlf(low))]);
    assert_eq!(found.foreign, only("low", "libc"));
    assert_eq!(names(&found.seen), ["low", "top"]);
}

/// A `path =` with a backslash is a finding in every table form, and is not
/// followed, even when a crate sits where one reading of it leads.
#[test]
fn cwe_1104_control_a_path_with_a_backslash_is_reported() {
    const LOW: &str = "[dependencies]\nleaf = { path = \"../leaf\" }\n";
    for path in [r#""..\\low""#, r"'..\low'", r#"".\\..\\low""#] {
        for form in [
            format!("[dependencies]\nlow = {{ path = {path} }}\n"),
            format!("[dependencies.low]\npath = {path}\n"),
            format!("[dependencies]\nlow.path = {path}\n"),
        ] {
            let found = fixture(&[("top", &form), ("low", LOW), ("leaf", "")]);
            assert_eq!(
                found.foreign,
                only("top", "(path with a backslash: low)"),
                "{form}"
            );
            assert_eq!(names(&found.seen), ["top"], "{form}");
        }
    }
}

/// A TOML escape can spell a directory the raw text does not: `".\u002e/low"`
/// is `../low` to Cargo. It is reported, not read as written.
#[test]
fn cwe_1104_control_an_escaped_path_is_reported() {
    for path in [
        r#"".\u002e/low""#,
        r#""..\u002Flow""#,
        r#"".\U0000002e/low""#,
    ] {
        let top = format!("[dependencies]\nlow = {{ path = {path} }}\n");
        let found = fixture(&[("top", &top), ("low", "")]);
        assert_eq!(
            found.foreign,
            only("top", "(path with a backslash: low)"),
            "{path}"
        );
    }
}

/// A `path =` that leads to no manifest is a finding, not an empty crate.
#[test]
fn cwe_1104_control_a_manifest_that_cannot_be_read_is_reported() {
    let top = "[dependencies]\ngone = { path = \"../gone\" }\n";
    let found = fixture(&[("top", top)]);
    assert_eq!(found.foreign, only("gone", UNREAD));
}
