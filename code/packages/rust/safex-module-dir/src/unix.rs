//! The handle-relative walk. See the crate documentation for why each flag is
//! there.

use crate::EXTENSION;
use rustix::fd::OwnedFd;
use rustix::fs::{fstat, open, openat, statat, AtFlags, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;
use safex_lang::{LoadError, ModuleId};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

#[derive(Debug)]
pub(crate) struct Root(OwnedFd);

/// The three questions the hard-link refusal asks of the system, as a seam.
///
/// [`Root::load`] is given the real ones, [`Host`]. They are a parameter and
/// not calls written into the walk so that a test can stand in the middle,
/// see **in which order** the walk asks and **which answers** it then judges,
/// and hand it an answer no real race gives on demand. The race tests cannot
/// show that: a loader that skips a look passes them most of the time.
trait Looks {
    /// What the open handle is now.
    fn handle(&self, file: &OwnedFd) -> Result<Stat, LoadError>;
    /// Wait until no change of a name in `directory` is half done.
    fn settle(&self, directory: &OwnedFd) -> Result<(), LoadError>;
    /// What `name` in `directory` means now. A link is not followed.
    fn name(&self, directory: &OwnedFd, name: &str) -> Result<Stat, LoadError>;
}

/// The system's own answers.
struct Host;

impl Looks for Host {
    fn handle(&self, file: &OwnedFd) -> Result<Stat, LoadError> {
        // Asked of the handle that will be read, not of a name.
        fstat(file).map_err(refused)
    }

    fn settle(&self, directory: &OwnedFd) -> Result<(), LoadError> {
        settle(directory)
    }

    fn name(&self, directory: &OwnedFd, name: &str) -> Result<Stat, LoadError> {
        statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(refused)
    }
}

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
        self.load_with(&Host, id, max_bytes, hard_links)
    }

    /// [`Root::load`], asking `looks`.
    fn load_with(
        &self,
        looks: &impl Looks,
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
        let stat = looks.handle(&file)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(LoadError::Refused("it is not a regular file".to_owned()));
        }
        if !hard_links {
            let directory = held.as_ref().unwrap_or(&self.0);
            if stat.st_nlink > 1 {
                return Err(LoadError::HardLinked);
            }
            looks.settle(directory)?;
            let name = looks.name(directory, name.as_str())?;
            // Again: a rename that the look at the name caught half done must
            // finish, and stamp the file, before the handle is asked last.
            looks.settle(directory)?;
            let after = looks.handle(&file)?;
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
/// On Linux 6.18 with ext4, where this was found, the kernel holds the
/// directory's lock across that whole bracket, and reading the directory
/// takes the same lock. So one read of the directory, made after the handle
/// was asked and before the name is, returns only when any such rename has
/// finished; the name then no longer means the old file.
///
/// That is **observed behaviour of one kernel and one file system, not an
/// interface**. Which lock a rename holds is the kernel's own affair, and
/// work to relax it has been done upstream. The canary is the test
/// `swapping_in_a_hard_link_cannot_leak` (and its twin for a file linked in
/// again): run it alone, in release mode, many times, after a change of
/// kernel or file system. xfs, btrfs, tmpfs and overlayfs are untested; on
/// other kernels, and on network and user-space file systems, no such
/// relation is known and the read is only a pause.
///
/// What is read is thrown away: nothing is listed. On Linux it is one
/// `getdents64` on the directory handle already held, into a buffer on the
/// stack. A handle read to its end still takes the lock, which is all that is
/// wanted of it. Elsewhere a second handle is opened and one entry read.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn settle(directory: &OwnedFd) -> Result<(), LoadError> {
    use rustix::fs::RawDir;
    use std::mem::MaybeUninit;
    // Room for one entry with a name of up to 4095 bytes, the longest a path
    // segment can be on Linux (ext4 allows 255): an entry is 19 bytes, the
    // name and a NUL, rounded up to 8, and up to 7 bytes of the buffer are
    // lost to alignment. The bound is the file system's. An entry that does
    // not fit is an error, and so a refusal, not a pass; and it stays one,
    // because the read does not move past the entry: on the root's handle,
    // which is kept, every later load is then refused too (it fails closed).
    let mut room = [MaybeUninit::<u8>::uninit(); 8192];
    match RawDir::new(directory, &mut room).next() {
        Some(Err(error)) => Err(refused(error)),
        _ => Ok(()),
    }
}

