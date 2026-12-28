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
//! - symbolic links it can see, via `symlink_metadata`, on the target and on
//!   every existing ancestor (below `base_dir` when one is given; the caller-supplied
//!   `base_dir` itself is trusted but must be a directory),
//! - targets that exist but are not regular files,
//! - when `base_dir` is given: any path that does not lexically live inside it.
//!   Relative paths are interpreted relative to `base_dir`.
//!
//! Those checks look at names, and a name can be re-pointed between the check
//! and the open. The open therefore goes through [`guard_open_flags`], and the
//! result is re-checked with `metadata().is_file()`.
//!
//! **What is still open.** `std` has no `openat`, and this crate forbids
//! `unsafe` and has no dependencies, so:
//!
//! - a *parent directory* swapped for a symbolic link between the check and
//!   the open is followed, on every platform;
//! - the *final component* is protected by `O_NOFOLLOW` only on the targets
//!   listed at [`guard_open_flags`]. Elsewhere, Windows included, a link
//!   swapped in there is followed too.
//!
//! Do not rely on this adapter against an attacker who can rename entries in
//! the directories on the path while it runs.
//!
//! Without a `base_dir`, every existing ancestor of the path must be a
//! non-symlink, so prefer passing a `base_dir` for paths under e.g. `/tmp` on
//! platforms where that is itself a symlink.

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

/// `O_NOFOLLOW | O_NONBLOCK` for the target, or 0 where no value is recorded.
///
/// `std` does not export these and this crate takes no dependency, so they are
/// copied from the platform headers (they match the `libc` crate):
///
/// | targets | `O_NOFOLLOW` | `O_NONBLOCK` | header |
/// |---|---|---|---|
/// | Linux, Android: x86, x86_64, riscv, loongarch64, s390x | `0o400000` | `0o4000` | Linux `include/uapi/asm-generic/fcntl.h` |
/// | Linux, Android: arm, aarch64, powerpc | `0o100000` | `0o4000` | Linux `arch/{arm,arm64,powerpc}/include/uapi/asm/fcntl.h` |
/// | macOS, iOS, FreeBSD, OpenBSD | `0x0100` | `0x0004` | each system's `<sys/fcntl.h>` |
///
/// Architecture matters on Linux: the generic `O_NOFOLLOW` bit means
/// something else on arm.
#[cfg(unix)]
const GUARD_FLAGS: i32 = {
    let linux = cfg!(any(target_os = "linux", target_os = "android"));
    let generic = cfg!(any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv32",
        target_arch = "riscv64",
        target_arch = "loongarch64",
        target_arch = "s390x"
    ));
    let arm_like = cfg!(any(
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc",
        target_arch = "powerpc64"
    ));
    let bsd = cfg!(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd"
    ));
    if linux && generic {
        0o400000 | 0o4000
    } else if linux && arm_like {
        0o100000 | 0o4000
    } else if bsd {
        0x0100 | 0x0004
    } else {
        0
    }
};

/// Harden an open that follows a path check.
///
/// - `O_NOFOLLOW`: a symbolic link as the final component is refused.
/// - `O_NONBLOCK`: opening a FIFO returns (or fails) at once instead of
///   waiting for its other end. It stays set, which is harmless: it has no
///   effect on reading or writing a regular file (`open(2)`), and callers
///   refuse anything else before any I/O. The one visible difference is that
///   a file under a conflicting Linux lease fails to open instead of waiting.
///
/// On Linux and Android (x86, x86_64, arm, aarch64, riscv, powerpc,
/// loongarch64, s390x), macOS, iOS, FreeBSD and OpenBSD. **A no-op elsewhere.**
pub fn guard_open_flags(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(options, GUARD_FLAGS);
    options
}

/// Open the sink's target for writing, without truncating it yet.
fn open_for_write(path: &Path) -> Result<File, WavSinkError> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    let file = guard_open_flags(&mut options)
        .open(path)
        .map_err(|e| io_error("open", &e))?;
    let meta = file.metadata().map_err(|e| io_error("metadata", &e))?;
    if !meta.is_file() {
        return Err(invalid("opened target is not a regular file"));
    }
    Ok(file)
}

/// Open the source's target for reading and report its length.
fn open_for_read(path: &Path) -> Result<(File, u64), WavSinkError> {
    let mut options = OpenOptions::new();
    options.read(true);
    let file = guard_open_flags(&mut options)
        .open(path)
        .map_err(|e| io_error("open", &e))?;
    let meta = file.metadata().map_err(|e| io_error("metadata", &e))?;
    if !meta.is_file() {
        return Err(invalid("opened target is not a regular file"));
    }
    Ok((file, meta.len()))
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
        let mut file = open_for_write(&self.path)?;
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
        let (file, length) = open_for_read(&self.path)?;
        let declared = usize::try_from(length).unwrap_or(usize::MAX);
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

/// The open itself, past the path checks: what a swap after validation meets.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wav-sink-open-{tag}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn mkfifo(path: &Path) {
        let status = std::process::Command::new("mkfifo").arg(path).status();
        assert!(status.unwrap().success());
    }

    #[test]
    fn a_symlinked_final_component_is_refused() {
        let dir = scratch("link");
        let real = dir.join("real.wav");
        fs::write(&real, b"keep me").unwrap();
        let link = dir.join("link.wav");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(open_for_read(&link).is_err());
        assert!(open_for_write(&link).is_err());
        // A dangling link is not followed into creating its target.
        let dangling = dir.join("dangling.wav");
        std::os::unix::fs::symlink(dir.join("absent.wav"), &dangling).unwrap();
        assert!(open_for_write(&dangling).is_err());
        assert!(!dir.join("absent.wav").exists());
        assert_eq!(fs::read(&real).unwrap(), b"keep me");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_fifo_is_refused_without_waiting_for_its_other_end() {
        let dir = scratch("fifo");
        let fifo = dir.join("pipe.wav");
        mkfifo(&fifo);
        assert!(matches!(
            open_for_read(&fifo),
            Err(WavSinkError::InvalidPath(_))
        ));
        // No reader: the open fails.
        assert!(open_for_write(&fifo).is_err());
        // With a reader it succeeds, and the file type check refuses it.
        let mut options = OpenOptions::new();
        options.read(true);
        let reader = guard_open_flags(&mut options).open(&fifo).unwrap();
        assert!(matches!(
            open_for_write(&fifo),
            Err(WavSinkError::InvalidPath(_))
        ));
        drop(reader);
        fs::remove_dir_all(&dir).unwrap();
    }
}
