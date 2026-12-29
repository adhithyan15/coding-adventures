//! CWE-1104: what ships to a customer is repo-owned. The shipped closure of
//! this crate is walked from its manifest, `path =` by `path =`, through every
//! normal and build dependency table, and anything with no path is reported.
//! Dev-dependencies do not ship and are not followed.
//!
//! The walker reads a strict subset of TOML. Whatever is outside it is a
//! finding or a panic, never a guess: a guess that differs from Cargo's walks
//! one directory while Cargo builds another, and the test passes.
//!
//! The subset:
//!
//! * lines that are blank, a comment, a `[table]` or `[[table]]` header, or
//!   `key = value`; a value may run over lines while its brackets are open;
//! * key parts that are bare (`A-Z a-z 0-9 _ -`) or one pair of quotes round
//!   text with no backslash and no quote of the same kind, so
//!   `'cfg(target_os = "linux")'` is read and its `"...\"linux\""` spelling
//!   is not;
//! * no multi-line strings;
//! * a `path` that is one pair of quotes round text with no quote of either
//!   kind and no backslash;
//! * a `target` written as tables, not as one inline value;
//! * a `path` with no `git` or `workspace` beside it. With `workspace = true`
//!   Cargo takes the definition from the workspace root, which may name a
//!   registry, and ignores the `path`. Such a `path` is not followed, and the
//!   dependency is reported;
//! * no `patch` or `replace` table. Either can send a `path`, followed here,
//!   somewhere else, so it is reported.
//!
//! TOML escapes are not decoded anywhere a name or a path is read, which is why
//! a backslash is refused there. Values the walk does not use (descriptions,
//! versions, features) are only scanned for their end.
//!
//! In places the reader is looser than TOML: `trim` takes any Unicode space,
//! and a bare CR, control characters and duplicate keys pass. It relies on
//! Cargo rejecting those manifests, so that the build fails before this test
//! can pass. Outside the model altogether: the workspace root manifest, which
//! is never read; what `.cargo/config.toml` can change (`[patch]`, `paths`,
//! `[source]` replacement); and `path-bases`.
//!
//! A shipped dependency it cannot place on disk is reported. The walker is
//! handed the way to read a manifest, so that its own controls run on
//! manifests held in memory.
//!
//! Directories are `Path`s, never strings cut at `/`. On Windows
//! `CARGO_MANIFEST_DIR` is `D:\a\...\http1-client`, which holds no `/` at all:
//! treated as one `/`-separated part, the first `..` removes the whole of it
//! and the walk goes looking for `http-core` under the current directory.
//! That one directory is also respelled with `/` (`slashed`), so that a
//! control can walk the Windows spelling on any host.
//!
//! Run with `--nocapture`, as `BUILD` does, the controls print panic messages.
//! Those are the refusals they ask for; the `test ... ok` line is the result.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::panic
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

/// The text inside `text`, when all of it is one quoted string: a quote, then
/// no quote of that kind, then the same quote.
///
/// `'"../low"'` gives `"../low"`, which is the directory Cargo would use, not
/// `../low`. Trimming every quote from both ends would lose that difference.
fn unquote(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let inner = text.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inner.contains(quote)).then_some(inner)
}

