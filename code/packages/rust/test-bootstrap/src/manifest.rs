//! # Evidence manifests (VER04h §8)
//!
//! An assurance report may only quote numbers that a run wrote down. This
//! module is the writing half: a tiny, dependency-free JSON value type and a
//! writer, shared by every harness that produces a manifest (the Warrant
//! generated test target, the proof driver, the microbenchmark target).
//!
//! Properties that matter for evidence:
//!
//! * **Deterministic bytes.** Object keys are sorted (`BTreeMap`), numbers are
//!   unsigned integers, there are no timestamps. Running the same suite twice
//!   writes the same file, so a checked-in manifest can be regenerated and
//!   diffed, and a hand edit shows up as drift.
//! * **No floating point.** Counts and seeds are integers; a seed that does not
//!   fit in a JSON-safe integer is written as a decimal *string* by the caller.
//! * **Safe strings.** Every control character is escaped, so a message can
//!   never break the document structure.

use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};

/// A JSON value restricted to what manifests need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(u64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    /// Build an object from `(key, value)` pairs.
    pub fn obj<const N: usize>(pairs: [(&str, Json); N]) -> Json {
        Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    /// A string value.
    pub fn str(text: impl Into<String>) -> Json {
        Json::Str(text.into())
    }

    /// Render with two-space indentation and a trailing newline.
    pub fn render(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out.push('\n');
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => out.push_str(&n.to_string()),
            Json::Str(s) => quote(s, out),
            Json::Arr(items) if items.is_empty() => out.push_str("[]"),
            Json::Arr(items) => {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    indent(out, depth + 1);
                    item.write(out, depth + 1);
                    if i + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                indent(out, depth);
                out.push(']');
            }
            Json::Obj(map) if map.is_empty() => out.push_str("{}"),
            Json::Obj(map) => {
                out.push_str("{\n");
                for (i, (key, value)) in map.iter().enumerate() {
                    indent(out, depth + 1);
                    quote(key, out);
                    out.push_str(": ");
                    value.write(out, depth + 1);
                    if i + 1 < map.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                indent(out, depth);
                out.push('}');
            }
        }
    }
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The path named by environment variable `var`, if set and non-empty.
///
/// Harnesses write a manifest only when asked to, so an ordinary
/// `cargo test` never modifies tracked files.
pub fn output_path(var: &str) -> Option<PathBuf> {
    match std::env::var_os(var) {
        Some(value) if !value.is_empty() => Some(PathBuf::from(value)),
        _ => None,
    }
}

/// Whether metadata names a filesystem link. Windows junctions and other reparse points are
/// links for path safety even when the Rust standard library classifies them as directories.
fn is_link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.file_type().is_symlink()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn unsafe_path(path: &Path, detail: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("refusing {path:?}: {detail}"),
    )
}

