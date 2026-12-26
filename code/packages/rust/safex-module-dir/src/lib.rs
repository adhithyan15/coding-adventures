//! # safex-module-dir: SafeX modules from one directory
//!
//! `safex-lang` asks for modules by **name** and has no way to reach a file.
//! This crate is the adapter an application injects when its modules are files:
//!
//! ```text
//!  application ── DirectoryLoader::open("rules/") ─┐   chooses the authority
//!                                                  ▼
//!  safex-lang  ── load("acme/dates", max) ──▶ rules/acme/dates.safex
//! ```
//!
//! ## What it will open
//!
//! The directory is opened **once**, when the loader is made. Every module is
//! then walked from that handle, one segment at a time:
//!
//! ```text
//!  openat(root,  "acme",        directory, no-follow)
//!  openat(acme,  "dates.safex", read, no-follow, non-blocking)
//!  fstat(that handle)  ── a regular file? ── otherwise refused
//!  read(acme)          ── wait out a rename in progress        ┐
//!  stat("dates.safex") ── still that file, with that one name? ├ hard links
//!  read(acme)          ── and let it stamp the file            │
//!  fstat(that handle)  ── one name still, and not re-linked?   ┘
//! ```
//!
//! Nothing is canonicalised, prefix-checked and then opened by path: that
//! order can be raced. The type and size are asked of the handle that is read,
//! not of a name (CWE-367). The handle's link count is not enough by itself: a
//! writer in the directory can link an outside file in, let it be opened, and
//! rename something else over it, after which the handle has one name again.
//! So the loader also asks the **name**, after the handle, and takes the file
//! only if the name has the same device and inode as the open handle and the
//! file has `nlink == 1` at load time (CWE-62).
//!
//! Asking the name is still not enough, because a rename is not one step to an
//! onlooker: the kernel takes the replaced file's link count down first and
//! switches the name afterwards. Between the two, the outside file has "one
//! name" and the module's name still means it. Both looks used to fit into that
//! gap (some 1 to 14 loads in 4000 returned the outside file on Linux). So,
//! between the looks, the loader **reads the directory**: on Linux 6.18 with
//! ext4, where this was found, the kernel holds the directory's lock for the
//! whole rename and a read needs the same lock, so the read returns only when
//! the name has been switched. It then asks the handle a second time, after
//! another such read, and takes the file only if its change time has not
//! moved, since a file linked in again in the meantime has been stamped. What
//! is read (one buffer of entries) is discarded; the loader lists nothing.
//! This uses a permission the loader already needed: every directory on the
//! way was already opened for reading. No file permission of the operating
//! system is widened; only the declared `fs`/`list` capability is new. A
//! system-call filter (seccomp) must allow `getdents64`, which the loader did
//! not call before.
//!
//! All of this is a statement about the moment of the load, not about the
//! file's history, and it is friction against a writer rather than a proof
//! (see below). A module replaced or re-stamped while it is being opened is
//! refused; these checks are made only without
//! [`DirectoryLoader::allowing_hard_links`]. Every symbolic link below the
//! root is refused, wherever it points (CWE-59), and so is a file with more
//! than one name: a **hard link** to a file elsewhere is otherwise an ordinary
//! file, whose first line a diagnostic would show (CWE-209). Names cannot climb out
//! (CWE-22): a [`ModuleId`] has no `.`, no `..` and no absolute form. The open
//! does not block on a FIFO, and at most `max_bytes + 1` bytes are read.
//!
//! ## What it does not protect against
//!
//! Someone who can **write** inside the directory chooses what is loaded;
//! pin the set with a [`safex_lang::Lock`]. Also:
//!
//! - a **writer racing the load** with hard links is stopped only as far as
//!   the system lets an onlooker see. The wait relies on the kernel holding
//!   the directory's lock across a rename and taking it to read the directory.
//!   That was observed on Linux 6.18 with ext4 and is a detail of that kernel,
//!   not an interface: work to relax this locking has been done upstream. The
//!   canary is the test `swapping_in_a_hard_link_cannot_leak`; run it alone,
//!   in release mode, many times, after a change of kernel or file system.
//!   xfs, btrfs, tmpfs and overlayfs are untested. The second look at the handle relies on every link, unlink
//!   and rename giving the file a *new* change time; where times are stamped
//!   coarsely (Linux before 6.13, and some file systems after), a file linked
//!   in again within one tick is not told apart by it; and the count and the
//!   time are not updated as one, so a look can fall between them. Do not let
//!   an untrusted party write below the root;
//! - a **file system mounted** below the root (a bind mount too) is followed
//!   into, so files from elsewhere can appear there, hard-link count and all;
//! - an **outside file whose original name is later removed or replaced**
//!   becomes loadable through a link made earlier. While both names exist the
//!   load is [`LoadError::HardLinked`]; once the **last** outside name is gone
//!   (the owner saves the file atomically, deletes it, or log rotation does),
//!   the link below the root is the old file's only name and it loads, old
//!   contents and all. No race is involved and the loader cannot detect it
//!   (CWE-62, CWE-200);
//! - on a **case-insensitive** file system the name `a` also opens `A.safex`
//!   (two module names still never mean one file, since names are lowercase);
//! - the path given to [`DirectoryLoader::open`] is the application's own and
//!   **is** followed, links included;
//! - a network or user-space file system can make a read hang; the loader has
//!   no timeout.
//!
//! On systems other than Unix it cannot yet keep these promises, so it opens
//! nothing: [`DirectoryLoader::open`] fails.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

// The README's example is compiled as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub use safex_lang::{LoadError, ModuleId, ModuleLoader};
use std::io;
use std::path::Path;

/// The ending of a module's file.
pub const EXTENSION: &str = ".safex";

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::Root;

/// Elsewhere there is no root to hold.
#[cfg(not(unix))]
#[derive(Debug)]
enum Root {}

#[cfg(not(unix))]
impl Root {
    fn open(_: &Path) -> io::Result<Root> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the directory module loader is implemented for Unix only",
        ))
    }

    fn load(&self, _: &ModuleId, _: usize, _: bool) -> Result<Vec<u8>, LoadError> {
        match *self {}
    }
}

/// Read-only access to the modules in one directory.
#[derive(Debug)]
pub struct DirectoryLoader {
    root: Root,
    hard_links: bool,
}

impl DirectoryLoader {
    /// Open `root`. This is the only path the loader is ever given; later
    /// changes to what the path names do not move it.
    ///
    /// # Errors
    ///
    /// It is not a directory that can be opened, or the system is not Unix.
    pub fn open(root: impl AsRef<Path>) -> io::Result<DirectoryLoader> {
        Root::open(root.as_ref()).map(|root| DirectoryLoader {
            root,
            hard_links: false,
        })
    }

    /// Also load a module whose file has other names (hard links). By
    /// default such a file is [`LoadError::HardLinked`], because one of its
    /// names may be outside the directory. Some tools hard-link whole trees;
    /// use this only when no one else can create files in the directory.
    #[must_use]
    pub fn allowing_hard_links(mut self) -> DirectoryLoader {
        self.hard_links = true;
        self
    }
}

impl ModuleLoader for DirectoryLoader {
    fn load(&self, id: &ModuleId, max_bytes: usize) -> Result<Vec<u8>, LoadError> {
        self.root.load(id, max_bytes, self.hard_links)
    }
}
