//! Host adapter: WAV sinks and sources backed by real files.
//!
//! Only *programs* should use this module. Library code takes a
//! [`WavByteSink`](crate::WavByteSink) or
//! [`WavByteSource`](crate::WavByteSource) and never learns that files exist.
//!
//! Each value is an attenuated capability for exactly one path: a
//! [`WavFileSink`] can only write it, a [`WavFileSource`] can only read it.
//! The path is validated and made absolute when granted, and validated again
//! at every use.
//!
//! ## Security (CWE-22)
//!
//! [`validate_wav_path`] rejects:
//!
//! - empty paths and paths containing NUL bytes,
//! - any `..` component,
//! - extensions other than `.wav` / `.wave` (case-insensitive),
//! - symbolic links, via `symlink_metadata`, on the target and on every
//!   existing ancestor (below `base_dir` when one is given; the caller-supplied
//!   `base_dir` itself is trusted but must be a directory),
//! - targets that exist but are not regular files,
//! - when `base_dir` is given: any path that does not lexically live inside it.
//!   Relative paths are interpreted relative to `base_dir`.
//!
//! Files are re-checked after opening with `metadata().is_file()`. Without a
//! `base_dir`, every existing ancestor of the path must be a non-symlink, so
//! prefer passing a `base_dir` for paths under e.g. `/tmp` on platforms where
//! that is itself a symlink.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use crate::{WavByteSink, WavByteSource, WavSinkError};

/// Accepted WAV file extensions (compared case-insensitively).
pub const WAV_EXTENSIONS: [&str; 2] = ["wav", "wave"];

fn io_error(operation: &'static str, error: &io::Error) -> WavSinkError {
    WavSinkError::Io {
        operation,
        kind: error.kind(),
        message: error.to_string(),
    }
}

fn invalid(reason: &str) -> WavSinkError {
    WavSinkError::InvalidPath(reason.to_string())
}

/// Reject `path` if it exists as a symbolic link. Missing paths are fine.
fn reject_symlink(path: &Path) -> Result<(), WavSinkError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(invalid("symbolic links are not allowed")),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error("symlink_metadata", &error)),
    }
}

/// Validate `path` as a safe WAV destination or source (CWE-22) and return the
/// path that should be opened.
///
/// See the [module documentation](self) for the exact rules. `base_dir`, when
/// provided, must be an existing directory; relative `path`s are resolved
/// against it and the result must remain inside it.
pub fn validate_wav_path(path: &Path, base_dir: Option<&Path>) -> Result<PathBuf, WavSinkError> {
    let text = path.as_os_str().to_string_lossy();
    if text.is_empty() {
        return Err(invalid("path is empty"));
    }
    if text.contains('\0') {
        return Err(invalid("path contains a NUL byte"));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid("path contains a '..' component"));
    }
    let extension_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| WAV_EXTENSIONS.iter().any(|w| e.eq_ignore_ascii_case(w)))
        .unwrap_or(false);
    if !extension_ok {
        return Err(invalid("path must have a .wav or .wave extension"));
    }
    if path.file_name().is_none() {
        return Err(invalid("path has no file name"));
    }

    let resolved = match base_dir {
        Some(base) => {
            let base_text = base.as_os_str().to_string_lossy();
            if base_text.is_empty() || base_text.contains('\0') {
                return Err(invalid("base_dir is empty or contains a NUL byte"));
            }
            if base.components().any(|c| matches!(c, Component::ParentDir)) {
                return Err(invalid("base_dir contains a '..' component"));
            }
            let base_abs = if base.is_absolute() {
                base.to_path_buf()
            } else {
                std::env::current_dir()
                    .map_err(|e| io_error("current_dir", &e))?
                    .join(base)
            };
            match fs::metadata(&base_abs) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return Err(invalid("base_dir is not a directory")),
                Err(error) => return Err(io_error("base_dir metadata", &error)),
            }
            let candidate = if path.is_absolute() {
                path.to_path_buf()
            } else {
                base_abs.join(path)
            };
            let relative = candidate
                .strip_prefix(&base_abs)
                .map_err(|_| invalid("path escapes base_dir"))?
                .to_path_buf();
            // Check every component below base_dir, target included.
            let mut walked = base_abs;
            for component in relative.components() {
                match component {
                    Component::Normal(part) => walked.push(part),
                    _ => return Err(invalid("path escapes base_dir")),
                }
                reject_symlink(&walked)?;
            }
            candidate
        }
        None => {
            // No trusted root: every existing ancestor and the target must be
            // a non-symlink.
            let mut ancestors: Vec<&Path> = path
                .ancestors()
                .filter(|a| !a.as_os_str().is_empty())
                .collect();
            ancestors.reverse();
            for ancestor in ancestors {
                reject_symlink(ancestor)?;
            }
            path.to_path_buf()
        }
    };

    match fs::symlink_metadata(&resolved) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(invalid("target exists but is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("symlink_metadata", &error)),
    }
    Ok(resolved)
}

