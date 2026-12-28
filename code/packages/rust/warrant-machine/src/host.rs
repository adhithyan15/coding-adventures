//! # The file store of the binary
//!
//! Regular files only, not through a symlink at the last path component, bounded in size, and
//! replaced by writing a new file beside the target and renaming it over (VER04y 9.1).
//!
//! What remains open (see the README): symlinks in the parent directories are followed, and a
//! file swapped for a FIFO between the check and the open blocks the run.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use warrant_machine::cli::DocumentStore;

/// The largest document or receipt read.
const MAX_BYTES: u64 = 4 << 20;

/// The host filesystem.
pub struct FsStore;

/// `Ok(None)`: nothing there. `Ok(Some)`: a regular file. Anything else is refused.
fn regular(path: &str) -> Result<Option<fs::Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => Ok(Some(m)),
        Ok(_) => Err(format!("{path}: not a regular file (symlinks are refused)")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

/// Open `path`, which `checked` (its `symlink_metadata`) says is a regular file, and refuse
/// whatever was opened if it is not that same file: the name may have been replaced by a
/// symlink between the check and the open, and `open` follows one.
fn open_checked(path: &str, checked: &fs::Metadata) -> Result<fs::File, String> {
    let fail = |e: std::io::Error| format!("{path}: {e}");
    let file = fs::File::open(path).map_err(fail)?;
    let opened = file.metadata().map_err(fail)?;
    if opened.is_file() && same_file(checked, &opened) {
        Ok(file)
    } else {
        Err(format!("{path}: replaced while it was being opened"))
    }
}

#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// The standard library offers no file identity here: only the check before the open.
#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    true
}

impl DocumentStore for FsStore {
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(checked) = regular(path)? else {
            return Ok(None);
        };
        let fail = |e: std::io::Error| format!("{path}: {e}");
        let mut bytes = Vec::new();
        open_checked(path, &checked)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(fail)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(format!("{path}: over {MAX_BYTES} bytes"));
        }
        Ok(Some(bytes))
    }

    fn replace(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        regular(path)?;
        let target = Path::new(path);
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("{path}: no file name"))?;
        // A fixed name, so that the program needs no process id or randomness. `create_new`
        // refuses one that is already there (another `gen` running, or one that was killed):
        // nothing is removed that this run did not create.
        let temp = target.with_file_name(format!(".{name}.tmp"));
        let fail = |e: std::io::Error| format!("{path}: {e}");
        // `create_new` never follows a symlink already there.
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| format!("{}: {e}", temp.display()))?;
        let done = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&temp, target));
        if done.is_err() {
            let _ = fs::remove_file(&temp);
        }
        done.map_err(fail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory under the build's temporary directory.
    fn dir(name: &str) -> String {
        // The first free number: `create_dir` fails on a directory that is already there.
        let d = (0..1000)
            .map(|n| std::env::temp_dir().join(format!("wm-host-{name}-{n}")))
            .find(|d| fs::create_dir(d).is_ok())
            .expect("a free temporary directory");
        d.to_str().unwrap().to_string()
    }

    #[test]
    fn reads_and_replaces_regular_files_only() {
        let d = dir("rw");
        let file = format!("{d}/a.receipt");
        assert_eq!(FsStore.read(&file), Ok(None));
        FsStore.replace(&file, b"one").unwrap();
        FsStore.replace(&file, b"two").unwrap();
        assert_eq!(FsStore.read(&file), Ok(Some(b"two".to_vec())));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no temporary left");
        // A directory is not a file, and a path through a file is an error.
        assert!(FsStore.read(&d).is_err());
        assert!(FsStore.replace(&d, b"x").is_err());
        assert!(FsStore.read(&format!("{file}/below")).is_err());
        // No file name, and a directory that does not exist.
        assert!(FsStore.replace("..", b"x").is_err());
        assert!(FsStore.replace(&format!("{d}/no/such"), b"x").is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks() {
        let d = dir("link");
        let (real, link) = (format!("{d}/real"), format!("{d}/link"));
        fs::write(&real, b"keep").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(FsStore.read(&link).is_err());
        assert!(FsStore.replace(&link, b"x").is_err());
        assert_eq!(fs::read(&real).unwrap(), b"keep");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_temporary_file_that_is_already_there_is_neither_used_nor_removed() {
        let d = dir("temp");
        let temp = format!("{d}/.a.receipt.tmp");
        fs::write(&temp, b"theirs").unwrap();
        let e = FsStore
            .replace(&format!("{d}/a.receipt"), b"mine")
            .unwrap_err();
        assert!(e.contains(".a.receipt.tmp"), "{e}");
        assert_eq!(fs::read(&temp).unwrap(), b"theirs");
        fs::remove_dir_all(d).unwrap();
    }

    /// What was checked and what was opened must be one file.
    #[cfg(unix)]
    #[test]
    fn a_file_replaced_between_the_check_and_the_open_is_refused() {
        let d = dir("swap");
        let (checked, other, link) = (format!("{d}/a"), format!("{d}/b"), format!("{d}/l"));
        fs::write(&checked, b"a").unwrap();
        fs::write(&other, b"b").unwrap();
        let seen = regular(&checked).unwrap().unwrap();
        assert!(open_checked(&checked, &seen).is_ok());
        // As if `a` had become a symlink to `b` after it was checked.
        std::os::unix::fs::symlink(&other, &link).unwrap();
        for swapped in [&other, &link] {
            let e = open_checked(swapped, &seen).unwrap_err();
            assert!(e.contains("replaced"), "{e}");
        }
        assert!(open_checked(&format!("{d}/gone"), &seen).is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_file_over_the_bound_is_refused() {
        let d = dir("big");
        let file = format!("{d}/big");
        fs::File::create(&file)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(FsStore.read(&file).unwrap_err().contains("over"));
        fs::remove_dir_all(d).unwrap();
    }
}
