//! The handle-relative walk. See the crate documentation for why each flag is
//! there.

use crate::EXTENSION;
use rustix::fd::OwnedFd;
use rustix::fs::{fstat, open, openat, statat, AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;
use safex_lang::{LoadError, ModuleId};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

#[derive(Debug)]
pub(crate) struct Root(OwnedFd);

/// What a failed open means. No path is put in a message.
fn refused(error: Errno) -> LoadError {
    let why = match error {
        Errno::NOENT => return LoadError::NotFound,
        Errno::LOOP => "it is a symbolic link",
        // Also what some systems say of a link where a directory is wanted.
        Errno::NOTDIR => "a part of it is not a directory, or is a symbolic link",
        Errno::ACCESS | Errno::PERM => "permission denied",
        _ => "it cannot be opened",
    };
    LoadError::Refused(why.to_owned())
}

impl Root {
    pub(crate) fn open(path: &Path) -> io::Result<Root> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        Ok(Root(open(path, flags, Mode::empty())?))
    }

    pub(crate) fn load(
        &self,
        id: &ModuleId,
        max_bytes: usize,
        hard_links: bool,
    ) -> Result<Vec<u8>, LoadError> {
        let mut segments = id.as_str().split('/');
        // A `ModuleId` has at least one segment, and none is `.` or `..`.
        let mut last = segments.next().unwrap_or_default();
        let mut held: Option<OwnedFd> = None;
        for next in segments {
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let below = openat(held.as_ref().unwrap_or(&self.0), last, flags, Mode::empty())
                .map_err(refused)?;
            held = Some(below);
            last = next;
        }
        // Non-blocking, so that opening a FIFO returns and can be refused.
        let flags =
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
        let name = format!("{last}{EXTENSION}");
        let file = openat(
            held.as_ref().unwrap_or(&self.0),
            name.as_str(),
            flags,
            Mode::empty(),
        )
        .map_err(refused)?;
        // Asked of the handle that will be read, not of a name.
        let stat = fstat(&file).map_err(refused)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(LoadError::Refused("it is not a regular file".to_owned()));
        }
        // Another name may be anywhere on the same file system. The handle's
        // link count alone is not enough: a writer in the directory can link
        // an outside file in as `name`, wait for it to be opened, and rename
        // something over `name`, leaving the file with one name again. So
        // `name` itself is asked too, after the handle, and must still be that
        // same file with that one name.
        if !hard_links {
            let now = statat(
                held.as_ref().unwrap_or(&self.0),
                name.as_str(),
                AtFlags::SYMLINK_NOFOLLOW,
            )
            .map_err(refused)?;
            if stat.st_nlink > 1 {
                return Err(LoadError::HardLinked);
            }
            if (now.st_dev, now.st_ino) != (stat.st_dev, stat.st_ino) || now.st_nlink != 1 {
                return Err(LoadError::Refused(
                    "it changed while it was being opened".to_owned(),
                ));
            }
        }
        contents(File::from(file), stat.st_size, max_bytes)
    }
}

/// The bytes of `file`, whose size was `size` when it was asked.
///
/// Two checks, and each is needed. The **size** refuses a large file before a
/// byte of it is read. The **cap** bounds what is read anyway, because the file
/// may have grown since the size was asked.
fn contents(
    file: impl Read,
    size: impl TryInto<u64>,
    max_bytes: usize,
) -> Result<Vec<u8>, LoadError> {
    if size.try_into().map_or(true, |size| size > max_bytes as u64) {
        return Err(LoadError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| LoadError::Refused("it cannot be read".to_owned()))?;
    if bytes.len() > max_bytes {
        return Err(LoadError::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom, Write};

    /// A file of this test's own, with `length` bytes, removed at once: the
    /// handle keeps it.
    fn file(name: &str, length: usize) -> File {
        let path = std::env::temp_dir().join(format!("smd-{name}-{}", std::process::id()));
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .expect("a fresh file");
        std::fs::remove_file(&path).expect("removed");
        file.write_all(&vec![b'x'; length]).expect("written");
        file.rewind().expect("rewound");
        file
    }

    /// The file grows after its size was asked. How far the handle was read
    /// shows the cap: without it the whole file would be read, whatever the
    /// answer.
    #[test]
    fn a_file_that_grows_after_its_size_was_asked_is_read_only_to_the_cap() {
        let mut grown = file("grown", 3);
        let size = fstat(&grown).expect("stat").st_size;
        grown.seek(SeekFrom::End(0)).expect("the end");
        grown.write_all(&vec![b'y'; 100_000]).expect("appended");
        grown.rewind().expect("rewound");
        assert_eq!(contents(&grown, size, 10), Err(LoadError::TooLarge));
        assert_eq!(grown.stream_position().expect("a position"), 11);
    }

    /// A file that was already too large when asked is not read at all.
    #[test]
    fn a_file_too_large_by_its_size_is_not_read() {
        let mut large = file("large", 100);
        let size = fstat(&large).expect("stat").st_size;
        assert_eq!(contents(&large, size, 10), Err(LoadError::TooLarge));
        assert_eq!(large.stream_position().expect("a position"), 0);
    }
}
