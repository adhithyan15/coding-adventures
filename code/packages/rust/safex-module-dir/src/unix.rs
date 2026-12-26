//! The handle-relative walk. See the crate documentation for why each flag is
//! there.

use crate::EXTENSION;
use rustix::fd::OwnedFd;
use rustix::fs::{fstat, open, openat, statat, AtFlags, Dir, FileType, Mode, OFlags, Stat};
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
        if !hard_links {
            let directory = held.as_ref().unwrap_or(&self.0);
            if stat.st_nlink > 1 {
                return Err(LoadError::HardLinked);
            }
            settle(directory)?;
            let name =
                statat(directory, name.as_str(), AtFlags::SYMLINK_NOFOLLOW).map_err(refused)?;
            // Again: a rename that the look at the name caught half done must
            // finish, and stamp the file, before the handle is asked last.
            settle(directory)?;
            let after = fstat(&file).map_err(refused)?;
            one_name(&stat, &name, &after)?;
        }
        contents(File::from(file), stat.st_size, max_bytes)
    }
}

/// Wait until no change of a name in `directory` is half done.
///
/// A rename over a name is not one step to an onlooker. The kernel first takes
/// the replaced file's link count down and only later makes the name mean the
/// new file. In between, the old file has "one name" and the name still means
/// it, which is exactly what [`one_name`] accepts, although the file's one
/// remaining name may be outside the root:
///
/// ```text
///  writer:  rename(ours -> m.safex)   [ count 2 -> 1 ......... name switched ]
///  loader:                               fstat: 1   stat(name): same file, 1
/// ```
///
/// On Linux, for a local file system, the kernel holds the directory's lock
/// across that whole bracket, and reading the directory takes the same lock.
/// So one read of the directory, made after the handle was asked and before
/// the name is, returns only when any such rename has finished; the name then
/// no longer means the old file. Elsewhere (other kernels, network and
/// user-space file systems) no such relation is known, and the read is only a
/// pause. What is read (one buffer of entries, through a second read-only
/// handle on the directory) is thrown away: nothing is listed.
fn settle(directory: &OwnedFd) -> Result<(), LoadError> {
    let mut entries = Dir::read_from(directory).map_err(refused)?;
    match entries.next() {
        Some(Err(error)) => Err(refused(error)),
        _ => Ok(()),
    }
}

/// Is the open file known by one name, the one it was opened by?
///
/// Three looks, in this order, with a [`settle`] between each two:
///
/// | look     | of what          | when                            |
/// |----------|------------------|---------------------------------|
/// | `handle` | the open handle  | first                           |
/// | `name`   | the name         | after a directory read          |
/// | `after`  | the open handle  | last, after another             |
///
/// The handle's count alone is not enough: a writer in the directory can link
/// an outside file in as the name, wait for it to be opened, and rename
/// something over the name, leaving the file with one name again, outside. So
/// the name must still mean the open file, with one name. And since a writer
/// can link the file in *again* between the looks, the handle is asked once
/// more: every link, unlink and rename of a file stamps its change time, so a
/// moved time shows that its names were touched between the looks.
///
/// That is evidence and not proof. The count and the time are neither written
/// nor read as one: ext4 stamps the time *before* raising the count for a link
/// and *after* lowering it for a rename, and a look can fall between. The
/// second [`settle`] is there so that a rename the look at the name caught
/// half done has stamped the file before the last look. How finely the time is
/// stamped is the file system's affair; see the crate documentation.
fn one_name(handle: &Stat, name: &Stat, after: &Stat) -> Result<(), LoadError> {
    if handle.st_nlink > 1 || after.st_nlink > 1 {
        return Err(LoadError::HardLinked);
    }
    let same_file = (name.st_dev, name.st_ino) == (handle.st_dev, handle.st_ino);
    let untouched =
        (after.st_ctime, after.st_ctime_nsec) == (handle.st_ctime, handle.st_ctime_nsec);
    if !same_file || name.st_nlink != 1 || after.st_nlink != 1 || !untouched {
        return Err(LoadError::Refused(
            "it changed while it was being opened".to_owned(),
        ));
    }
    Ok(())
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

    /// [`one_name`] on its own, with looks no real race could be made to give
    /// on demand. `seen` is what an ordinary module looks like all three times.
    #[test]
    fn only_a_file_seen_three_times_with_one_name_is_taken() {
        // A real file's looks, but for the count: `file` has removed its name.
        let mut seen = fstat(file("looks", 1)).expect("stat");
        seen.st_nlink = 1;
        let with = |change: fn(&mut Stat)| {
            let mut look = seen;
            change(&mut look);
            look
        };
        let changed = Err(LoadError::Refused(
            "it changed while it was being opened".to_owned(),
        ));
        // The control: nothing differs, so it is taken.
        assert_eq!(one_name(&seen, &seen, &seen), Ok(()));
        // The handle has, or has gained, a second name.
        let two = with(|s| s.st_nlink = 2);
        assert_eq!(one_name(&two, &seen, &seen), Err(LoadError::HardLinked));
        assert_eq!(one_name(&seen, &seen, &two), Err(LoadError::HardLinked));
        // The name means another file, or the file has another name.
        let other = with(|s| s.st_ino += 1);
        assert_eq!(one_name(&seen, &other, &seen), changed);
        let device = with(|s| s.st_dev += 1);
        assert_eq!(one_name(&seen, &device, &seen), changed);
        assert_eq!(one_name(&seen, &two, &seen), changed);
        // LOW-B, second form: linked in again and renamed over between the
        // looks. Every count is 1 and the name agrees; only the time tells.
        let later = with(|s| s.st_ctime_nsec += 1);
        assert_eq!(one_name(&seen, &seen, &later), changed);
        let much_later = with(|s| s.st_ctime += 1);
        assert_eq!(one_name(&seen, &seen, &much_later), changed);
        // The file was unlinked altogether.
        let gone = with(|s| s.st_nlink = 0);
        assert_eq!(one_name(&seen, &seen, &gone), changed);
    }

    /// [`settle`] answers for a directory, an empty one too, and reports a
    /// handle that is no directory instead of passing it.
    #[test]
    fn settling_reads_the_directory_or_refuses() {
        let path = std::env::temp_dir().join(format!("smd-settle-{}", std::process::id()));
        std::fs::create_dir(&path).expect("a fresh directory");
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let directory = open(&path, flags, Mode::empty()).expect("opens");
        assert_eq!(settle(&directory), Ok(()));
        std::fs::remove_dir(&path).expect("removed");
        let plain: OwnedFd = file("plain", 1).into();
        assert!(matches!(settle(&plain), Err(LoadError::Refused(_))));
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
