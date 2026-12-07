//! File access, injected.
//!
//! The pipeline never opens a file: it talks to a [`Store`].  Production uses
//! [`DirStore`], which is the *narrow capability* this program declares: it can
//! touch only files directly inside one directory, whose names pass
//! [`validate_file_name`].  Tests use [`MemStore`].
//!
//! ## Path safety (CWE-22 / CWE-59 / CWE-367)
//!
//! * A file name is `[A-Za-z0-9_.]`, at most 64 characters, not starting with `.`
//!   and not containing `..`: no separators, so a name cannot leave the
//!   directory, and no `..`.
//! * The directory argument may not contain a `..` component.
//! * A write refuses to replace a symlink (it checks with `symlink_metadata`) and
//!   a read refuses one too, so a planted link cannot redirect either direction.
//! * Reads are capped at [`MAX_FILE_BYTES`] (CWE-400).
//!
//! The check-then-write on the symlink is not atomic; a process racing us inside
//! the data directory could still win.  That is why this is documented as
//! `tested`, not proved (CWE-367 row of the README matrix).

use crate::error::GoldenError;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// Largest file `read` will return.
pub const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_NAME: usize = 64;

/// Check a file name against the grammar above.
///
/// ```
/// use ingot4_golden::validate_file_name;
/// assert!(validate_file_name("G1.expect.json").is_ok());
/// assert!(validate_file_name("../G1.hex").is_err());
/// assert!(validate_file_name("a/b").is_err());
/// ```
pub fn validate_file_name(name: &str) -> Result<(), GoldenError> {
    let ok = !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    if ok {
        Ok(())
    } else {
        Err(GoldenError::BadName(name.chars().take(MAX_NAME).collect()))
    }
}

/// Where the pipeline reads and writes files.
pub trait Store {
    /// Read a file; `Ok(None)` if it does not exist.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, GoldenError>;
    /// Create or replace a file.
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), GoldenError>;
}

/// In-memory store for tests.  Applies the same name and size rules as the real one.
#[derive(Debug, Default, Clone)]
pub struct MemStore {
    /// The files, by name.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Store for MemStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, GoldenError> {
        validate_file_name(name)?;
        match self.files.get(name) {
            Some(f) if f.len() > MAX_FILE_BYTES => Err(GoldenError::TooLarge {
                file: name.to_string(),
                len: f.len(),
            }),
            other => Ok(other.cloned()),
        }
    }
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), GoldenError> {
        validate_file_name(name)?;
        self.files.insert(name.to_string(), bytes.to_vec());
        Ok(())
    }
}

/// A directory on disk.
#[derive(Debug, Clone)]
pub struct DirStore {
    root: PathBuf,
}

impl DirStore {
    /// Open `root`.  Refuses a path with a `..` component or that is not a directory.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, GoldenError> {
        let root: PathBuf = root.into();
        if root.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(GoldenError::BadDir(format!(
                "{} contains a `..` component",
                root.display()
            )));
        }
        if !root.is_dir() {
            return Err(GoldenError::BadDir(format!(
                "{} is not a directory",
                root.display()
            )));
        }
        Ok(DirStore { root })
    }

    fn path(&self, name: &str) -> Result<PathBuf, GoldenError> {
        validate_file_name(name)?;
        Ok(self.root.join(name))
    }
}

fn io_error(name: &str, e: std::io::Error) -> GoldenError {
    GoldenError::Io {
        file: name.to_string(),
        message: e.to_string(),
    }
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

impl Store for DirStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, GoldenError> {
        let path = self.path(name)?;
        if is_symlink(&path) {
            return Err(GoldenError::BadName(format!("{name} is a symlink")));
        }
        match std::fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(name, e)),
            Ok(m) if m.len() > MAX_FILE_BYTES as u64 => {
                return Err(GoldenError::TooLarge {
                    file: name.to_string(),
                    len: usize::try_from(m.len()).unwrap_or(usize::MAX),
                })
            }
            Ok(_) => {}
        }
        std::fs::read(&path)
            .map(Some)
            .map_err(|e| io_error(name, e))
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), GoldenError> {
        let path = self.path(name)?;
        if is_symlink(&path) {
            return Err(GoldenError::BadName(format!("{name} is a symlink")));
        }
        std::fs::write(&path, bytes).map_err(|e| io_error(name, e))
    }
}
