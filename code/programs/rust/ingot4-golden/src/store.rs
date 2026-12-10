//! File access, injected.
//!
//! The pipeline never opens a file: it talks to a [`Store`].  Production uses
//! [`DirStore`], which is the *narrow capability* this program declares: it can
//! touch only files directly inside one directory, whose names pass
//! [`validate_file_name`].  Tests use [`MemStore`].
//!
//! ## Path safety (CWE-22 / CWE-59 / CWE-367 / CWE-400)
//!
//! * A file name is `[A-Za-z0-9_.]`, at most 64 characters, not starting with `.`
//!   and not containing `..`: no separators, so a name cannot leave the
//!   directory.  (Because names never start with `.`, the temporary names used
//!   by [`Store::write_all`], which do, can never collide with a corpus name.)
//! * The directory argument may not contain a `..` component.  It is *trusted
//!   operator input*: the `..` refusal catches a typo, it does not confine writes
//!   (an absolute path or a symlinked directory is accepted as given).
//! * **Reads** pre-check the entry with `symlink_metadata` (refuse a symlink, a
//!   FIFO, a directory, ...), then open the file *once*, and on Linux the open
//!   itself refuses to follow a symlink (`O_NOFOLLOW`) and never blocks on a
//!   FIFO (`O_NONBLOCK`), so a swap between the check and the open cannot
//!   redirect or hang the read.  The handle's own `metadata()` must say "regular
//!   file", and at most [`MAX_FILE_BYTES`]` + 1` bytes are ever read from it, so
//!   the cap holds even if the file grows or lies about its length.
//! * **Writes** never write through an existing directory entry.  [`Store::write_all`]
//!   writes every output to a fresh temporary file (`create_new`, so it can neither
//!   follow a symlink nor reuse a hard link) and then `rename`s it over the target.
//!   `rename` replaces the *directory entry*: a symlink, hard link or FIFO that
//!   was planted at the target is replaced, and the file it pointed at is never
//!   touched.
//!
//! ## What is and is not guaranteed
//!
//! * Each target is replaced atomically: a reader sees the old or the new
//!   content, never a mixture.
//! * The set is **not** atomic.  If a `rename` fails part-way (the target is a
//!   directory, even an empty one; the disk fails), the targets renamed before it keep
//!   their new content and the rest keep their old one.  Every temporary not
//!   yet renamed is removed and the error says which file failed.  `gen` builds and verifies
//!   everything in memory before the first temporary is created, so a *build*
//!   failure never touches the directory; only an I/O failure can leave a mix.
//! * A hostile process that can already write into the data directory can still
//!   create or swap entries there; that is outside this program's threat model
//!   (the directory is operator-owned).

use crate::error::GoldenError;
use std::collections::BTreeMap;
use std::io::Read;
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
    /// Create or replace one file.  Refuses a name that currently is a symlink.
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), GoldenError>;
    /// Create or replace several files, two-phase: every name is validated and
    /// every output staged before the first target is touched.  Each target is
    /// replaced atomically, but the set is not atomic (see the module docs).
    fn write_all(&mut self, files: &[(String, Vec<u8>)]) -> Result<(), GoldenError>;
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
    fn write_all(&mut self, files: &[(String, Vec<u8>)]) -> Result<(), GoldenError> {
        // Validate every name first, so a bad one leaves the store untouched.
        for (name, _) in files {
            validate_file_name(name)?;
        }
        for (name, bytes) in files {
            self.files.insert(name.clone(), bytes.clone());
        }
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

/// Flags for the single `open` of a read, as literal constants because the
/// standard library has no portable name for them and `libc` is not a
/// dependency.  They are architecture-specific on Linux, hence the `cfg`s; on
/// any other target the flags are 0 and the `symlink_metadata` pre-check in
/// [`DirStore::read`] is the only guard.
///
/// * `O_NOFOLLOW`: fail (`ELOOP`) instead of following a symlink at the last
///   path component.
/// * `O_NONBLOCK`: opening a FIFO for reading returns at once even with no
///   writer, instead of hanging; the handle is then refused as "not a regular
///   file".
#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv64",
        target_arch = "s390x"
    )
))]
const OPEN_FLAGS: i32 = 0o400000 | 0o4000; // O_NOFOLLOW | O_NONBLOCK (asm-generic)
#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc64"
    )
))]
const OPEN_FLAGS: i32 = 0o100000 | 0o4000; // O_NOFOLLOW | O_NONBLOCK (arm, powerpc)
#[cfg(not(all(
    target_os = "linux",
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv64",
        target_arch = "s390x",
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc64"
    )
)))]
const OPEN_FLAGS: i32 = 0; // no flag: `custom_flags(0)` changes nothing