/// The validated, absolute form of a path and of its optional `base_dir`.
fn pin(path: &Path, base_dir: Option<&Path>) -> Result<(PathBuf, Option<PathBuf>), WavSinkError> {
    let resolved = validate_wav_path(path, base_dir)?;
    let absolute = |p: &Path| std::path::absolute(p).map_err(|e| io_error("absolute", &e));
    let base = base_dir.map(absolute).transpose()?;
    Ok((absolute(&resolved)?, base))
}

/// Write-only authority over one WAV file.
#[derive(Debug)]
pub struct WavFileSink {
    path: PathBuf,
    base_dir: Option<PathBuf>,
}

impl WavFileSink {
    /// Grant write access to the single file at `path`.
    ///
    /// The destination directory must already exist. An existing regular file
    /// is overwritten.
    pub fn new(path: impl AsRef<Path>, base_dir: Option<&Path>) -> Result<Self, WavSinkError> {
        let (path, base_dir) = pin(path.as_ref(), base_dir)?;
        Ok(Self { path, base_dir })
    }

    /// The one file this sink may write.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl WavByteSink for WavFileSink {
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), WavSinkError> {
        validate_wav_path(&self.path, self.base_dir.as_deref())?;
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.path)
            .map_err(|e| io_error("open", &e))?;
        let meta = file.metadata().map_err(|e| io_error("metadata", &e))?;
        if !meta.is_file() {
            return Err(invalid("opened target is not a regular file"));
        }
        file.set_len(0).map_err(|e| io_error("truncate", &e))?;
        file.write_all(bytes).map_err(|e| io_error("write", &e))?;
        file.flush().map_err(|e| io_error("flush", &e))?;
        Ok(())
    }
}

/// Read-only authority over one WAV file.
#[derive(Debug)]
pub struct WavFileSource {
    path: PathBuf,
    base_dir: Option<PathBuf>,
}

impl WavFileSource {
    /// Grant read access to the single file at `path`.
    pub fn new(path: impl AsRef<Path>, base_dir: Option<&Path>) -> Result<Self, WavSinkError> {
        let (path, base_dir) = pin(path.as_ref(), base_dir)?;
        Ok(Self { path, base_dir })
    }

    /// The one file this source may read.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl WavByteSource for WavFileSource {
    /// Read at most `limit` bytes. A file already `limit` bytes or longer is
    /// refused before anything is allocated (CWE-400).
    fn read_bytes(&mut self, limit: usize) -> Result<Vec<u8>, WavSinkError> {
        validate_wav_path(&self.path, self.base_dir.as_deref())?;
        let file = File::open(&self.path).map_err(|e| io_error("open", &e))?;
        let meta = file.metadata().map_err(|e| io_error("metadata", &e))?;
        if !meta.is_file() {
            return Err(invalid("opened target is not a regular file"));
        }
        let declared = usize::try_from(meta.len()).unwrap_or(usize::MAX);
        if declared >= limit {
            return Err(WavSinkError::OversizedWav {
                size: declared,
                max: limit.saturating_sub(1),
            });
        }
        let mut bytes = Vec::with_capacity(declared);
        // The file may grow after the metadata check; bound the read itself.
        file.take(limit as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| io_error("read", &e))?;
        Ok(bytes)
    }
}
