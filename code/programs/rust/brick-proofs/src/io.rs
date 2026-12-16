//! # The only file access of the program
//!
//! Everything the kit reads from disk is **untrusted text**: a receipt, a lock, a contract, a
//! manifest, a source file.  This module is the one place that opens files, so the rules sit in
//! one place:
//!
//! * a path is 1 to 4096 bytes and has no NUL (a path the user types has no `..` either);
//! * a file is read only if it is a **regular file, not a symlink** (checked on the name and again
//!   on the opened handle), and at most [`MAX_FILE`] bytes (one byte more is read, so an oversized
//!   file is refused without reading the rest);
//! * a directory listing refuses any entry that is not a regular file (see `list_files`);
//! * a file is written into a fresh `create_new` temporary beside the target and renamed over
//!   it, so a link planted at the target is replaced, never written through.
//!
//! Every failure is a `String` (a clean refusal), never a panic.

use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// The largest file the program reads: 4 MiB (the brick receipt cap of `hw-proof`).
pub const MAX_FILE: u64 = 4 << 20;

/// How many temporary names [`write_file`] tries before giving up.
pub const TEMP_ATTEMPTS: u32 = 8;

/// A path as it appears in a message: lossy, escaped, at most 160 characters.
pub fn show(p: &Path) -> String {
    let t: String = p.to_string_lossy().chars().take(160).collect();
    format!("{}", t.escape_debug())
}

/// A path the program builds or opens: non-empty, at most 4096 bytes, no NUL.  (The program's own
/// layout uses `..` to reach the packages directory, so this does not forbid it.)
pub fn validate_path(p: &Path) -> Result<(), String> {
    let s = p.as_os_str();
    if s.is_empty() || s.len() > 4096 {
        return Err("a path is 1 to 4096 bytes".to_string());
    }
    if p.to_string_lossy().contains('\0') {
        return Err("a path must not contain a NUL".to_string());
    }
    Ok(())
}

/// A path **the user typed** (a lock, a merge-base table): [`validate_path`] and, in addition, no
/// `..` component, so a command line cannot walk out of where it was started.
pub fn validate_user_path(p: &Path) -> Result<(), String> {
    validate_path(p)?;
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("a path must not contain ..".to_string());
    }
    Ok(())
}

/// Read a regular file (not a symlink) of at most [`MAX_FILE`] bytes.
///
/// **A known limit:** only the *final* component of `p` is checked for being a symlink.  A
/// directory on the way (`packages/rust/brick-models` itself) may be a link, and it is followed.
/// Refusing that needs `O_NOFOLLOW` on every component (`openat2` with `RESOLVE_NO_SYMLINKS`), which
/// `std` does not offer and which would need a new dependency (`libc`) to reach.  The files read
/// here are the repository's own checkout, so a planted directory link is the same threat as a
/// planted source file: the review of the change is the control, not this reader.
pub fn read_file(p: &Path) -> Result<Vec<u8>, String> {
    validate_path(p)?;
    let not_regular = || {
        format!(
            "{} must be a regular file, not a symlink or a directory",
            show(p)
        )
    };
    let meta =
        fs::symlink_metadata(p).map_err(|e| format!("cannot stat {}: {}", show(p), e.kind()))?;
    if !meta.is_file() {
        return Err(not_regular());
    }
    let file = fs::File::open(p).map_err(|e| format!("cannot open {}: {}", show(p), e.kind()))?;
    // The handle, not the name: whatever was opened must be a regular file.
    file.metadata()
        .is_ok_and(|m| m.is_file())
        .then_some(())
        .ok_or_else(not_regular)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read {}: {}", show(p), e.kind()))?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(format!("{} is larger than {MAX_FILE} bytes", show(p)));
    }
    Ok(bytes)
}

/// Read a regular file as UTF-8 text.
pub fn read_text(p: &Path) -> Result<String, String> {
    String::from_utf8(read_file(p)?).map_err(|_| format!("{} is not UTF-8", show(p)))
}

