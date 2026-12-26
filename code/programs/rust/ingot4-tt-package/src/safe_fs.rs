//! # Reading and writing package files safely
//!
//! `check` reads files it did not write, and `gen` writes into a directory it
//! did not necessarily create.  Two small rules cover both:
//!
//! ```text
//!   read:  stat (no symlink followed) -> a regular file, at most 4 MiB -> read
//!   write: create_new a temporary file beside the target -> write -> rename
//! ```
//!
//! *Why the size cap.*  The largest file of a package is well under 1 MiB.  A
//! stray gigabyte file under a generated name must fail `check`, not fill its
//! memory.
//!
//! *Why the temporary file.*  "Look for a symlink, then write" leaves a gap: a
//! link planted between the two steps would be followed, and the bytes would
//! land in its target.  `create_new` never opens something that already exists
//! (a link included), and `rename` replaces the *name* at the destination; it
//! does not follow a link found there.
//!
//! What this does not cover: someone swapping a parent *directory* for a link
//! while `gen` runs.  The standard library has no directory-relative calls, so
//! `gen` should only be pointed at a directory no one else is changing.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The largest file `read_capped` accepts: 4 MiB.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// The whole of a regular file of at most [`MAX_FILE_BYTES`].  A symlink, a
/// directory, a pipe or a device is refused before it is opened.
pub fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(io::Error::other(format!(
            "larger than {MAX_FILE_BYTES} bytes"
        )));
    }
    let mut bytes = Vec::new();
    // `take` holds the bound even if the file grows after the stat.
    File::open(path)?
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// [`read_capped`] for a text file.
pub fn read_capped_text(path: &Path) -> io::Result<String> {
    String::from_utf8(read_capped(path)?).map_err(io::Error::other)
}

/// A name beside `path` that no other call of this process uses.  It can be
/// guessed; `create_new` makes that harmless (a squatter only causes an error).
fn temporary_beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.tmp-{n}"))
}

/// Write `bytes` to the new file `tmp`, then give it the name `path`.  Fails,
/// writing nothing, if anything (a symlink included) is already named `tmp`.
/// If the rename fails, `tmp` stays behind: this program deletes nothing, and
/// `check` reports the leftover as a stray file.
pub fn write_through(tmp: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(tmp)?;
    file.write_all(bytes)?;
    drop(file);
    fs::rename(tmp, path)
}

/// Replace `path` with `bytes` without ever writing through what is there.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_through(&temporary_beside(path), path, bytes)
}