/// Check each existing parent component without resolving the path through the filesystem.
/// When `create_missing` is true, create absent directories one at a time after checking the
/// ancestors already reached. `None` means some parent is absent in read/remove mode.
fn checked_parent(path: &Path, create_missing: bool) -> io::Result<Option<PathBuf>> {
    if path.file_name().is_none() {
        return Err(unsafe_path(path, "path has no final entry"));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    // On Windows, a Prefix is path syntax (for example `C:` or
    // `\\server\share`), not a directory that can be inspected by itself.
    // In particular, `canonicalize` returns `\\?\C:\...`; asking Windows
    // for metadata on the incomplete `\\?\C:` prefix fails with
    // ERROR_INVALID_FUNCTION. Reject drive-relative paths before inspecting
    // any prefix, then stream complete probes through one mutable PathBuf.
    // Relative paths have no Prefix and remain relative to the caller's
    // current directory, as before.
    let mut absent = false;
    walk_parent_paths(parent, |current| {
        match std::fs::symlink_metadata(current) {
            Ok(metadata) => {
                if is_link_or_reparse(&metadata) {
                    return Err(unsafe_path(current, "parent is a symlink or reparse point"));
                }
                if !metadata.is_dir() {
                    return Err(unsafe_path(current, "parent is not a directory"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && !create_missing => {
                absent = true;
                return Ok(false);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                match std::fs::create_dir(current) {
                    Ok(()) => {}
                    Err(create_error) if create_error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(create_error) => return Err(create_error),
                }
                let metadata = std::fs::symlink_metadata(current)?;
                if is_link_or_reparse(&metadata) {
                    return Err(unsafe_path(
                        current,
                        "created parent is a symlink or reparse point",
                    ));
                }
                if !metadata.is_dir() {
                    return Err(unsafe_path(current, "created parent is not a directory"));
                }
            }
            Err(e) => return Err(e),
        }
        Ok(true)
    })?;
    if absent {
        return Ok(None);
    }
    Ok(Some(parent.to_path_buf()))
}

/// Visit each complete path `checked_parent` may inspect, omitting Windows path
/// prefixes until they are combined with a root directory. The visitor sees a
/// borrowed prefix while one mutable `PathBuf` is reused, so path length cannot
/// multiply into a retained vector of cloned prefixes. Returning `false` stops
/// immediately (used when an absent parent makes further inspection irrelevant).
/// Tests can collect the short canned paths to verify drive and UNC handling
/// without touching a network share.
fn walk_parent_paths(
    parent: &Path,
    mut visit: impl FnMut(&Path) -> io::Result<bool>,
) -> io::Result<()> {
    let has_prefix = parent
        .components()
        .any(|component| matches!(component, Component::Prefix(_)));
    let has_root = parent
        .components()
        .any(|component| matches!(component, Component::RootDir));
    if cfg!(windows) && has_prefix && !has_root {
        return Err(unsafe_path(
            parent,
            "drive-relative parent paths are refused",
        ));
    }

    let mut current = PathBuf::new();
    for component in parent.components() {
        current.push(component.as_os_str());
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        if current.as_os_str().is_empty() {
            continue;
        }
        if !visit(&current)? {
            break;
        }
    }
    Ok(())
}

/// Validate a path for a consumer that will read a regular manifest. Returns `false` when a
/// parent or the final entry is absent. This rejects links already present at inspection time;
/// it is not a descriptor-relative defense against a concurrent directory swap.
pub fn validate_regular_file(path: &Path) -> io::Result<bool> {
    if checked_parent(path, false)?.is_none() {
        return Ok(false);
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if is_link_or_reparse(&metadata) => Err(unsafe_path(
            path,
            "final entry is a symlink or reparse point",
        )),
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(unsafe_path(path, "final entry is not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Remove an existing regular manifest after checking every parent component. Missing parents
/// or a missing final entry are success; this operation never creates directories.
pub fn remove_if_present(path: &Path) -> io::Result<()> {
    if checked_parent(path, false)?.is_none() || !validate_regular_file(path)? {
        return Ok(());
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Write `doc` to `path`, creating missing parent directories one at a time.
///
/// Before writing, every existing parent component is inspected without
/// following links. Symlinked or reparse-point parents and non-directory
/// parents are refused. The final entry must be absent or a regular file;
/// final symlinks, reparse points, directories, and other special entries are
/// refused. These checks protect against links planted before the operation,
/// but do not prevent another process from swapping a checked directory
/// concurrently.
///
/// The bytes go to a fresh temp file in the **same directory**, opened with
/// `create_new` (never follows or truncates a pre-existing entry), and the
/// temp file is then `rename`d over the target, so a reader never sees a
/// half-written manifest and the target's inode is replaced, not written
/// through.
pub fn write(path: &Path, doc: &Json) -> io::Result<()> {
    use std::io::Write as _;

    let parent =
        checked_parent(path, true)?.ok_or_else(|| unsafe_path(path, "parent is absent"))?;
    let _ = validate_regular_file(path)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?
        .to_string_lossy()
        .into_owned();
    let bytes = doc.render();
    for attempt in 0..16u32 {
        let tmp = parent.join(format!(".{name}.{}.{attempt}.tmp", std::process::id()));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = file
            .write_all(bytes.as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| {
                drop(file);
                std::fs::rename(&tmp, path)
            });
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        return result;
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temporary manifest file",
    ))
}

// ---------------------------------------------------------------------------
// Source binding (audit N2)
// ---------------------------------------------------------------------------

/// Largest single source file the binding will read.
pub const MAX_SOURCE_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Deepest `src` nesting the binding will walk.
const MAX_SOURCE_DEPTH: usize = 32;
const MAX_SOURCE_TREE_FILES: usize = 4096;
const MAX_SOURCE_TREE_ENTRIES: usize = 8192;
const MAX_SOURCE_TREE_BYTES: u64 = 64 * 1024 * 1024;

/// Read every `*.rs` file under `src_dir` as `(relative path, bytes)`, sorted
/// by path. Paths are relative to `src_dir`, use `/` as separator, and are
/// valid UTF-8. A symlink anywhere in the tree, an unreadable entry, a
/// non-UTF-8 name, an oversized file or an excessively deep tree is an error:
/// the binding must cover exactly what the compiler would read, so anything
/// it cannot account for fails closed.
pub fn read_source_tree(src_dir: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    use std::io::Read as _;

    fn bad(msg: String) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, msg)
    }
    let root = std::fs::symlink_metadata(src_dir)?;
    if is_link_or_reparse(&root) || !root.is_dir() {
        return Err(bad(format!(
            "{} is not a regular non-symlink source directory",
            src_dir.display()
        )));
    }
    fn walk(
        dir: &Path,
        rel: &str,
        depth: usize,
        out: &mut Vec<(String, Vec<u8>)>,
        entries_seen: &mut usize,
        total_bytes: &mut u64,
    ) -> io::Result<()> {
        if depth > MAX_SOURCE_DEPTH {
            return Err(bad(format!("{} is nested too deeply", dir.display())));
        }
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            *entries_seen += 1;
            if *entries_seen > MAX_SOURCE_TREE_ENTRIES {
                return Err(bad("source tree exceeds the entry-count limit".into()));
            }
            entries.push(entry?);
        }
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| bad(format!("non-UTF-8 file name under {}", dir.display())))?;
            let path = entry.path();
            let rel_name = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let metadata = std::fs::symlink_metadata(&path)?;
            let ty = metadata.file_type();
            if is_link_or_reparse(&metadata) {
                return Err(bad(format!("{} is a symlink", path.display())));
            } else if ty.is_dir() {
                walk(&path, &rel_name, depth + 1, out, entries_seen, total_bytes)?;
            } else if ty.is_file() && name.ends_with(".rs") {
                if out.len() >= MAX_SOURCE_TREE_FILES {
                    return Err(bad("source tree exceeds the Rust-file count limit".into()));
                }
                let mut bytes = Vec::new();
                std::fs::File::open(&path)?
                    .take(MAX_SOURCE_FILE_BYTES + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_SOURCE_FILE_BYTES {
                    return Err(bad(format!(
                        "{} is larger than the {MAX_SOURCE_FILE_BYTES}-byte limit",
                        path.display()
                    )));
                }
                *total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                if *total_bytes > MAX_SOURCE_TREE_BYTES {
                    return Err(bad("source tree exceeds the aggregate byte limit".into()));
                }
                out.push((rel_name, bytes));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    let mut entries_seen = 0;
    let mut total_bytes = 0;
    walk(
        src_dir,
        "",
        0,
        &mut out,
        &mut entries_seen,
        &mut total_bytes,
    )?;
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok(out)
}

/// The unambiguous byte framing that `source_sha256` digests (`warrant-src-v1`):
///
/// ```text
/// "warrant-src-v1\0"
/// u64-LE file count
/// for each file, sorted by path bytes:
///     u64-LE path length,    path bytes (relative to src/, `/` separators)
///     u64-LE content length, content bytes
/// ```
///
/// Every field is length-prefixed, so no two different file sets frame to the
/// same bytes (moving bytes between a path and its content, or between two
/// files, changes a length). `files` is re-sorted here so the framing never
/// depends on the caller's order.
pub fn frame_sources(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut out = Vec::new();
    out.extend_from_slice(b"warrant-src-v1\0");
    out.extend_from_slice(&(sorted.len() as u64).to_le_bytes());
    for (path, bytes) in sorted {
        out.extend_from_slice(&(path.len() as u64).to_le_bytes());
        out.extend_from_slice(path.as_bytes());
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

/// [`frame_sources`] of [`read_source_tree`]: the bytes every producer and the
/// checker hash (SHA-256, lowercase hex) to obtain `source_sha256`.
pub fn source_tree_framing(src_dir: &Path) -> io::Result<Vec<u8>> {
    Ok(frame_sources(&read_source_tree(src_dir)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Resolve only the trusted temp root. Test-specific suffixes are added
    // afterwards so link attacks in the fixture remain visible to the checker.
    fn trusted_temp_dir() -> PathBuf {
        std::env::temp_dir()
            .canonicalize()
            .expect("canonical temp directory")
    }

    #[cfg(windows)]
    #[test]
    fn windows_parent_walk_inspects_complete_drive_and_unc_roots() {
        let cases: &[(&str, &[&str])] = &[
            (
                r"C:\repo\evidence",
                &[r"C:\", r"C:\repo", r"C:\repo\evidence"],
            ),
            (
                r"\\?\C:\repo\evidence",
                &[r"\\?\C:\", r"\\?\C:\repo", r"\\?\C:\repo\evidence"],
            ),
            (
                r"\\server\share\repo\evidence",
                &[
                    r"\\server\share\",
                    r"\\server\share\repo",
                    r"\\server\share\repo\evidence",
                ],
            ),
            (
                r"\\?\UNC\server\share\repo\evidence",
                &[
                    r"\\?\UNC\server\share\",
                    r"\\?\UNC\server\share\repo",
                    r"\\?\UNC\server\share\repo\evidence",
                ],
            ),
        ];

        for (path, expected) in cases {
            let mut actual = Vec::new();
            walk_parent_paths(Path::new(path), |probe| {
                actual.push(probe.to_path_buf());
                Ok(true)
            })
            .unwrap();
            let expected: Vec<_> = expected.iter().map(PathBuf::from).collect();
            assert_eq!(actual, expected, "parent path {path:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_drive_relative_parent_is_rejected_before_any_metadata_probe() {
        let mut probes = Vec::new();
        let error = walk_parent_paths(Path::new(r"C:repo\evidence"), |probe| {
            probes.push(probe.to_path_buf());
            Ok(true)
        })
        .unwrap_err();
        assert!(probes.is_empty(), "no incomplete path may be inspected");
        assert!(error.to_string().contains("drive-relative"), "{error}");
    }

    const MKLINK_JUNCTION_COMMAND: &str = concat!(
        "\"mklink /J \"%VOS_JUNCTION_LINK%\" \"%VOS_JUNCTION_TARGET%\"",
        "\""
    );

    #[test]
    fn mklink_command_keeps_the_s_command_envelope_and_target_quotes() {
        let bytes = MKLINK_JUNCTION_COMMAND.as_bytes();
        assert!(bytes.starts_with(b"\""));
        assert!(bytes.ends_with(b"\"\""));
        assert_eq!(
            &bytes[1..bytes.len() - 1],
            b"mklink /J \"%VOS_JUNCTION_LINK%\" \"%VOS_JUNCTION_TARGET%\""
        );
    }

    #[cfg(windows)]
    fn cmd_path(path: &Path) -> Result<PathBuf, &'static str> {
        let text = path.to_str().ok_or("cmd path is not valid UTF-8")?;
        let normalized = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            let bytes = rest.as_bytes();
            if bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'\\'
            {
                rest.to_string()
            } else {
                return Err("unexpected Windows namespace for cmd");
            }
        } else {
            if text.starts_with(r"\\.\") || text.starts_with(r"\??\") {
                return Err("unexpected Windows namespace for cmd");
            }
            text.to_string()
        };
        if normalized.contains('"') || normalized.chars().any(char::is_control) {
            return Err("cmd path contains a quote or control character");
        }
        let bytes = normalized.as_bytes();
        let drive_rooted = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\';
        let unc_rooted = normalized.starts_with(r"\\")
            && !normalized.starts_with(r"\\?\")
            && !normalized.starts_with(r"\\.\");
        if !drive_rooted && !unc_rooted {
            return Err("cmd path is not a drive-rooted or UNC path");
        }
        Ok(PathBuf::from(normalized))
    }

    #[cfg(windows)]
    #[test]
    fn cmd_path_strips_only_recognized_verbatim_drive_and_unc_roots() {
        assert_eq!(
            cmd_path(Path::new(r"\\?\C:\temp\evidence")).unwrap(),
            PathBuf::from(r"C:\temp\evidence")
        );
        assert_eq!(
            cmd_path(Path::new(r"\\?\UNC\server\share\evidence")).unwrap(),
            PathBuf::from(r"\\server\share\evidence")
        );
        assert!(cmd_path(Path::new(r"\\.\PhysicalDrive0")).is_err());
        assert!(cmd_path(Path::new(r"\\?\GLOBALROOT\Device")).is_err());
        assert!(cmd_path(Path::new(r#"C:\bad"quote"#)).is_err());
        assert!(cmd_path(Path::new("C:\\bad\npath")).is_err());
    }

    #[test]
    fn render_is_sorted_escaped_and_deterministic() {
        let doc = Json::obj([
            ("b", Json::Num(2)),
            ("a", Json::str("x\"y\n\u{1}")),
            ("c", Json::Arr(vec![Json::Bool(true), Json::Arr(vec![])])),
            ("d", Json::Obj(BTreeMap::new())),
            ("z", Json::Null),
        ]);
        let text = doc.render();
        assert_eq!(
            text,
            "{\n  \"a\": \"x\\\"y\\n\\u0001\",\n  \"b\": 2,\n  \"c\": [\n    true,\n    []\n  ],\n  \"d\": {},\n  \"z\": null\n}\n"
        );
        assert_eq!(text, doc.render());
    }

    #[test]
    fn output_path_requires_a_non_empty_value() {
        assert_eq!(output_path("TB_MANIFEST_TEST_UNSET_VAR"), None);
        std::env::set_var("TB_MANIFEST_TEST_EMPTY_VAR", "");
        assert_eq!(output_path("TB_MANIFEST_TEST_EMPTY_VAR"), None);
        std::env::set_var("TB_MANIFEST_TEST_SET_VAR", "x/y.json");
        assert_eq!(
            output_path("TB_MANIFEST_TEST_SET_VAR"),
            Some(PathBuf::from("x/y.json"))
        );
    }

    #[test]
    fn write_creates_parent_directories() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested/m.json");
        write(&path, &Json::obj([("k", Json::Num(1))])).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\n  \"k\": 1\n}\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn exhausted_temp_names_return_error_without_replacing_the_old_manifest() {
        // Claim an exclusive directory before writing anything. Never clear a
        // predictable path: another process may already own it.
        let temp_root = trusted_temp_dir();
        let mut owned_dir = None;
        for suffix in 0..128u32 {
            let candidate = temp_root.join(format!(
                "tb-manifest-collisions-{}-{suffix}",
                std::process::id()
            ));
            match std::fs::create_dir(&candidate) {
                Ok(()) => {
                    owned_dir = Some(candidate);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create owned manifest test directory: {error}"),
            }
        }
        let dir = owned_dir.expect("all bounded manifest test directory names were occupied");
        let path = dir.join("collision-target.json");
        let old_bytes = b"previous complete manifest\n";
        std::fs::write(&path, old_bytes).unwrap();
        let process_id = std::process::id();
        let blockers: Vec<_> = (0..16u32)
            .map(|attempt| dir.join(format!(".collision-target.json.{process_id}.{attempt}.tmp")))
            .collect();
        for (attempt, blocker) in blockers.iter().enumerate() {
            std::fs::write(blocker, format!("occupied {attempt}")).unwrap();
        }

        let error = write(&path, &Json::obj([("k", Json::Num(2))])).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), old_bytes);
        for (attempt, blocker) in blockers.iter().enumerate() {
            assert_eq!(
                std::fs::read(blocker).unwrap(),
                format!("occupied {attempt}").as_bytes()
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cleanup_of_a_missing_manifest_never_creates_its_parent() {
        let dir =
            trusted_temp_dir().join(format!("tb-manifest-clear-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        remove_if_present(&dir.join("evidence/test-manifest.json")).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn cleanup_removes_only_a_regular_manifest() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("evidence/test-manifest.json");
        write(&path, &Json::obj([("k", Json::Num(1))])).unwrap();
        assert!(validate_regular_file(&path).unwrap());
        remove_if_present(&path).unwrap();
        assert!(!path.exists());
        remove_if_present(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn path_diagnostics_escape_terminal_control_characters() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-diagnostic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("line\nbreak.json");
        std::fs::create_dir_all(&path).unwrap();
        let error = validate_regular_file(&path).unwrap_err().to_string();
        assert!(error.contains("\\n"), "{error:?}");
        assert!(
            !error.contains('\n'),
            "diagnostic contains a literal newline: {error:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn final_directories_are_not_manifests_and_are_never_removed_or_replaced() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-final-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("evidence/test-manifest.json");
        std::fs::create_dir_all(path.join("marker")).unwrap();
        let marker = path.join("marker/keep.txt");
        std::fs::write(&marker, "precious").unwrap();

        assert!(write(&path, &Json::obj([])).is_err());
        assert!(remove_if_present(&path).is_err());
        assert!(validate_regular_file(&path).is_err());
        assert_eq!(std::fs::read_to_string(marker).unwrap(), "precious");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_replaces_atomically_and_leaves_no_temp_files() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("m.json");
        write(&path, &Json::obj([("k", Json::Num(1))])).unwrap();
        write(&path, &Json::obj([("k", Json::Num(2))])).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\n  \"k\": 2\n}\n"
        );
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            names,
            vec![std::ffi::OsString::from("m.json")],
            "temp file must be renamed away"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_refuses_a_symlink_target_and_never_touches_what_it_points_at() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        std::fs::write(&victim, "precious").unwrap();
        let link = dir.join("m.json");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        let err = write(&link, &Json::obj([("k", Json::Num(1))])).unwrap_err();
        assert!(err.to_string().contains("symlink"), "{err}");
        assert!(remove_if_present(&link).is_err());
        assert!(validate_regular_file(&link).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious");
        // A dangling symlink is refused as well (it would create its target).
        let dangling = dir.join("d.json");
        std::os::unix::fs::symlink(dir.join("nowhere"), &dangling).unwrap();
        assert!(write(&dangling, &Json::obj([])).is_err());
        assert!(!dir.join("nowhere").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn nested_symlink_parents_are_refused_by_write_remove_and_read_validation() {
        let dir =
            trusted_temp_dir().join(format!("tb-manifest-parent-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let outside = dir.join("outside");
        std::fs::create_dir(&outside).unwrap();
        let victim = outside.join("test-manifest.json");
        std::fs::write(&victim, "precious").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("evidence")).unwrap();
        let path = dir.join("evidence/test-manifest.json");

        assert!(write(&path, &Json::obj([("k", Json::Num(2))])).is_err());
        assert!(remove_if_present(&path).is_err());
        assert!(validate_regular_file(&path).is_err());
        assert_eq!(std::fs::read_to_string(victim).unwrap(), "precious");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dangling_parent_links_are_refused_without_creating_their_target() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-dangling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let nowhere = dir.join("nowhere");
        std::os::unix::fs::symlink(&nowhere, dir.join("evidence")).unwrap();
        let path = dir.join("evidence/test-manifest.json");
        assert!(write(&path, &Json::obj([])).is_err());
        assert!(remove_if_present(&path).is_err());
        assert!(validate_regular_file(&path).is_err());
        assert!(!nowhere.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_junction_parent_is_refused_by_write_remove_and_read_validation() {
        use std::process::Command;

        let dir = trusted_temp_dir().join(format!(
            "tb manifest & ! %VOS_JUNCTION_LINK% junction-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let outside = dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("test-manifest.json");
        std::fs::write(&victim, "precious").unwrap();
        let junction = dir.join("evidence");
        use std::os::windows::process::CommandExt as _;
        let link = cmd_path(&junction).unwrap();
        let target = cmd_path(&outside).unwrap();
        let output = Command::new("cmd")
            .args(["/D", "/V:OFF", "/S", "/C"])
            .env("VOS_JUNCTION_LINK", link.as_os_str())
            .env("VOS_JUNCTION_TARGET", target.as_os_str())
            .raw_arg(MKLINK_JUNCTION_COMMAND)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "mklink /J failed for {:?} -> {:?}: status={:?}, stdout={}, stderr={}",
            link,
            target,
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let junction_metadata = std::fs::symlink_metadata(&junction).unwrap();
        assert!(
            is_link_or_reparse(&junction_metadata),
            "mklink did not create a reparse-point parent: {:?}",
            junction_metadata
        );
        let path = junction.join("test-manifest.json");

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "precious");
        assert!(write(&path, &Json::obj([("k", Json::Num(2))])).is_err());
        assert!(remove_if_present(&path).is_err());
        assert!(validate_regular_file(&path).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "precious");
        std::fs::remove_dir(&junction).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_never_reuses_a_preexisting_temp_name() {
        let dir = trusted_temp_dir().join(format!("tb-manifest-tmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Pre-plant the first temp name an attacker could predict.
        let planted = dir.join(format!(".m.json.{}.0.tmp", std::process::id()));
        std::fs::write(&planted, "attacker").unwrap();
        write(&dir.join("m.json"), &Json::obj([("k", Json::Num(1))])).unwrap();
        assert_eq!(std::fs::read_to_string(&planted).unwrap(), "attacker");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn sbox(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tb-src-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        d
    }

    #[test]
    fn framing_is_unambiguous_and_order_independent() {
        let a = vec![
            ("a.rs".to_string(), b"xy".to_vec()),
            ("b.rs".to_string(), b"z".to_vec()),
        ];
        let b = vec![
            ("b.rs".to_string(), b"z".to_vec()),
            ("a.rs".to_string(), b"xy".to_vec()),
        ];
        assert_eq!(frame_sources(&a), frame_sources(&b));
        // Moving a byte across the path/content or file/file boundary changes the framing.
        let c = vec![
            ("a.rs".to_string(), b"x".to_vec()),
            ("yb.rs".to_string(), b"z".to_vec()),
        ];
        assert_ne!(frame_sources(&a), frame_sources(&c));
        let d = vec![
            ("a.rsx".to_string(), b"y".to_vec()),
            ("b.rs".to_string(), b"z".to_vec()),
        ];
        assert_ne!(frame_sources(&a), frame_sources(&d));
    }

    #[test]
    fn source_tree_covers_every_rs_file_and_sees_edits() {
        let d = sbox("tree");
        std::fs::write(d.join("lib.rs"), "a").unwrap();
        std::fs::write(d.join("capabilities.rs"), "b").unwrap();
        std::fs::write(d.join("sub/deep.rs"), "c").unwrap();
        std::fs::write(d.join("notes.txt"), "ignored").unwrap();
        let files = read_source_tree(&d).unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["capabilities.rs", "lib.rs", "sub/deep.rs"]);
        let before = source_tree_framing(&d).unwrap();
        std::fs::write(d.join("capabilities.rs"), "B").unwrap();
        assert_ne!(before, source_tree_framing(&d).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn source_tree_refuses_symlinks() {
        let d = sbox("link");
        std::fs::write(d.join("lib.rs"), "a").unwrap();
        std::os::unix::fs::symlink(d.join("lib.rs"), d.join("alias.rs")).unwrap();
        assert!(read_source_tree(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn source_tree_refuses_symlinked_root() {
        let d = sbox("root-link-target");
        std::fs::write(d.join("lib.rs"), "pub fn run() {}").unwrap();
        let link = d.with_extension("link");
        std::os::unix::fs::symlink(&d, &link).unwrap();
        assert!(read_source_tree(&link).is_err());
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&d);
    }
}
