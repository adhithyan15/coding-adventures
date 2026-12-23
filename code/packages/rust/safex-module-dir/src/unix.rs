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
