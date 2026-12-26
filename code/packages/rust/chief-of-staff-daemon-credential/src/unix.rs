use super::{
    fresh_credential, validate_credential, CredentialFileError, UnsafeDirectoryReason,
    ENCODED_CREDENTIAL_BYTES,
};
use chief_of_staff_daemon_secret_file::{
    open_protected_parent, DirectoryFault, DirectoryPlace, ProtectedParentError, SecretFileError,
};
use coding_adventures_zeroize::Zeroizing;
use std::ffi::CString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

// # How a new credential reaches its final name
//
// A reader must never be able to find a half-made credential. A permission bit
// cannot promise that: a creator that dies leaves the bit behind for ever, and
// root ignores it altogether. A *name* can promise it, so the final name is
// only ever given to a file that is already finished:
//
// ```text
//   1. openat   .operator.credential.tmp-<pid>-<n>   (new, private, 0600)
//   2. write + fsync                                  (still private)
//   3. linkat   temporary -> operator.credential      (atomic, never replaces)
//   4. unlinkat temporary, then fsync the directory
// ```
//
// `linkat` is used rather than `rename` because `rename` silently replaces an
// existing destination, while `linkat` fails with `EEXIST`. When creators race,
// exactly one link succeeds and every other creator loads the winner's file.
//
// A crash between steps 1 and 4 can leave a temporary file behind. It is
// owner-only and this adapter never reads it, so it is left alone: cleaning up
// would mean scanning the directory and deleting names this process did not
// create, which is far more authority than loading one credential needs.

/// Distinguishes the temporary files made by the threads of one process.
static TEMPORARY_SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// How many occupied temporary names a creator skips before giving up. A name
/// is only occupied if an earlier process with the same id crashed mid-publish.
const TEMPORARY_ATTEMPTS: usize = 1024;
/// The longest single file name, in bytes, on the filesystems we target.
const MAX_NAME_BYTES: usize = 255;

enum OpenFailure {
    Missing,
    Public(CredentialFileError),
}

/// The two publication steps that a test needs to interrupt.
///
/// Production code uses the default methods through [`SystemSteps`]. A test
/// hands in its own implementation to make a write fail, or to let a rival
/// creator win just before the link, without patching anything global.
trait PublicationSteps {
    /// Write every byte of the credential and force it to stable storage.
    fn write_durably(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        file.write_all(bytes).and_then(|()| file.sync_all())
    }

    /// Give the finished file its final name, failing if that name is taken.
    fn link(&self, parent: &OwnedFd, temporary: &CString, name: &CString) -> io::Result<()> {
        let linked = unsafe {
            libc::linkat(
                parent.as_raw_fd(),
                temporary.as_ptr(),
                parent.as_raw_fd(),
                name.as_ptr(),
                0,
            )
        };
        if linked == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

struct SystemSteps;

impl PublicationSteps for SystemSteps {}

/// Ownership of one temporary name, which is removed when this value is dropped.
///
/// The temporary name must disappear however publication ends: after a
/// successful link (the credential now lives at its final name), after losing
/// the race, and after any error. Tying the `unlinkat` to `Drop` covers every
/// early `?` return, including ones added later. Removal is best effort; a
/// failure leaves only an owner-only file that is never read.
struct TemporaryName<'a> {
    parent: &'a OwnedFd,
    name: CString,
}

impl Drop for TemporaryName<'_> {
    fn drop(&mut self) {
        unsafe {
            libc::unlinkat(self.parent.as_raw_fd(), self.name.as_ptr(), 0);
        }
    }
}

pub(super) fn load_or_create(path: &Path) -> Result<Zeroizing<String>, CredentialFileError> {
    load_or_create_with(path, &SystemSteps)
}

fn load_or_create_with(
    path: &Path,
    steps: &impl PublicationSteps,
) -> Result<Zeroizing<String>, CredentialFileError> {
    let (parent, name) = open_parent(path)?;
    match open_existing(&parent, &name) {
        Ok(file) => load(file),
        Err(OpenFailure::Public(error)) => Err(error),
        Err(OpenFailure::Missing) => create(&parent, &name, steps),
    }
}

