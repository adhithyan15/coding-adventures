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
//!  stat("dates.safex") ── still that file, with that one name? (hard links)
//! ```
//!
//! Nothing is canonicalised, prefix-checked and then opened by path: that
//! order can be raced. The type and size are asked of the handle that is read,
//! not of a name (CWE-367). The handle's link count is not enough by itself: a
//! writer in the directory can link an outside file in, let it be opened, and
//! rename something else over it, after which the handle has one name again.
//! So the loader also asks the **name**, after the handle, and takes the file
//! only if the name has the same device and inode as the open handle and the
//! file has `nlink == 1` at load time (CWE-62). That is a statement about the
//! moment of the load, not about the file's history (see below). A module
//! replaced while it is being opened is refused; that holds only without
//! [`DirectoryLoader::allowing_hard_links`], which drops the second look at the
//! name. Every symbolic link below the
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
