//! The handle-relative walk. See the crate documentation for why each flag is
//! there.

use crate::EXTENSION;
use rustix::fd::OwnedFd;
use rustix::fs::{fstat, open, openat, FileType, Mode, OFlags};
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
        let file = openat(
            held.as_ref().unwrap_or(&self.0),
            format!("{last}{EXTENSION}"),
            flags,
            Mode::empty(),
        )
        .map_err(refused)?;
        // Asked of the handle that will be read, not of a name.
        let stat = fstat(&file).map_err(refused)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(LoadError::Refused("it is not a regular file".to_owned()));
        }
        // Also asked of the handle. Another name may be anywhere on the
        // same file system.
        if stat.st_nlink > 1 && !hard_links {
            return Err(LoadError::HardLinked);
        }
        if u64::try_from(stat.st_size).map_or(true, |size| size > max_bytes as u64) {
            return Err(LoadError::TooLarge);
        }
        // The file may grow after the size was read, so the read is capped too.
        let mut bytes = Vec::new();
        File::from(file)
            .take((max_bytes as u64).saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| LoadError::Refused("it cannot be read".to_owned()))?;
        if bytes.len() > max_bytes {
            return Err(LoadError::TooLarge);
        }
        Ok(bytes)
    }
}
