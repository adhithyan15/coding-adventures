//! Host adapter: score files.
//!
//! Only *programs* should use this module. [`ScoreFileSource`] is read-only
//! authority over exactly one score file, validated (CWE-22) and made absolute
//! when granted and validated again at each read. For WAV output use
//! [`wav_sink::host::WavFileSink`].
//!
//! Symbolic links are refused by the path check, which looks at names. The
//! open that follows uses [`wav_sink::host::guard_open_flags`]. **What is still
//! open:** a parent directory swapped for a link between the check and the open
//! is followed on every platform (`std` has no `openat`); a link swapped in as
//! the final component is refused only on the targets that function lists, and
//! is followed elsewhere, Windows included. Do not rely on this adapter against
//! an attacker who can rename entries on the path while it runs.

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::error::MusicMachineError;
use crate::io::ScoreSource;
use crate::limits::MAX_SCORE_BYTES;
use wav_sink::host::guard_open_flags;

/// Reject a path if it is a symbolic link.
fn reject_symlink(p: &Path) -> Result<(), MusicMachineError> {
    match fs::symlink_metadata(p) {
        Ok(meta) if meta.file_type().is_symlink() => Err(MusicMachineError::InvalidArgument(
            "symlinks are not permitted for score files".into(),
        )),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(MusicMachineError::Io(err.to_string())),
    }
}

/// Validate an input file path against null bytes, parent directory traversal (..), and symlinks (CWE-22).
fn validate_input_path(path: &Path) -> Result<(), MusicMachineError> {
    let path_str = path.to_string_lossy();
    if path_str.is_empty() {
        return Err(MusicMachineError::InvalidArgument(
            "file path is empty".into(),
        ));
    }
    if path_str.contains('\0') {
        return Err(MusicMachineError::InvalidArgument(
            "file path contains null byte".into(),
        ));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(MusicMachineError::InvalidArgument(
            "path contains a '..' component".into(),
        ));
    }
    for ancestor in path.ancestors() {
        if !ancestor.as_os_str().is_empty() {
            reject_symlink(ancestor)?;
        }
    }
    if !path.is_file() {
        return Err(MusicMachineError::Io(format!(
            "score file not found or not a regular file: {}",
            path.display()
        )));
    }
    let metadata = fs::metadata(path).map_err(|e| MusicMachineError::Io(e.to_string()))?;
    if metadata.len() > (MAX_SCORE_BYTES as u64) {
        return Err(MusicMachineError::BudgetExceeded(format!(
            "file size {} exceeds MAX_SCORE_BYTES={MAX_SCORE_BYTES}",
            metadata.len()
        )));
    }
    Ok(())
}

/// Open the already validated score, past the point a swap could happen.
fn open_score(path: &Path) -> Result<File, MusicMachineError> {
    let io_error = |e: std::io::Error| MusicMachineError::Io(e.to_string());
    let mut options = OpenOptions::new();
    options.read(true);
    let file = guard_open_flags(&mut options)
        .open(path)
        .map_err(io_error)?;
    if !file.metadata().map_err(io_error)?.is_file() {
        return Err(MusicMachineError::Io("score is not a regular file".into()));
    }
    Ok(file)
}

/// Read-only authority over one score file.
#[derive(Debug)]
pub struct ScoreFileSource {
    path: PathBuf,
}

impl ScoreFileSource {
    /// Grant read access to the single file at `path`.
    pub fn new(path: impl AsRef<Path>) -> Result<Self, MusicMachineError> {
        let path = path.as_ref();
        validate_input_path(path)?;
        let path = std::path::absolute(path).map_err(|e| MusicMachineError::Io(e.to_string()))?;
        Ok(Self { path })
    }

    /// The one file this source may read.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ScoreSource for ScoreFileSource {
    fn read_bytes(&mut self, limit: usize) -> Result<Vec<u8>, MusicMachineError> {
        validate_input_path(&self.path)?;
        let file = open_score(&self.path)?;
        let mut bytes = Vec::new();
        // The file may grow after validation; bound the read itself.
        file.take(limit as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| MusicMachineError::Io(e.to_string()))?;
        Ok(bytes)
    }
}

/// The open itself, past the path checks: what a swap after validation meets.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_symlink_or_fifo_met_at_open_is_refused() {
        let dir = std::env::temp_dir().join(format!("mm-core-open-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.score");
        fs::write(&real, "A4/q").unwrap();
        assert!(open_score(&real).is_ok());
        let link = dir.join("link.score");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(open_score(&link).is_err());
        let fifo = dir.join("pipe.score");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status();
        assert!(status.unwrap().success());
        assert!(open_score(&fifo).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
