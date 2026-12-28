//! # The file store of the binary
//!
//! Regular files only, never through a symlink, bounded in size, and replaced by writing a new
//! file beside the target and renaming it over (VER04y 9.1).

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use warrant_machine::cli::DocumentStore;

/// The largest document or receipt read.
const MAX_BYTES: u64 = 4 << 20;

/// The host filesystem.
pub struct FsStore;

/// `Ok(false)`: nothing there. `Ok(true)`: a regular file. Anything else is refused.
fn regular(path: &str) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => Ok(true),
        Ok(_) => Err(format!("{path}: not a regular file (symlinks are refused)")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

impl DocumentStore for FsStore {
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        if !regular(path)? {
            return Ok(None);
        }
        let fail = |e: std::io::Error| format!("{path}: {e}");
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(fail)?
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
        let temp = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
        let fail = |e: std::io::Error| format!("{path}: {e}");
        // `create_new` never follows a symlink already there.
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(fail)?;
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
        let d = std::env::temp_dir().join(format!("wm-host-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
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