/// Whether `p` exists at all (a dangling symlink counts: it is something, and is then refused by
/// [`read_file`] rather than treated as absent).
pub fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// The `attempt`-th temporary name beside `p`.
fn temp_name(p: &Path, attempt: u32) -> PathBuf {
    p.with_extension(format!("tmp-{}-{attempt}", std::process::id()))
}

/// Write `text` to `p`: a fresh temporary beside it, then renamed over the target.
pub fn write_file(p: &Path, text: &str) -> Result<(), String> {
    validate_path(p)?;
    if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create the directory of {}: {}", show(p), e.kind()))?;
    }
    let mut staged = None;
    for attempt in 0..TEMP_ATTEMPTS {
        let tmp = temp_name(p, attempt);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => {
                staged = Some((tmp, file));
                break;
            }
            // Not ours to remove: try the next name.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(format!(
                    "cannot create the temporary file {}: {}",
                    show(&tmp),
                    e.kind()
                ))
            }
        }
    }
    let Some((tmp, mut file)) = staged else {
        return Err(format!(
            "cannot create a temporary file beside {}: {TEMP_ATTEMPTS} names are taken",
            show(p)
        ));
    };
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    written.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("cannot write {}: {}", show(&tmp), e.kind())
    })?;
    fs::rename(&tmp, p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!(
            "cannot move {} into place as {}: {}",
            show(&tmp),
            show(p),
            e.kind()
        )
    })
}

/// The names of the regular files directly inside `dir`, sorted.  A directory, a symlink or any
/// other kind of entry is **refused** (a stray entry in a directory the program treats as a flat
/// list of files is a finding, not something to skip), and so is a name that is not UTF-8.  At
/// most 4096 entries are read.
pub fn list_files(dir: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (name, meta) in entries(dir)? {
        if !meta.is_file() {
            return Err(format!(
                "{} holds {name:?}, which is not a regular file",
                show(dir)
            ));
        }
        out.push(name);
    }
    Ok(out)
}

/// The names of the entries directly inside `dir` that are **not** regular files (directories and
/// links), sorted: the crate directories of a packages root.  A name that is not UTF-8 is refused.
pub fn list_dirs(dir: &Path) -> Result<Vec<String>, String> {
    Ok(entries(dir)?
        .into_iter()
        .filter(|(_, meta)| !meta.is_file())
        .map(|(name, _)| name)
        .collect())
}

/// What a directory entry is, as the file system says it **without following links**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A regular file.
    File,
    /// A real directory (not a link to one).
    Dir,
    /// A symbolic link, device, socket or anything else.
    Other,
}

/// Every entry of `dir`, `(name, kind)`, sorted; a symbolic link is [`Kind::Other`], whatever it
/// points to.  For a layout check that must say what each entry is.
pub fn list_all(dir: &Path) -> Result<Vec<(String, Kind)>, String> {
    Ok(entries(dir)?
        .into_iter()
        .map(|(name, meta)| {
            let kind = if meta.is_file() {
                Kind::File
            } else if meta.is_dir() {
                Kind::Dir
            } else {
                Kind::Other
            };
            (name, kind)
        })
        .collect())
}

/// Every entry of `dir` with its (not link-following) metadata, sorted by name.
fn entries(dir: &Path) -> Result<Vec<(String, fs::Metadata)>, String> {
    validate_path(dir)?;
    let rd = fs::read_dir(dir).map_err(|e| format!("cannot list {}: {}", show(dir), e.kind()))?;
    let mut out = Vec::new();
    for (i, entry) in rd.enumerate() {
        if i >= 4096 {
            return Err(format!("{} holds more than 4096 entries", show(dir)));
        }
        let entry = entry.map_err(|e| format!("cannot list {}: {}", show(dir), e.kind()))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("{} holds a name that is not UTF-8", show(dir)))?;
        let meta = fs::symlink_metadata(entry.path())
            .map_err(|e| format!("cannot stat in {}: {}", show(dir), e.kind()))?;
        out.push((name, meta));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}