/// Publish a fresh credential, or load the one that another creator published first.
fn create(
    parent: &OwnedFd,
    name: &CString,
    steps: &impl PublicationSteps,
) -> Result<Zeroizing<String>, CredentialFileError> {
    let credential = fresh_credential()?;
    let (temporary, mut file) = create_temporary(parent, name)?;
    // The mode given to `openat` is filtered by the umask, so set it exactly.
    if unsafe { libc::fchmod(file.as_raw_fd(), 0o600) } != 0 {
        return Err(CredentialFileError::AccessFailed);
    }
    verify_created_file(&file)?;
    steps
        .write_durably(&mut file, credential.as_bytes())
        .map_err(|_| CredentialFileError::AccessFailed)?;
    match steps.link(parent, &temporary.name, name) {
        Ok(()) => {
            // The link succeeded, so the final name should now be our own
            // file. Confirm it by device and inode before relying on it: only
            // someone able to rename entries in this directory could have
            // swapped the temporary name, and then we fail closed rather than
            // serve a credential that is not the one on disk.
            if !names_this_file(parent, name, &file)? {
                return Err(CredentialFileError::AccessFailed);
            }
            // Remove the temporary name first so that one directory sync
            // records both the new name and the removal.
            drop(temporary);
            if unsafe { libc::fsync(parent.as_raw_fd()) } != 0 {
                return Err(CredentialFileError::AccessFailed);
            }
            Ok(credential)
        }
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {
            drop(temporary);
            match open_existing(parent, name) {
                Ok(file) => load(file),
                Err(OpenFailure::Missing) => Err(CredentialFileError::AccessFailed),
                Err(OpenFailure::Public(error)) => Err(error),
            }
        }
        // Includes filesystems without hard links. There is deliberately no
        // non-atomic fallback.
        Err(_) => Err(CredentialFileError::AccessFailed),
    }
}

/// Create a new private file beside `name`, returning its name guard and handle.
fn create_temporary<'a>(
    parent: &'a OwnedFd,
    name: &CString,
) -> Result<(TemporaryName<'a>, File), CredentialFileError> {
    for _ in 0..TEMPORARY_ATTEMPTS {
        let sequence = TEMPORARY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = temporary_name(name, std::process::id(), sequence)?;
        // Only a contrived, maximum-length final name could produce itself.
        if &candidate == name {
            continue;
        }
        let raw = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                candidate.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if let Ok(descriptor) = owned_fd(raw) {
            let guard = TemporaryName {
                parent,
                name: candidate,
            };
            return Ok((guard, File::from(descriptor)));
        }
        if io::Error::last_os_error().raw_os_error() != Some(libc::EEXIST) {
            break;
        }
    }
    Err(CredentialFileError::AccessFailed)
}

/// Whether `name` in `parent` is the very file `file` is open on.
fn names_this_file(
    parent: &OwnedFd,
    name: &CString,
    file: &File,
) -> Result<bool, CredentialFileError> {
    let opened = file_stat(file)?;
    let mut linked = MaybeUninit::<libc::stat>::uninit();
    let found = unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            linked.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if found != 0 {
        return Err(CredentialFileError::AccessFailed);
    }
    let linked = unsafe { linked.assume_init() };
    Ok(linked.st_dev == opened.st_dev && linked.st_ino == opened.st_ino)
}

/// Build `.<final-name>.tmp-<pid>-<sequence>`, shortening `<final-name>` if the
/// whole would not fit in one directory entry.
fn temporary_name(name: &CString, pid: u32, sequence: u64) -> Result<CString, CredentialFileError> {
    let name = name.as_bytes();
    let suffix = format!(".tmp-{pid}-{sequence}");
    let mut keep = name.len().min(MAX_NAME_BYTES - 1 - suffix.len());
    // Do not cut a UTF-8 character in half: some filesystems reject such names.
    while keep > 0 && keep < name.len() && name[keep] & 0xC0 == 0x80 {
        keep -= 1;
    }
    let bytes = [b".", &name[..keep], suffix.as_bytes()].concat();
    CString::new(bytes).map_err(|_| CredentialFileError::InvalidPath)
}

