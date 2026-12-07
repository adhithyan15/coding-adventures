//! Bounded structural parser for the `warrant-src-v1` source-tree frame.
//!
//! This parser validates exact frame structure and returns borrowed file
//! records. It does not read a filesystem tree, select a crate root, or apply
//! any frontend policy.

use std::collections::BTreeSet;

const FRAME_MAGIC: &[u8] = b"warrant-src-v1\0";
const MAX_FRAME_FILES: usize = 4096;
const MAX_SOURCE_FILE_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_TREE_BYTES: usize = 64 * 1024 * 1024;
const MAX_FRAME_BYTES: usize = 128 * 1024 * 1024;
const MAX_FRAME_PATH_BYTES: usize = 16 * 1024;
const MAX_SOURCE_DEPTH: usize = 32;

/// One borrowed file record from a validated `warrant-src-v1` snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceSnapshotFile<'a> {
    pub path: &'a str,
    pub contents: &'a [u8],
}

/// Structurally validated source files borrowed from the exact frame bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceTreeSnapshot<'a> {
    pub files: Vec<SourceSnapshotFile<'a>>,
}

fn u64_at(bytes: &[u8], pos: &mut usize) -> Result<u64, String> {
    let end = pos.checked_add(8).ok_or("source frame offset overflow")?;
    let raw = bytes
        .get(*pos..end)
        .ok_or("truncated source frame length")?;
    *pos = end;
    Ok(u64::from_le_bytes(
        raw.try_into().expect("eight-byte slice"),
    ))
}

/// Parse the bounded, portable structural subset of a `warrant-src-v1` frame.
///
/// A zero-file frame is structurally valid; callers may impose semantic rules
/// such as requiring a crate-root `lib.rs` separately. Paths use the new host
/// API's portable profile: normalized UTF-8, `/` separators, and no absolute,
/// drive-relative, backslash, empty, dot or parent components.
pub fn parse_warrant_source_frame(frame: &[u8]) -> Result<SourceTreeSnapshot<'_>, String> {
    if frame.len() > MAX_FRAME_BYTES {
        return Err("source frame exceeds supported byte limit".into());
    }
    if !frame.starts_with(FRAME_MAGIC) {
        return Err("source frame has an unsupported header".into());
    }
    let mut pos = FRAME_MAGIC.len();
    let count = usize::try_from(u64_at(frame, &mut pos)?)
        .map_err(|_| "source frame file count is too large")?;
    if count > MAX_FRAME_FILES {
        return Err("source frame file count is outside supported limits".into());
    }
    let mut previous: Option<&[u8]> = None;
    let mut total_content = 0usize;
    let mut total_paths = 0usize;
    let mut tree_entries = 0usize;
    let mut directory_prefixes: BTreeSet<&str> = BTreeSet::new();
    let mut file_paths: BTreeSet<&str> = BTreeSet::new();
    let mut files = Vec::with_capacity(count);
    for _ in 0..count {
        let path_len = usize::try_from(u64_at(frame, &mut pos)?)
            .map_err(|_| "source frame path length is too large")?;
        if path_len == 0 || path_len > MAX_FRAME_PATH_BYTES {
            return Err("source frame path length is outside supported limits".into());
        }
        total_paths = total_paths
            .checked_add(path_len)
            .ok_or("source frame path size overflow")?;
        if total_paths > MAX_SOURCE_TREE_BYTES {
            return Err("source frame exceeds aggregate path limit".into());
        }
        let path_end = pos
            .checked_add(path_len)
            .ok_or("source frame offset overflow")?;
        let path = frame
            .get(pos..path_end)
            .ok_or("truncated source frame path")?;
        pos = path_end;
        let path_text = std::str::from_utf8(path).map_err(|_| "source frame path is not UTF-8")?;
        let component_count = path_text.split('/').count();
        if path_text.starts_with('/')
            || path_text.contains('\\')
            || path_text.contains(':')
            || path_text.contains('\0')
            || path_text
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
            || component_count.saturating_sub(1) > MAX_SOURCE_DEPTH
            || !path_text.ends_with(".rs")
        {
            return Err("source frame contains a nonportable Rust source path".into());
        }
        if directory_prefixes.contains(path_text) {
            return Err("source frame path is both a file and directory".into());
        }
        for (separator, _) in path_text.match_indices('/') {
            let prefix = &path_text[..separator];
            if file_paths.contains(prefix) {
                return Err("source frame path descends from a file".into());
            }
            if directory_prefixes.insert(prefix) {
                tree_entries += 1;
            }
        }
        tree_entries += 1;
        if tree_entries > 8192 {
            return Err("source frame exceeds the source-tree entry limit".into());
        }
        if previous.is_some_and(|old| old >= path) {
            return Err("source frame paths are not strictly sorted and unique".into());
        }
        previous = Some(path);
        file_paths.insert(path_text);
        let content_len = usize::try_from(u64_at(frame, &mut pos)?)
            .map_err(|_| "source frame content length is too large")?;
        if content_len > MAX_SOURCE_FILE_BYTES {
            return Err("source frame contains an oversized Rust file".into());
        }
        total_content = total_content
            .checked_add(content_len)
            .ok_or("source frame content size overflow")?;
        if total_content > MAX_SOURCE_TREE_BYTES {
            return Err("source frame exceeds aggregate content limit".into());
        }
        let content_end = pos
            .checked_add(content_len)
            .ok_or("source frame offset overflow")?;
        let contents = frame
            .get(pos..content_end)
            .ok_or("truncated source frame content")?;
        pos = content_end;
        files.push(SourceSnapshotFile {
            path: path_text,
            contents,
        });
    }
    if pos != frame.len() {
        return Err("source frame has trailing bytes".into());
    }
    Ok(SourceTreeSnapshot { files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_adventures_test_bootstrap::manifest::frame_sources;

    #[test]
    fn accepts_empty_frame_and_borrows_source_records() {
        let empty = frame_sources(&[]);
        assert!(parse_warrant_source_frame(&empty).unwrap().files.is_empty());

        let bytes = frame_sources(&[("nested/state.rs".into(), b"pub struct S;".to_vec())]);
        let parsed = parse_warrant_source_frame(&bytes).unwrap();
        assert_eq!(parsed.files.len(), 1);
        assert_eq!(parsed.files[0].path, "nested/state.rs");
        assert_eq!(parsed.files[0].contents, b"pub struct S;");
    }

    #[test]
    fn rejects_nonportable_paths() {
        for path in ["C:/drive.rs", "dir\\name.rs", "../escape.rs", "a//b.rs"] {
            let bytes = frame_sources(&[(path.into(), b"".to_vec())]);
            assert!(
                parse_warrant_source_frame(&bytes).is_err(),
                "accepted {path:?}"
            );
        }
    }

    #[test]
    fn enforces_implied_entry_limit_and_file_directory_consistency() {
        let mut files: Vec<(String, Vec<u8>)> = (0..4096)
            .map(|index| (format!("d{index:04}/f.rs"), Vec::new()))
            .collect();
        files[0].0 = "d0000/nested/f.rs".into();
        let too_many_entries = frame_sources(&files);
        assert!(parse_warrant_source_frame(&too_many_entries)
            .unwrap_err()
            .contains("entry limit"));

        let collision = frame_sources(&[
            ("a.rs".into(), Vec::new()),
            ("a.rs/b.rs".into(), Vec::new()),
        ]);
        let collision_error = parse_warrant_source_frame(&collision).unwrap_err();
        assert!(
            collision_error.contains("both a file and directory")
                || collision_error.contains("descends from a file")
        );
    }
}