/// The directory a `path` value names, if it is in the subset.
fn plain(value: &str) -> Option<&str> {
    unquote(value).filter(|inner| !inner.contains(['"', '\'', '\\']))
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

/// `key = value`, cut at the first `=` outside quotes: a key such as
/// `'cfg(target_os = "linux")'` holds one of its own.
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

/// Every `full.dotted.key = value` of a manifest, section names included.
///
/// Panics, rather than leaving lines unread, on what it cannot follow: a
/// string over several lines, a bracket that never closes, a key outside the
/// subset, or a line that is neither a table nor a key.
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
        let joined = std::mem::take(&mut pending);
        // Indentation, and the space before a comment, are not part of a line.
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
            let mut full = section.clone();
            full.extend(key(left));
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
/// name. Cargo takes `build-dependencies` and ignores a `build_dependencies`
/// beside it, so a `path` in one must not stand for the other.
fn shipped(manifest: &str) -> Vec<(String, Option<String>)> {
    let mut found: BTreeMap<(Vec<String>, String), (Option<String>, bool)> = BTreeMap::new();
    for (full, value) in entries(manifest) {
        // `[patch."file:///.."]` can redirect a `path` dependency.
        if let Some(table @ ("patch" | "replace")) = full.first().map(String::as_str) {
            let finding = format!("({table} table)");
            found.entry((Vec::new(), finding)).or_default();
            continue;
        }
        let targeted = full.first().is_some_and(|part| part == "target");
        // `target = { .. }`, and the like, would hide whole tables.
        if targeted && full.len() < 3 && !value.is_empty() {
            found.entry((full, "(inline table)".into())).or_default();
            continue;
        }
        let table = if targeted { 2 } else { 0 };
        let kind = full.get(table).map(|part| part.replace('_', "-"));
        if !matches!(kind.as_deref(), Some("dependencies" | "build-dependencies")) {
            continue;
        }
        let (prefix, rest) = full.split_at(table + 1);
        let Some(name) = rest.first() else {
            // The whole table written as one value cannot be placed.
            if !value.is_empty() {
                found
                    .entry((prefix.to_vec(), "(inline table)".into()))
                    .or_default();
            }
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
                // Either one means the `path` beside it does not say where
                // the dependency comes from.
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

/// A directory the host named, respelled with `/`, which every host's `Path`
/// splits at.
///
/// Cargo writes `CARGO_MANIFEST_DIR` the host's way. On Windows that is
/// `D:\a\repo\http1-client`. A Windows `Path` reads it as it stands, but any
/// other host's `Path` takes it for one long name, so a test of the Windows
/// case there would prove nothing. Windows accepts `/` in such a path, so
/// respelling it loses nothing. The separator is handed in rather than looked
/// up, so that the Windows case is tested on every host.
///
/// Only the host's own directory is respelled. A `path =` from a manifest is
/// not: a backslash there is reported (see `closure`).
fn slashed(directory: &str, separator: char) -> PathBuf {
    PathBuf::from(directory.replace(separator, "/"))
}

/// The directory of this crate, where the walk of the real manifests starts.
fn root() -> PathBuf {
    slashed(env!("CARGO_MANIFEST_DIR"), std::path::MAIN_SEPARATOR)
}

/// `base` followed by the `path =` of a manifest, with `.` and `..` resolved.
/// An absolute `path` replaces `base`, as it does for Cargo. `path` is one
/// `plain` has accepted: `closure` reports the rest.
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
/// So is a `path =` outside the subset, which is not followed. A backslash is
/// the sharpest case:
///
/// | written       | Cargo on Unix reads          | Cargo on Windows reads |
/// |---------------|------------------------------|------------------------|
/// | `'..\low'`    | a directory named `..\low`   | `../low`               |
/// | `"..\\low"`   | the same (`\\` is one `\`)    | `../low`               |
/// | `".\u002e/x"` | `../x` (`\u002e` is a `.`)    | `../x`                 |
///
/// `/` means the same everywhere.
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
            let finding = match path {
                Some(value) if value.contains('\\') => {
                    format!("(path with a backslash: {name})")
                }
                Some(value) => match plain(&value) {
                    Some(path) => {
                        next.push(join(&directory, path));
                        continue;
                    }
                    None => format!("(path with a quote: {name})"),
                },
                None => name,
            };
            foreign.push((directory.clone(), finding));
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
    let found = closure(&root(), &|file| std::fs::read_to_string(file));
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

/// A Windows directory keeps its parents when a manifest climbs out of it.
#[test]
fn cwe_1104_control_a_windows_directory_is_climbed_one_part_at_a_time() {
    let windows = r"D:\a\repo\top";
    assert_eq!(
        join(&slashed(windows, '\\'), "../low"),
        Path::new("D:/a/repo/low")
    );
    // Control: unrespelled, a host that splits at `/` only loses the whole
    // directory to the one `..`. A Windows `Path` splits at `\` as well, so
    // there is nothing to lose there and this half is not asked of it.
    if !cfg!(windows) {
        assert_eq!(join(Path::new(windows), "../low"), Path::new("low"));
    }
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
        "[target.'cfg(target_os = \"linux\")'.dependencies]\nlibc = \"0.2\"",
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
        // Each line of these is in the subset when read on its own, so only
        // the refusal of multi-line strings stops the walk.
        "[package]\nd = \"\"\"\n[dev-dependencies]\nx = 1\"\"\"\n",
        "[package]\nd = '''\n[dev-dependencies]\nx = 1'''\n",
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
    let root = root();
    let lf = closure(&root, &|file| std::fs::read_to_string(file));
    let cr = closure(&root, &|file| {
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

/// `top` depends on a crate at `../low` as `manifest` says, and both `low` and
/// `leaf` are there to be found by a reading that is wrong.
fn walk_top(manifest: &str) -> Closure {
    let leaf = "[dependencies]\nlibc = \"0.2\"\n";
    fixture(&[("top", manifest), ("low", leaf), ("leaf", leaf)])
}

/// Whether the walk of `manifest` stops at a panic.
fn refused(manifest: &str) -> bool {
    std::panic::catch_unwind(|| walk_top(manifest)).is_err()
}

/// `'"../low"'` is a directory whose name has quotes in it. A `path` that is
/// not one plain quoted string is reported in every shipped table.
#[test]
fn cwe_1104_control_a_path_with_a_quote_is_reported() {
    for path in [r#"'"../low"'"#, r#""../low'""#, r#""'../low""#] {
        for form in [
            format!("[dependencies]\nlow = {{ path = {path} }}\n"),
            format!("[dependencies.low]\npath = {path}\n"),
        ] {
            let found = walk_top(&form);
            assert_eq!(
                found.foreign,
                only("top", "(path with a quote: low)"),
                "{form}"
            );
            assert_eq!(names(&found.seen), ["top"], "{form}");
        }
    }
}

/// The `target` and build tables are held to the same rule.
#[test]
fn cwe_1104_control_target_and_build_paths_are_checked() {
    for table in [
        "target.'cfg(unix)'.dependencies",
        "target.'cfg(unix)'.build-dependencies",
        "build-dependencies",
    ] {
        let top = format!("[{table}]\nlow = {{ path = '\"../low\"' }}\n");
        let found = walk_top(&top);
        assert_eq!(
            found.foreign,
            only("top", "(path with a quote: low)"),
            "{top}"
        );
    }
}

/// `"d\u0065pendencies"` is `dependencies` to Cargo. A key with a backslash is
/// refused, the escaped-quote spelling of a `cfg` included.
#[test]
fn cwe_1104_control_an_escaped_key_is_refused() {
    for header in [
        r#"["d\u0065pendencies"]"#,
        r#"[target.'cfg(unix)'."\u0064ependencies"]"#,
        r#"[target."cfg(target_os = \"linux\")".dependencies]"#,
    ] {
        assert!(refused(&format!("{header}\nlibc = \"0.2\"\n")), "{header}");
    }
}

/// A key may hold `=` between its quotes.
#[test]
fn cwe_1104_control_an_equals_sign_in_a_key_hides_nothing() {
    for top in [
        "target.'cfg(target_os = \"linux\")'.dependencies.libc = \"0.2\"\n",
        "[target]\n'cfg(target_os = \"linux\")'.dependencies.libc = \"0.2\"\n",
    ] {
        assert_eq!(walk_top(top).foreign, only("top", "libc"), "{top}");
    }
}

/// Space before a header, or between it and a comment, does not hide it.
#[test]
fn cwe_1104_control_spaces_round_a_header_hide_nothing() {
    for header in [
        "[dependencies] # shipped",
        "[dependencies]  ",
        "  [dependencies]",
        "\t[ dependencies ]",
    ] {
        let top = format!("[features]\n{header}\nlibc = \"0.2\"\n");
        assert_eq!(walk_top(&top).foreign, only("top", "libc"), "{header}");
    }
}

/// `target` written as a value would hide the tables inside it.
#[test]
fn cwe_1104_control_an_inline_target_is_reported() {
    for top in [
        "target = { 'cfg(unix)' = { dependencies = { libc = \"0.2\" } } }\n",
        "[target]\n'cfg(unix)' = { dependencies = { libc = \"0.2\" } }\n",
    ] {
        assert_eq!(
            walk_top(top).foreign,
            only("top", "(inline table)"),
            "{top}"
        );
    }
}

/// `"'path'"` is a key with quotes in its name, not `path`.
#[test]
fn cwe_1104_control_a_quoted_key_keeps_its_inner_quotes() {
    let top = "[dependencies]\nlow = { version = \"1\", \"'path'\" = \"../low\" }\n";
    assert_eq!(walk_top(top).foreign, only("top", "low"));
}

/// A `path` under `build_dependencies` does not answer for the registry
/// dependency of the same name under `build-dependencies`.
#[test]
fn cwe_1104_control_one_table_does_not_answer_for_another() {
    let top = "[build-dependencies]\nlow = \"1\"\n\
               [build_dependencies]\nlow = { path = \"../low\" }\n";
    assert!(walk_top(top).foreign.contains(&(at("top"), "low".into())));
}

/// A line or a bare key the subset has no reading for stops the walk. A byte
/// order mark is one way to get either.
#[test]
fn cwe_1104_control_an_unreadable_line_or_key_is_refused() {
    assert!(refused("\u{feff}[dependencies]\nlibc = \"0.2\"\n"));
    assert!(refused("\u{feff}dependencies.libc = \"0.2\"\n"));
}

/// `workspace = true` sends Cargo to the root's `[workspace.dependencies]`, and
/// a `path` beside it is ignored. Following it would walk a decoy.
#[test]
fn cwe_1104_control_a_path_beside_workspace_is_not_followed() {
    for top in [
        "[dependencies]\nlow = { workspace = true, path = \"../low\" }\n",
        "[dependencies]\nlow.workspace = true\nlow.path = \"../low\"\n",
        "[dependencies.low]\nworkspace = true\npath = \"../low\"\n",
        "[target.'cfg(unix)'.build-dependencies]\n\
         low = { path = \"../low\", workspace = true }\n",
        "[dependencies]\nlow = { \"workspace\" = true, path = \"../low\" }\n",
    ] {
        let found = walk_top(top);
        assert_eq!(found.foreign, only("top", "low"), "{top}");
        assert_eq!(names(&found.seen), ["top"], "{top}");
    }
}

/// A `patch` or `replace` table can swap the directory the walk follows for
/// one it never looks at. Here Cargo, with `top` as its own workspace root,
/// builds `real` where the dependency table says `decoy`.
#[test]
fn cwe_1104_control_a_patch_or_replace_table_is_reported() {
    const TOP: &str = "[package]\nname = \"top\"\n\n\
                       [dependencies]\nlow = { path = \"../decoy\" }\n";
    const PATCH: &str = "(patch table)";
    for (table, finding) in [
        (
            "[patch.\"file:///w/decoy\"]\nlow = { path = \"../real\" }\n",
            PATCH,
        ),
        ("[patch.crates-io.low]\npath = \"../real\"\n", PATCH),
        (
            "[replace]\n\"low:0.1.0\" = { path = \"../real\" }\n",
            "(replace table)",
        ),
        (
            "[replace.\"low:0.1.0\"]\npath = \"../real\"\n",
            "(replace table)",
        ),
    ] {
        let top = format!("{TOP}{table}");
        let found = fixture(&[("top", &top), ("decoy", "")]);
        assert_eq!(found.foreign, only("top", finding), "{table}");
    }
    // Dotted and inline spellings stand before the first table.
    for (first, finding) in [
        (
            "patch.\"file:///w/decoy\".low = { path = \"../real\" }\n",
            PATCH,
        ),
        (
            "patch = { crates-io = { low = { path = \"../real\" } } }\n",
            PATCH,
        ),
        (
            "replace.\"low:0.1.0\".path = \"../real\"\n",
            "(replace table)",
        ),
    ] {
        let top = format!("{first}{TOP}");
        let found = fixture(&[("top", &top), ("decoy", "")]);
        assert_eq!(found.foreign, only("top", finding), "{first}");
    }
}