/// Open `path` for reading, once, without following a final symlink where the
/// platform lets us say so.
pub fn open_for_read(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(OPEN_FLAGS);
    }
    #[cfg(not(unix))]
    let _ = OPEN_FLAGS;
    options.open(path)
}

/// Accept only a regular file.  Used twice, on the path before the open
/// (`symlink_metadata`, so a symlink shows up as one) and on the opened handle
/// (so a swap between the two is caught).
fn require_regular(name: &str, meta: &std::fs::Metadata) -> Result<(), GoldenError> {
    if meta.file_type().is_symlink() {
        Err(GoldenError::BadName(format!("{name} is a symlink")))
    } else if !meta.is_file() {
        Err(GoldenError::BadName(format!(
            "{name} is not a regular file"
        )))
    } else {
        Ok(())
    }
}

/// Read at most [`MAX_FILE_BYTES`]` + 1` bytes from `reader`; more than
/// [`MAX_FILE_BYTES`] is [`GoldenError::TooLarge`] (its `len` is then exactly
/// the number of bytes read, one past the cap, not the file's real length).
pub(crate) fn read_capped(name: &str, reader: impl Read) -> Result<Vec<u8>, GoldenError> {
    let mut buf = Vec::new();
    reader
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| io_error(name, e))?;
    if buf.len() > MAX_FILE_BYTES {
        return Err(GoldenError::TooLarge {
            file: name.to_string(),
            len: buf.len(),
        });
    }
    Ok(buf)
}

/// How many times a temporary name is retried when a stale one is in the way.
const TEMP_ATTEMPTS: u32 = 8;

/// The temporary name for output number `index`.  It starts with `.`, which
/// [`validate_file_name`] forbids, so it cannot be a corpus name.
fn temp_name(index: usize, attempt: u32) -> String {
    format!(".ingot4-gen-{}-{index}-{attempt}.tmp", std::process::id())
}

impl DirStore {
    /// Stage `bytes` in a brand-new file next to the target.
    fn stage(&self, index: usize, name: &str, bytes: &[u8]) -> Result<PathBuf, GoldenError> {
        use std::io::Write;
        for attempt in 0..TEMP_ATTEMPTS {
            let temp = self.root.join(temp_name(index, attempt));
            // `create_new` is O_CREAT|O_EXCL: it fails if *anything* (a file, a
            // symlink, a hard link) is already at that name, and never follows one.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(mut f) => {
                    let written = f.write_all(bytes).and_then(|()| f.sync_all());
                    return match written {
                        Ok(()) => Ok(temp),
                        Err(e) => {
                            let _ = std::fs::remove_file(&temp);
                            Err(io_error(name, e))
                        }
                    };
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_error(name, e)),
            }
        }
        Err(GoldenError::Io {
            file: name.to_string(),
            message: format!("no free temporary name after {TEMP_ATTEMPTS} attempts"),
        })
    }
}