/// See the Linux form above for what this is for.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn settle(directory: &OwnedFd) -> Result<(), LoadError> {
    let mut entries = rustix::fs::Dir::read_from(directory).map_err(refused)?;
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
    // No name at all at the first look: opened and then removed.
    let named = handle.st_nlink == 1;
    let same_file = (name.st_dev, name.st_ino) == (handle.st_dev, handle.st_ino);
    let untouched =
        (after.st_ctime, after.st_ctime_nsec) == (handle.st_ctime, handle.st_ctime_nsec);
    if !named || !same_file || name.st_nlink != 1 || after.st_nlink != 1 || !untouched {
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
    use std::cell::RefCell;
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
        // The file was unlinked altogether, after the first look or before.
        let gone = with(|s| s.st_nlink = 0);
        assert_eq!(one_name(&seen, &seen, &gone), changed);
        assert_eq!(one_name(&gone, &seen, &seen), changed);
    }

    /// Which look, counted from 0, gets a changed answer, and the change.
    type Change = (usize, fn(&mut Stat));

    /// The system's answers, with a record of what was asked and, for one
    /// chosen look, an answer of the test's own making.
    struct Watched {
        /// Each look in the order it was asked, and the inode it was asked
        /// about (the directory's, or the file's for a look at the handle).
        asked: RefCell<Vec<(&'static str, String)>>,
        /// The look, counted from 0, whose answer is changed, and how.
        change: Option<Change>,
        /// The look, counted from 0, that fails.
        fail: Option<usize>,
    }

    impl Watched {
        fn new() -> Watched {
            Watched {
                asked: RefCell::new(Vec::new()),
                change: None,
                fail: None,
            }
        }

        /// Record look number `n` and give `answer`, changed or failed if
        /// this is the chosen look.
        fn look(&self, what: &'static str, of: &OwnedFd, answer: Stat) -> Result<Stat, LoadError> {
            let n = self.asked.borrow().len();
            let of = fstat(of).expect("stat").st_ino.to_string();
            self.asked.borrow_mut().push((what, of));
            if self.fail == Some(n) {
                return Err(LoadError::Refused("the test said so".to_owned()));
            }
            let mut answer = answer;
            if let Some((at, change)) = self.change {
                if at == n {
                    change(&mut answer);
                }
            }
            Ok(answer)
        }

        fn names(&self) -> Vec<&'static str> {
            self.asked.borrow().iter().map(|(what, _)| *what).collect()
        }
    }

    impl Looks for Watched {
        fn handle(&self, file: &OwnedFd) -> Result<Stat, LoadError> {
            self.look("handle", file, Host.handle(file)?)
        }

        fn settle(&self, directory: &OwnedFd) -> Result<(), LoadError> {
            Host.settle(directory)?;
            // A directory has no answer to change; only the order and a
            // failure matter.
            let any = fstat(directory).expect("stat");
            self.look("settle", directory, any).map(|_| ())
        }

        fn name(&self, directory: &OwnedFd, name: &str) -> Result<Stat, LoadError> {
            self.look("name", directory, Host.name(directory, name)?)
        }
    }

    /// A root with `sub/m.safex` in it, and the inodes of `sub` and of the
    /// module. Removed by the caller.
    fn rooted(name: &str) -> (std::path::PathBuf, Root, String, String) {
        let path = std::env::temp_dir().join(format!("smd-{name}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("sub")).expect("directories");
        std::fs::write(path.join("sub/m.safex"), "m").expect("written");
        let inode = |p: &str| {
            let flags = OFlags::RDONLY | OFlags::CLOEXEC;
            let opened = open(path.join(p), flags, Mode::empty()).expect("opens");
            fstat(opened).expect("stat").st_ino.to_string()
        };
        let (sub, module) = (inode("sub"), inode("sub/m.safex"));
        let root = Root::open(&path).expect("opens");
        (path, root, sub, module)
    }

    const CHANGED: &str = "it changed while it was being opened";
    /// The looks of one guarded load, in order.
    const ORDER: [&str; 5] = ["handle", "settle", "name", "settle", "handle"];

    /// The walk asks handle, settle, name, settle, handle: in that order, of
    /// the module's own directory and file, and not at all when hard links
    /// are trusted.
    ///
    /// Deterministic where the race tests are not. Measured by breaking the
    /// loader on purpose: without the **second** `settle` the race tests
    /// still pass nearly every run, and this test fails every time.
    #[test]
    fn a_load_takes_its_looks_in_order() {
        let (path, root, sub, module) = rooted("order");
        let id = ModuleId::parse("sub/m").expect("a name");
        let watched = Watched::new();
        assert_eq!(root.load_with(&watched, &id, 10, false), Ok(b"m".to_vec()));
        assert_eq!(watched.names(), ORDER);
        let of: Vec<String> = watched
            .asked
            .borrow()
            .iter()
            .map(|(_, of)| of.clone())
            .collect();
        assert_eq!(of, [&module[..], &sub, &sub, &sub, &module]);

        let trusting = Watched::new();
        assert_eq!(root.load_with(&trusting, &id, 10, true), Ok(b"m".to_vec()));
        assert_eq!(trusting.names(), ["handle"]);
        std::fs::remove_dir_all(&path).expect("removed");
    }

    /// Every look's answer is the one judged. Each case changes the answer to
    /// one look only, in a way [`one_name`] refuses, so a walk that judged an
    /// older answer in its place would load the module.
    ///
    /// The last look is the one that matters most here: a walk that handed
    /// the *first* look to `one_name` twice passes the race tests nearly
    /// every run and fails this test every time.
    #[test]
    fn a_load_judges_the_answer_of_each_look() {
        let (path, root, _, _) = rooted("fresh");
        let id = ModuleId::parse("sub/m").expect("a name");
        let load = |change: Option<Change>| {
            let mut watched = Watched::new();
            watched.change = change;
            let loaded = root.load_with(&watched, &id, 10, false);
            (loaded, watched.names())
        };
        let changed = || Err(LoadError::Refused(CHANGED.to_owned()));
        // The control: nothing changed, so it loads.
        assert_eq!(load(None), (Ok(b"m".to_vec()), ORDER.to_vec()));
        // Look 0, the handle first: a second name ends the walk at once.
        let (loaded, asked) = load(Some((0, |s| s.st_nlink = 2)));
        assert_eq!(
            (loaded, asked),
            (Err(LoadError::HardLinked), vec!["handle"])
        );
        // Look 2, the name: another file, or a second name.
        assert_eq!(load(Some((2, |s| s.st_ino += 1))).0, changed());
        assert_eq!(load(Some((2, |s| s.st_nlink = 2))).0, changed());
        // Look 4, the handle last: a moved time, or a second name.
        assert_eq!(load(Some((4, |s| s.st_ctime_nsec += 1))).0, changed());
        let (loaded, asked) = load(Some((4, |s| s.st_nlink = 2)));
        assert_eq!(
            (loaded, asked),
            (Err(LoadError::HardLinked), ORDER.to_vec())
        );
        std::fs::remove_dir_all(&path).expect("removed");
    }

    /// A look that fails ends the load there; nothing after it is asked and
    /// nothing is read.
    #[test]
    fn a_look_that_fails_ends_the_load() {
        let (path, root, _, _) = rooted("fails");
        let id = ModuleId::parse("sub/m").expect("a name");
        for n in 0..ORDER.len() {
            let mut watched = Watched::new();
            watched.fail = Some(n);
            let loaded = root.load_with(&watched, &id, 10, false);
            assert!(matches!(loaded, Err(LoadError::Refused(_))), "look {n}");
            assert_eq!(watched.names(), ORDER[..=n], "look {n}");
        }
        std::fs::remove_dir_all(&path).expect("removed");
    }

    /// [`settle`] answers for a directory, an empty one too, and reports a
    /// handle that is no directory instead of passing it.
    #[test]
    fn settling_reads_the_directory_or_refuses() {
        let path = std::env::temp_dir().join(format!("smd-settle-{}", std::process::id()));
        std::fs::create_dir(&path).expect("a fresh directory");
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let directory = open(&path, flags, Mode::empty()).expect("opens");
        // Again and again on one handle, as the root's is used: read to its
        // end it still answers.
        // The longest name ext4 takes is among the entries.
        let long = "n".repeat(255);
        for name in ["a", "b", "c", long.as_str()] {
            std::fs::write(path.join(name), "").expect("written");
        }
        for _ in 0..5 {
            assert_eq!(settle(&directory), Ok(()));
            assert_eq!(Host.settle(&directory), Ok(()));
        }
        std::fs::remove_dir_all(&path).expect("removed");
        let plain: OwnedFd = file("plain", 1).into();
        assert!(matches!(settle(&plain), Err(LoadError::Refused(_))));
        // The loader's own `settle` is this read and not a stand-in: one that
        // did nothing would pass a handle that is no directory.
        assert!(matches!(Host.settle(&plain), Err(LoadError::Refused(_))));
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
