//! One daemon per state directory (#23004, D18 "Orchestrator as Daemon").
//!
//! # Why
//!
//! `storage-fs` checks a conditional write (`if_revision`, `if_absent`) and
//! then renames. Those two steps are atomic among the threads of one process,
//! not between processes. Two daemons on one state directory could both pass
//! the check and lose an update, and each would launch its own broker for the
//! same agent, because "one broker per agent" is also a per-process claim.
//!
//! So before the daemon writes anything it takes an exclusive operating-system
//! lock on one file in the state directory, and keeps it until it exits:
//!
//! ```text
//!   <state_dir>/daemon.lock     empty, never read, never deleted
//!
//!   daemon A   open, lock    ──▶ holds it for life
//!   daemon B   open, lock    ──▶ "would block" ──▶ refuses to start
//!   daemon A   exits/crashes ──▶ the kernel drops the lock
//!   daemon C   open, lock    ──▶ holds it
//! ```
//!
//! # Which lock
//!
//! [`File::try_lock`] from the standard library: `flock(LOCK_EX | LOCK_NB)` on
//! Linux and macOS, `LockFileEx` on Windows. It never waits.
//!
//! The lock belongs to the *open file*, not to the process. A second `open` of
//! the same path conflicts with the first even inside one process, which is
//! what lets the tests below stand in for a second daemon. The standard library
//! opens files close-on-exec (not inheritable on Windows), so hosts and brokers
//! the daemon launches do not keep the lock alive after it is gone.
//!
//! # Why the file stays
//!
//! Deleting it on exit would race with a second opener:
//!
//! ```text
//!   B opens daemon.lock          (the old file)
//!   A unlinks it and exits
//!   C creates daemon.lock        (a new file) and locks it
//!   B locks the old file         ──▶ two daemons, both "holding the lock"
//! ```
//!
//! # Limits
//!
//! The lock is only as protective as the state directory: whoever can write
//! that directory can replace the file. It excludes other daemons, not other
//! programs that write there without taking it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

/// The lock file's name inside the state directory. A plain file at the root,
/// where `storage-fs` keeps only namespace directories.
pub(crate) const LOCK_FILE: &str = "daemon.lock";

/// Proof that this process is the state directory's daemon, for as long as the
/// value lives.
#[derive(Debug)]
pub(crate) struct InstanceLock {
    file: File,
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        // Closing the file would release the lock too, but only once every
        // duplicate of the descriptor is closed, and a child forked by another
        // thread holds one until it calls `exec`. Unlocking releases it now.
        let _ = self.file.unlock();
    }
}

/// Why the lock was not taken. Either way the daemon must not start.
#[derive(Debug)]
pub(crate) enum InstanceLockError {
    /// Another holder has it.
    Held,
    /// The file could not be created, opened, checked or locked, which includes
    /// a filesystem that cannot lock at all.
    Unavailable(io::Error),
}

/// Take the state directory's lock without waiting, creating the directory and
/// the lock file if they are not there yet.
///
/// The file is owner-only (`0600`) on Unix, so another user cannot open it and
/// hold the lock against the daemon. On Windows it inherits the state
/// directory's ACL, like the rest of the daemon's state. A symlink, FIFO or
/// directory under the lock's name is refused.
pub(crate) fn acquire_instance_lock(state_dir: &Path) -> Result<InstanceLock, InstanceLockError> {
    let file = open_lock_file(state_dir).map_err(InstanceLockError::Unavailable)?;
    match file.try_lock() {
        Ok(()) => Ok(InstanceLock { file }),
        Err(TryLockError::WouldBlock) => Err(InstanceLockError::Held),
        Err(TryLockError::Error(error)) => Err(InstanceLockError::Unavailable(error)),
    }
}

fn open_lock_file(state_dir: &Path) -> io::Result<File> {
    fs::create_dir_all(state_dir)?;
    // Read and write: opening a FIFO that way does not block, so the type check
    // below is reached. Nothing is read, written or truncated.
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(chief_of_staff_daemon_secret_file::no_follow_flag());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        // No delete sharing: the file cannot be removed or renamed while held.
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(state_dir.join(LOCK_FILE))?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the lock path is not a regular file",
        ));
    }
    // `mode` applies only to a file this call created.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "chief-daemon-lock-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_second_holder_is_refused_until_the_first_is_dropped() {
        let directory = TestDir::new();
        let state = directory.0.join("nested/state");
        let first = acquire_instance_lock(&state).unwrap();
        assert!(matches!(
            acquire_instance_lock(&state),
            Err(InstanceLockError::Held)
        ));
        drop(first);
        assert!(state.join(LOCK_FILE).is_file(), "the file is never deleted");
        acquire_instance_lock(&state).unwrap();
    }

    #[test]
    fn two_state_directories_do_not_exclude_each_other() {
        let directory = TestDir::new();
        let _first = acquire_instance_lock(&directory.0.join("a")).unwrap();
        acquire_instance_lock(&directory.0.join("b")).unwrap();
    }

    #[test]
    fn an_existing_lock_file_is_reused_without_truncating_it() {
        let directory = TestDir::new();
        fs::write(directory.0.join(LOCK_FILE), b"left alone").unwrap();
        drop(acquire_instance_lock(&directory.0).unwrap());
        assert_eq!(
            fs::read(directory.0.join(LOCK_FILE)).unwrap(),
            b"left alone"
        );
    }

    #[test]
    fn a_directory_under_the_lock_name_is_refused() {
        let directory = TestDir::new();
        fs::create_dir(directory.0.join(LOCK_FILE)).unwrap();
        assert!(matches!(
            acquire_instance_lock(&directory.0),
            Err(InstanceLockError::Unavailable(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn the_lock_file_is_owner_only_even_if_it_was_not() {
        use std::os::unix::fs::PermissionsExt;
        let directory = TestDir::new();
        let path = directory.0.join(LOCK_FILE);
        let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        drop(acquire_instance_lock(&directory.0).unwrap());
        assert_eq!(mode() & 0o077, 0, "{:o}", mode());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        drop(acquire_instance_lock(&directory.0).unwrap());
        assert_eq!(mode(), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_under_the_lock_name_is_refused_and_not_followed() {
        let directory = TestDir::new();
        let target = directory.0.join("elsewhere");
        std::os::unix::fs::symlink(&target, directory.0.join(LOCK_FILE)).unwrap();
        assert!(matches!(
            acquire_instance_lock(&directory.0),
            Err(InstanceLockError::Unavailable(_))
        ));
        assert!(!target.exists());
    }
}
