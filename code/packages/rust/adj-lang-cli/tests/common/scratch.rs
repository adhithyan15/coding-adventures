//! A private scratch directory for one test.
//!
//! Each end-to-end test file needs somewhere to write its `.adj` programs.
//! The old helper built a path from the tag and the process id, then deleted
//! whatever already sat at that path. That path is predictable, so on a shared
//! temp directory another user could pre-create a symlink there and the test
//! would delete or write through it. Two tests with the same tag in one
//! process would also share a directory and delete each other's files.
//!
//! This module fixes both by letting `tempfile` pick the name:
//!
//! ```text
//! old:  /tmp/adjcli_<tag>_<pid>            fixed, deleted before use
//! new:  /tmp/adjcli-<tag>-Xk3p9Qz2...      random, created exclusively, owned
//! ```
//!
//! The directory is removed when the `ScratchDir` is dropped. Keep the value
//! in a `let` binding for as long as the test uses its path: a temporary that
//! is dropped at the end of a statement takes the directory with it.
//!
//! Each test file pulls this module in with a `#[path]` attribute rather than
//! through `common/mod.rs`. Every test binary includes it and calls `scratch`,
//! so it is never dead code, which keeps `-D warnings` clean.

use std::ffi::OsStr;
use std::ops::Deref;
use std::path::Path;

/// A directory that is deleted when this value is dropped.
///
/// It derefs to `Path`, so `dir.join("x.adj")`, `fs::write(dir.join(..), ..)`
/// and `&*dir` all work the same as they did with a `PathBuf`.
pub struct ScratchDir(tempfile::TempDir);

impl Deref for ScratchDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.0.path()
    }
}

impl AsRef<Path> for ScratchDir {
    fn as_ref(&self) -> &Path {
        self.0.path()
    }
}

impl AsRef<OsStr> for ScratchDir {
    fn as_ref(&self) -> &OsStr {
        self.0.path().as_os_str()
    }
}

/// Make a new, empty, randomly named directory for one test.
///
/// `tag` is kept in the directory name so a failure is easy to trace back to
/// its test. Any character that is not ASCII alphanumeric becomes `_`, so a
/// tag such as `"part_{part}"` or one containing a path separator cannot
/// point the directory outside the temp dir.
///
/// Panics if the directory cannot be created, which fails the test.
pub fn scratch(tag: &str) -> ScratchDir {
    let safe: String = tag
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let prefix = format!("adjcli-{safe}-");
    let dir = tempfile::Builder::new()
        .prefix(&prefix)
        .tempdir()
        .expect("create scratch directory");
    ScratchDir(dir)
}