impl Store for DirStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, GoldenError> {
        let path = self.path(name)?;
        // Pre-check: the only guard where `OPEN_FLAGS` is `None`, and it gives
        // clearer errors everywhere.
        match std::fs::symlink_metadata(&path) {
            // "Not found" means "this fixture is absent" only while the store's
            // root is still a directory.  If the root vanished, or was replaced
            // by a regular file, the read is an I/O error: otherwise a lost data
            // directory would read as "no fixtures".  This also evens out the
            // platforms: POSIX reports a name under a regular file as ENOTDIR (the
            // arm below), but Windows reports it as ERROR_PATH_NOT_FOUND, which
            // Rust maps to `NotFound`.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return if self.root.is_dir() {
                    Ok(None)
                } else {
                    Err(io_error(name, e))
                };
            }
            Err(e) => return Err(io_error(name, e)),
            Ok(m) => require_regular(name, &m)?,
        }
        // One open; every later question is asked of this handle, not the path.
        let file = open_for_read(&path).map_err(|e| io_error(name, e))?;
        let meta = file.metadata().map_err(|e| io_error(name, e))?;
        require_regular(name, &meta)?;
        read_capped(name, file).map(Some)
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), GoldenError> {
        let path = self.path(name)?;
        if std::fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(GoldenError::BadName(format!("{name} is a symlink")));
        }
        self.write_all(&[(name.to_string(), bytes.to_vec())])
    }

    fn write_all(&mut self, files: &[(String, Vec<u8>)]) -> Result<(), GoldenError> {
        // Phase 0: every name must be valid before any file is created.
        let mut targets = Vec::with_capacity(files.len());
        for (name, _) in files {
            targets.push(self.path(name)?);
        }
        // Phase 1: stage every output in a fresh temporary file.
        let mut temps: Vec<PathBuf> = Vec::with_capacity(files.len());
        let mut outcome = Ok(());
        for (index, (name, bytes)) in files.iter().enumerate() {
            match self.stage(index, name, bytes) {
                Ok(temp) => temps.push(temp),
                Err(e) => {
                    outcome = Err(e);
                    break;
                }
            }
        }
        // Phase 2: rename each over its target (only if staging all succeeded).
        // `renamed` counts the temporaries that have become targets: their
        // temporary *names* are free again, so cleanup must not touch them
        // (another process could have created a file there since).
        let mut renamed = 0;
        if outcome.is_ok() {
            for ((temp, target), (name, _)) in temps.iter().zip(&targets).zip(files) {
                if let Err(e) = std::fs::rename(temp, target) {
                    outcome = Err(io_error(name, e));
                    break;
                }
                renamed += 1;
            }
        }
        // Remove only the temporaries this call created and still owns: the
        // ones not renamed.  `remove_file` unlinks the name and never follows
        // a symlink.
        for temp in &temps[renamed..] {
            let _ = std::fs::remove_file(temp);
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader that never ends and counts what it handed out.
    struct Endless(std::rc::Rc<std::cell::Cell<usize>>);
    impl Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            buf.fill(b'x');
            self.0.set(self.0.get() + buf.len());
            Ok(buf.len())
        }
    }

    #[test]
    fn a_reader_that_never_ends_is_refused_after_at_most_cap_plus_one_bytes() {
        let served = std::rc::Rc::new(std::cell::Cell::new(0));
        let e = read_capped("G1.hex", Endless(served.clone())).unwrap_err();
        assert_eq!(
            e,
            GoldenError::TooLarge {
                file: "G1.hex".into(),
                len: MAX_FILE_BYTES + 1
            }
        );
        // `take` hands the reader buffers no larger than what is left of the
        // budget, so the reader never serves more than cap + 1 bytes.
        assert_eq!(served.get(), MAX_FILE_BYTES + 1);
    }

    #[test]
    fn a_reader_of_exactly_the_cap_is_accepted() {
        let data = vec![7u8; MAX_FILE_BYTES];
        assert_eq!(read_capped("f", &data[..]).unwrap(), data);
    }

    #[test]
    fn a_failing_reader_is_an_io_error() {
        struct Fails;
        impl Read for Fails {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("boom"))
            }
        }
        let e = read_capped("f", Fails).unwrap_err();
        assert!(matches!(e, GoldenError::Io { ref message, .. } if message == "boom"));
    }

    #[test]
    fn temporary_names_can_never_be_corpus_names() {
        for i in 0..3 {
            assert!(validate_file_name(&temp_name(i, 0)).is_err());
        }
    }
}