// # Who may change the directory
//
// The file checks below are worth little if someone else controls the
// directory: they could delete or replace the credential, take its name before
// the first start, or move the directory aside. So the walk to the parent is
// not our own. It is `open_protected_parent` from the secret-file crate, which
// follows no link and requires every directory from `/` down to be owned by us
// or root and closed to group and other writes (a sticky directory above the
// parent, such as `/tmp`, excepted). One policy, in one place. The descriptor
// it returns is the one it checked, and everything after works relative to it.
fn open_parent(path: &Path) -> Result<(OwnedFd, CString), CredentialFileError> {
    open_protected_parent(path).map_err(refusal)
}

/// Translate the walk's refusal into this crate's stable error.
fn refusal(error: ProtectedParentError) -> CredentialFileError {
    match error {
        ProtectedParentError::UnsafeDirectory { place, fault } => {
            CredentialFileError::UnsafeParentDirectory(match (place, fault) {
                (DirectoryPlace::Parent, DirectoryFault::ForeignOwner) => {
                    UnsafeDirectoryReason::ParentOwner
                }
                (DirectoryPlace::Parent, DirectoryFault::WritableByOthers) => {
                    UnsafeDirectoryReason::ParentWritable
                }
                (DirectoryPlace::Ancestor, DirectoryFault::ForeignOwner) => {
                    UnsafeDirectoryReason::AncestorOwner
                }
                (DirectoryPlace::Ancestor, DirectoryFault::WritableByOthers) => {
                    UnsafeDirectoryReason::AncestorWritable
                }
            })
        }
        ProtectedParentError::Walk(SecretFileError::InvalidPath) => {
            CredentialFileError::InvalidPath
        }
        ProtectedParentError::Walk(SecretFileError::ParentUnavailable) => {
            CredentialFileError::ParentUnavailable
        }
        // The walk reads nothing but the directories' metadata.
        ProtectedParentError::Walk(_) => CredentialFileError::AccessFailed,
    }
}

fn owned_fd(raw: libc::c_int) -> Result<OwnedFd, ()> {
    if raw < 0 {
        Err(())
    } else {
        Ok(unsafe { OwnedFd::from_raw_fd(raw) })
    }
}

fn open_existing(parent: &OwnedFd, name: &CString) -> Result<File, OpenFailure> {
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            // `O_NONBLOCK` keeps a FIFO planted at this name from blocking
            // the open until a writer appears; it then fails the regular-file
            // check like any other non-regular object. It changes nothing for
            // a regular file.
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if raw < 0 {
        return match io::Error::last_os_error().raw_os_error() {
            Some(libc::ENOENT) => Err(OpenFailure::Missing),
            Some(libc::EACCES) => Err(OpenFailure::Public(explain_refusal(parent, name))),
            Some(libc::ELOOP) => Err(OpenFailure::Public(CredentialFileError::UnsafeFileType)),
            _ => Err(OpenFailure::Public(CredentialFileError::AccessFailed)),
        };
    }
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(raw) }))
}

/// Say why an existing file could not be opened.
///
/// An ordinary user cannot open their own mode-`000` file, but can still ask
/// the directory about it without opening it.
fn explain_refusal(parent: &OwnedFd, name: &CString) -> CredentialFileError {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    let found = unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if found != 0 {
        return CredentialFileError::AccessFailed;
    }
    let stat = unsafe { stat.assume_init() };
    if verify_identity(&stat).is_ok() && is_unpublished(&stat) {
        CredentialFileError::IncompletePublication
    } else {
        CredentialFileError::AccessFailed
    }
}

/// Mode `000` is what older versions gave a credential that was not yet finished.
fn is_unpublished(stat: &libc::stat) -> bool {
    stat.st_mode & 0o777 == 0
}

fn load(file: File) -> Result<Zeroizing<String>, CredentialFileError> {
    verify_file(&file)?;
    let mut bytes = Zeroizing::new(Vec::with_capacity(ENCODED_CREDENTIAL_BYTES + 1));
    file.take((ENCODED_CREDENTIAL_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| CredentialFileError::AccessFailed)?;
    validate_credential(&bytes)
}

fn verify_file(file: &File) -> Result<(), CredentialFileError> {
    let stat = file_stat(file)?;
    verify_identity(&stat)?;
    // Root can open a mode-`000` file, so it must be recognised here too.
    if is_unpublished(&stat) {
        return Err(CredentialFileError::IncompletePublication);
    }
    if stat.st_mode & 0o077 != 0 || stat.st_mode & 0o400 == 0 {
        return Err(CredentialFileError::InsecurePermissions);
    }
    Ok(())
}

fn verify_created_file(file: &File) -> Result<(), CredentialFileError> {
    let stat = file_stat(file)?;
    verify_identity(&stat)?;
    if stat.st_mode & 0o777 != 0o600 {
        return Err(CredentialFileError::InsecurePermissions);
    }
    Ok(())
}

fn file_stat(file: &File) -> Result<libc::stat, CredentialFileError> {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstat(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(CredentialFileError::AccessFailed);
    }
    Ok(unsafe { stat.assume_init() })
}

fn verify_identity(stat: &libc::stat) -> Result<(), CredentialFileError> {
    if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
        return Err(CredentialFileError::UnsafeFileType);
    }
    if stat.st_uid != unsafe { libc::geteuid() } {
        return Err(CredentialFileError::InsecureOwner);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::PathBuf;
    use std::time::Instant;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let root = fs::canonicalize(std::env::temp_dir()).unwrap();
            let sequence = TEMPORARY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!(
                "chief-credential-unix-{label}-{}-{sequence}",
                std::process::id()
            ));
            // Owner-only whatever the umask: the loader refuses a directory
            // that group or others can write.
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(path)
        }

        fn credential(&self) -> PathBuf {
            self.0.join("operator.credential")
        }

        fn entries(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Create `parent/child` with exactly `mode`; `chmod` ignores the umask.
    fn directory_with_mode(parent: &Path, child: &str, mode: u32) -> PathBuf {
        let path = parent.join(child);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    fn refused(reason: UnsafeDirectoryReason) -> Option<CredentialFileError> {
        Some(CredentialFileError::UnsafeParentDirectory(reason))
    }

    #[test]
    fn a_parent_that_others_can_write_is_refused_and_nothing_is_created() {
        let directory = TestDirectory::new("writable-parent");
        // Group-writable, world-writable, and world-writable with the sticky
        // bit, which excuses an ancestor but never the parent itself.
        for (label, mode) in [("group", 0o770), ("world", 0o702), ("sticky", 0o1777)] {
            let parent = directory_with_mode(&directory.0, label, mode);
            assert_eq!(
                load_or_create(&parent.join("operator.credential")).err(),
                refused(UnsafeDirectoryReason::ParentWritable),
                "{label}"
            );
            assert_eq!(fs::read_dir(&parent).unwrap().count(), 0, "{label}");
        }
    }

    #[test]
    fn an_existing_credential_is_not_read_once_its_directory_is_writable() {
        let directory = TestDirectory::new("loosened");
        let path = directory.credential();
        load_or_create(&path).unwrap();
        fs::set_permissions(&directory.0, fs::Permissions::from_mode(0o720)).unwrap();
        assert_eq!(
            load_or_create(&path).err(),
            refused(UnsafeDirectoryReason::ParentWritable)
        );
        // The operator's fix, `chmod go-w`, is enough.
        fs::set_permissions(&directory.0, fs::Permissions::from_mode(0o700)).unwrap();
        load_or_create(&path).unwrap();
    }

    #[test]
    fn a_parent_others_can_only_read_is_accepted() {
        let directory = TestDirectory::new("readable-parent");
        for (label, mode) in [("private", 0o700), ("readable", 0o755)] {
            let parent = directory_with_mode(&directory.0, label, mode);
            load_or_create(&parent.join("operator.credential")).unwrap();
        }
    }

    #[test]
    fn a_sticky_world_writable_ancestor_is_accepted() {
        let directory = TestDirectory::new("sticky-ancestor");
        let shared = directory_with_mode(&directory.0, "shared", 0o1777);
        let parent = directory_with_mode(&shared, "private", 0o700);
        load_or_create(&parent.join("operator.credential")).unwrap();
    }

    #[test]
    fn an_ancestor_that_others_can_write_without_sticky_is_refused() {
        let directory = TestDirectory::new("writable-ancestor");
        for (label, mode) in [("group", 0o770), ("world", 0o707)] {
            let shared = directory_with_mode(&directory.0, label, mode);
            let parent = directory_with_mode(&shared, "private", 0o700);
            // Not only the immediate grandparent: any level counts.
            let deeper = directory_with_mode(&parent, "deeper", 0o700);
            for holder in [&parent, &deeper] {
                assert_eq!(
                    load_or_create(&holder.join("operator.credential")).err(),
                    refused(UnsafeDirectoryReason::AncestorWritable),
                    "{label}"
                );
                assert!(!holder.join("operator.credential").exists());
            }
        }
    }

    /// Only root can give a directory away, so this test does nothing unless
    /// the effective user is root. The owner rule itself is also tested
    /// without root, on the decision, in the secret-file crate.
    #[test]
    fn a_directory_owned_by_another_user_is_refused_when_run_as_root() {
        // SAFETY: `geteuid` takes no arguments and cannot fail.
        if unsafe { libc::geteuid() } != 0 {
            eprintln!("skipped: staging a foreign owner needs root");
            return;
        }
        const NOBODY: u32 = 65534;
        let directory = TestDirectory::new("foreign-owner");

        let theirs = directory_with_mode(&directory.0, "parent", 0o700);
        std::os::unix::fs::chown(&theirs, Some(NOBODY), None).unwrap();
        assert_eq!(
            load_or_create(&theirs.join("operator.credential")).err(),
            refused(UnsafeDirectoryReason::ParentOwner)
        );
        assert_eq!(fs::read_dir(&theirs).unwrap().count(), 0);

        let ours = directory_with_mode(&theirs, "ours", 0o700);
        assert_eq!(
            load_or_create(&ours.join("operator.credential")).err(),
            refused(UnsafeDirectoryReason::AncestorOwner)
        );
    }

    /// Writes part of the credential and then reports a full disk.
    struct DiskFull;

    impl PublicationSteps for DiskFull {
        fn write_durably(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
            file.write_all(&bytes[..bytes.len() / 2])?;
            Err(io::Error::from_raw_os_error(libc::ENOSPC))
        }
    }

    /// A filesystem that has no hard links.
    struct NoHardLinks;

    impl PublicationSteps for NoHardLinks {
        fn link(&self, _: &OwnedFd, _: &CString, _: &CString) -> io::Result<()> {
            Err(io::Error::from_raw_os_error(libc::EPERM))
        }
    }

    /// Lets a whole second creator finish just before the first one links.
    struct RivalWins {
        path: PathBuf,
        winner: RefCell<Option<Zeroizing<String>>>,
    }

    impl PublicationSteps for RivalWins {
        fn link(&self, parent: &OwnedFd, temporary: &CString, name: &CString) -> io::Result<()> {
            // Our file is finished, yet the final name is still absent.
            assert!(!self.path.exists());
            *self.winner.borrow_mut() = Some(load_or_create(&self.path).unwrap());
            SystemSteps.link(parent, temporary, name)
        }
    }

    #[test]
    fn a_fifo_at_the_final_name_is_refused_without_blocking() {
        let directory = TestDirectory::new("fifo");
        let path = directory.credential();
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let started = Instant::now();
        assert_eq!(
            load_or_create(&path).err(),
            Some(CredentialFileError::UnsafeFileType)
        );
        assert!(started.elapsed().as_secs() < 1);
    }

    /// Links our finished file, then swaps a different file in under the
    /// final name, as someone who can rename entries in the directory could.
    struct SwappedAfterLink {
        path: PathBuf,
    }

    impl PublicationSteps for SwappedAfterLink {
        fn link(&self, parent: &OwnedFd, temporary: &CString, name: &CString) -> io::Result<()> {
            SystemSteps.link(parent, temporary, name)?;
            fs::remove_file(&self.path)?;
            fs::write(&self.path, b"someone else's file")?;
            Ok(())
        }
    }

    #[test]
    fn a_final_name_that_is_not_our_file_fails_closed() {
        let directory = TestDirectory::new("swapped");
        let steps = SwappedAfterLink {
            path: directory.credential(),
        };
        assert_eq!(
            load_or_create_with(&directory.credential(), &steps).err(),
            Some(CredentialFileError::AccessFailed)
        );
        // The guard still removes our temporary name.
        assert_eq!(directory.entries(), ["operator.credential"]);
    }

    #[test]
    fn successful_creation_leaves_only_the_credential() {
        let directory = TestDirectory::new("clean");
        load_or_create(&directory.credential()).unwrap();
        assert_eq!(directory.entries(), ["operator.credential"]);
    }

    #[test]
    fn a_failed_write_leaves_nothing_and_a_retry_succeeds() {
        let directory = TestDirectory::new("disk-full");
        let path = directory.credential();
        assert_eq!(
            load_or_create_with(&path, &DiskFull).err(),
            Some(CredentialFileError::AccessFailed)
        );
        assert!(directory.entries().is_empty());
        load_or_create(&path).unwrap();
        assert_eq!(directory.entries(), ["operator.credential"]);
    }

    #[test]
    fn a_failed_link_leaves_nothing_and_does_not_fall_back() {
        let directory = TestDirectory::new("no-links");
        assert_eq!(
            load_or_create_with(&directory.credential(), &NoHardLinks).err(),
            Some(CredentialFileError::AccessFailed)
        );
        assert!(directory.entries().is_empty());
    }

    #[test]
    fn losing_the_link_race_returns_the_winners_credential() {
        let directory = TestDirectory::new("rival");
        let steps = RivalWins {
            path: directory.credential(),
            winner: RefCell::new(None),
        };
        let loaded = load_or_create_with(&directory.credential(), &steps).unwrap();
        let winner = steps.winner.borrow_mut().take().unwrap();
        assert_eq!(&*loaded, &*winner);
        assert_eq!(directory.entries(), ["operator.credential"]);
    }

    #[test]
    fn an_occupied_temporary_name_is_skipped_and_preserved() {
        let directory = TestDirectory::new("stale");
        let name = CString::new("operator.credential").unwrap();
        // Occupy a run of upcoming names; other tests share the counter.
        let next = TEMPORARY_SEQUENCE.load(Ordering::Relaxed);
        for sequence in next..next + 32 {
            let stale = temporary_name(&name, std::process::id(), sequence).unwrap();
            fs::write(directory.0.join(OsStr::from_bytes(stale.as_bytes())), b"").unwrap();
        }
        load_or_create(&directory.credential()).unwrap();
        assert_eq!(directory.entries().len(), 33);
    }

    #[test]
    fn a_leftover_mode_000_file_is_reported_at_once_and_preserved() {
        let directory = TestDirectory::new("leftover");
        let path = directory.credential();
        fs::write(&path, b"partial").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();

        // Holds for root, which can open the file, and for everyone else.
        let started = Instant::now();
        let result = load_or_create(&path);
        let elapsed = started.elapsed();

        assert_eq!(
            result.err(),
            Some(CredentialFileError::IncompletePublication)
        );
        assert!(elapsed.as_secs() < 1, "took {elapsed:?}");
        assert_eq!(
            CredentialFileError::IncompletePublication.to_string(),
            "chief credential: incomplete publication; remove the credential file and restart"
        );
        assert_eq!(directory.entries(), ["operator.credential"]);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0);
    }

    #[test]
    fn the_longest_legal_final_name_can_still_be_published() {
        let directory = TestDirectory::new("long");
        // 1 + 127 two-byte characters = 255 bytes, so truncation must respect UTF-8.
        let long = format!("c{}", "\u{e9}".repeat(127));
        load_or_create(&directory.0.join(&long)).unwrap();
        assert_eq!(directory.entries(), [long]);
    }
}
