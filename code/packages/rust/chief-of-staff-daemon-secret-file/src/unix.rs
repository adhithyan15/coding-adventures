use super::{
    DirectoryFault, DirectoryPlace, ProtectedParentError, SecretFileError, MAX_PATH_BYTES,
};
use coding_adventures_zeroize::Zeroizing;
use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

pub(super) fn read(
    path: &Path,
    expected_length: usize,
) -> Result<Zeroizing<Vec<u8>>, SecretFileError> {
    let file = open(path)?;
    read_exact_bounded(file, expected_length)
}

/// Open and verify, without reading: what a supervisor hands a broker.
pub(super) fn open(path: &Path) -> Result<File, SecretFileError> {
    let (parent, name) = open_parent(path)?;
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if raw < 0 {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ELOOP) => Err(SecretFileError::UnsafeFileType),
            _ => Err(SecretFileError::AccessFailed),
        };
    }
    let file = File::from(unsafe { OwnedFd::from_raw_fd(raw) });
    verify_file(&file)?;
    Ok(file)
}

/// Open public material (see [`super::open_public_material`]): the same walk
/// as [`open`], with every directory held to [`check_public`] on the way.
pub(super) fn open_public(path: &Path) -> Result<File, SecretFileError> {
    let euid = unsafe { libc::geteuid() };
    let (parent, name) = walk_to_parent(path, |directory, place| {
        check_public(&fstat(directory.as_raw_fd())?, euid, place)
    })?;
    // O_NONBLOCK: a FIFO in the file's place must not stall the daemon.
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if raw < 0 {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ELOOP) => Err(SecretFileError::UnsafeFileType),
            _ => Err(SecretFileError::AccessFailed),
        };
    }
    let file = File::from(unsafe { OwnedFd::from_raw_fd(raw) });
    let stat = fstat(file.as_raw_fd())?;
    if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
        return Err(SecretFileError::UnsafeFileType);
    }
    check_public(&stat, euid, Place::File)?;
    Ok(file)
}

/// Where an object sits on the path to a piece of public material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// A directory above the one holding the file.
    Ancestor,
    /// The directory holding the file.
    Parent,
    /// The file itself.
    File,
}

/// Can anyone but `euid` or root change this object? If so, how.
///
/// This one decision is the whole policy, for public material
/// ([`open_public`]) and for protected directories ([`open_protected_parent`]).
///
/// An owner can always `chmod` their own object, so a foreign owner is
/// refused whatever the mode says. Group or other write is refused too,
/// except on a sticky directory above the parent: there the next entry down
/// is itself checked to be ours or root's, and sticky stops everyone else
/// renaming or removing it.
///
/// | owner        | group/other write | sticky ancestor | verdict          |
/// |--------------|-------------------|-----------------|------------------|
/// | someone else | any               | any             | `ForeignOwner`   |
/// | us or root   | no                | any             | accepted         |
/// | us or root   | yes               | yes             | accepted         |
/// | us or root   | yes               | no              | `WritableByOthers` |
fn fault(stat: &libc::stat, euid: libc::uid_t, place: Place) -> Option<DirectoryFault> {
    if stat.st_uid != euid && stat.st_uid != 0 {
        return Some(DirectoryFault::ForeignOwner);
    }
    let sticky_ancestor = place == Place::Ancestor && stat.st_mode & libc::S_ISVTX != 0;
    if stat.st_mode & 0o022 != 0 && !sticky_ancestor {
        return Some(DirectoryFault::WritableByOthers);
    }
    None
}

/// [`fault`], as the error the public-material loader reports.
fn check_public(stat: &libc::stat, euid: libc::uid_t, place: Place) -> Result<(), SecretFileError> {
    match fault(stat, euid, place) {
        None => Ok(()),
        Some(DirectoryFault::ForeignOwner) => Err(SecretFileError::InsecureOwner),
        Some(DirectoryFault::WritableByOthers) => Err(SecretFileError::InsecurePermissions),
    }
}

/// See [`super::open_protected_parent`]: the public-material walk, stopping at
/// the parent directory and saying which directory rule failed.
pub(super) fn open_protected_parent(
    path: &Path,
) -> Result<(OwnedFd, CString), ProtectedParentError> {
    let euid = unsafe { libc::geteuid() };
    walk_to_parent(path, |directory, place| {
        let stat = fstat(directory.as_raw_fd())?;
        match fault(&stat, euid, place) {
            None => Ok(()),
            Some(fault) => Err(ProtectedParentError::UnsafeDirectory {
                place: match place {
                    Place::Parent => DirectoryPlace::Parent,
                    // The walk only ever shows directories.
                    Place::Ancestor | Place::File => DirectoryPlace::Ancestor,
                },
                fault,
            }),
        }
    })
}

fn fstat(descriptor: libc::c_int) -> Result<libc::stat, SecretFileError> {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstat(descriptor, stat.as_mut_ptr()) } != 0 {
        return Err(SecretFileError::AccessFailed);
    }
    // SAFETY: a successful `fstat` initialised the whole structure.
    Ok(unsafe { stat.assume_init() })
}

/// Verify an already-open secret file and read it from offset 0.
///
/// `pread` rather than `read`: the descriptor may share its open file
/// description, and so its offset, with the process that opened it. Reading
/// at an explicit offset neither depends on nor moves that shared offset.
pub(super) fn read_from(
    file: &File,
    expected_length: usize,
) -> Result<Zeroizing<Vec<u8>>, SecretFileError> {
    use std::os::unix::fs::FileExt;
    verify_file(file)?;
    // One byte more than expected, to detect a longer file.
    let mut bytes = Zeroizing::new(vec![0u8; expected_length + 1]);
    let mut filled = 0;
    while filled < bytes.len() {
        match file.read_at(&mut bytes[filled..], filled as u64) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(SecretFileError::AccessFailed),
        }
    }
    if filled != expected_length {
        return Err(SecretFileError::InvalidLength);
    }
    bytes.truncate(expected_length);
    Ok(bytes)
}

/// Open `path` as a directory without following any link on the way, and
/// check it is owner-only.
pub(super) fn check_directory(path: &Path) -> Result<(), SecretFileError> {
    let (parent, name) = open_parent(path)?;
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    let directory = match owned_fd(raw) {
        Ok(directory) => directory,
        Err(()) => {
            return match std::io::Error::last_os_error().raw_os_error() {
                Some(libc::ELOOP | libc::ENOTDIR) => Err(SecretFileError::UnsafeFileType),
                _ => Err(SecretFileError::AccessFailed),
            }
        }
    };
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstat(directory.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(SecretFileError::AccessFailed);
    }
    let stat = unsafe { stat.assume_init() };
    if stat.st_mode & libc::S_IFMT != libc::S_IFDIR {
        return Err(SecretFileError::UnsafeFileType);
    }
    if stat.st_uid != unsafe { libc::geteuid() } {
        return Err(SecretFileError::InsecureOwner);
    }
    if stat.st_mode & 0o077 != 0 {
        return Err(SecretFileError::InsecurePermissions);
    }
    Ok(())
}

pub(super) fn effective_user_id() -> u32 {
    // SAFETY: `geteuid` takes no arguments, touches no memory and cannot fail.
    unsafe { libc::geteuid() }
}

pub(super) fn no_follow_flag() -> i32 {
    libc::O_NOFOLLOW
}

pub(super) fn open_without_following(path: &Path, directory: bool) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let kind = if directory { libc::O_DIRECTORY } else { 0 };
    std::fs::OpenOptions::new()
        .read(true)
        // `O_CLOEXEC` is what std already sets.
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | kind)
        .open(path)
}

/// The parent directory of `path`, reached without following any link, and
/// the final name in it. Owner-only loaders judge the final object alone.
fn open_parent(path: &Path) -> Result<(OwnedFd, CString), SecretFileError> {
    walk_to_parent(path, |_, _| Ok(()))
}

/// [`open_parent`], showing every directory opened on the way (`/` first,
/// the parent last) to `check`, which may refuse it with its own kind of error.
fn walk_to_parent<E: From<SecretFileError>>(
    path: &Path,
    check: impl Fn(&OwnedFd, Place) -> Result<(), E>,
) -> Result<(OwnedFd, CString), E> {
    if !path.is_absolute() || path.as_os_str().as_bytes().len() > MAX_PATH_BYTES {
        return Err(SecretFileError::InvalidPath.into());
    }
    let components: Vec<_> = path.components().collect();
    if components.len() < 2 || components[0] != Component::RootDir {
        return Err(SecretFileError::InvalidPath.into());
    }
    let name = match components.last() {
        Some(Component::Normal(name)) => c_string(name)?,
        _ => return Err(SecretFileError::InvalidPath.into()),
    };
    let root = unsafe {
        libc::open(
            c"/".as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    let mut directory = owned_fd(root).map_err(|_| SecretFileError::ParentUnavailable)?;
    let parents = &components[1..components.len() - 1];
    let place = |depth: usize| {
        if depth == parents.len() {
            Place::Parent
        } else {
            Place::Ancestor
        }
    };
    check(&directory, place(0))?;
    for (index, component) in parents.iter().enumerate() {
        let Component::Normal(part) = component else {
            return Err(SecretFileError::InvalidPath.into());
        };
        let part = c_string(part)?;
        let next = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                part.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        directory = owned_fd(next).map_err(|_| SecretFileError::ParentUnavailable)?;
        check(&directory, place(index + 1))?;
    }
    Ok((directory, name))
}

fn c_string(value: &OsStr) -> Result<CString, SecretFileError> {
    CString::new(value.as_bytes()).map_err(|_| SecretFileError::InvalidPath)
}

fn owned_fd(raw: libc::c_int) -> Result<OwnedFd, ()> {
    if raw < 0 {
        Err(())
    } else {
        Ok(unsafe { OwnedFd::from_raw_fd(raw) })
    }
}

fn verify_file(file: &File) -> Result<(), SecretFileError> {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstat(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(SecretFileError::AccessFailed);
    }
    let stat = unsafe { stat.assume_init() };
    if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
        return Err(SecretFileError::UnsafeFileType);
    }
    if stat.st_uid != unsafe { libc::geteuid() } {
        return Err(SecretFileError::InsecureOwner);
    }
    if stat.st_mode & 0o077 != 0 || stat.st_mode & 0o400 == 0 {
        return Err(SecretFileError::InsecurePermissions);
    }
    Ok(())
}

fn read_exact_bounded(
    file: File,
    expected_length: usize,
) -> Result<Zeroizing<Vec<u8>>, SecretFileError> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(expected_length + 1));
    file.take((expected_length + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| SecretFileError::AccessFailed)?;
    if bytes.len() != expected_length {
        return Err(SecretFileError::InvalidLength);
    }
    Ok(bytes)
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn write_test_secret(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    // Created new and 0600 in one step, as the Windows writer is: never
    // briefly readable, never through a link, never over an existing file.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
    file.sync_all().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A foreign owner cannot be staged without root, so the owner rule is
    /// tested on the decision itself.
    #[test]
    fn only_the_user_or_root_may_own_public_material() {
        // SAFETY: `stat` is plain integers, for which zero is a value.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        stat.st_mode = libc::S_IFREG | 0o644;
        for place in [Place::Ancestor, Place::Parent, Place::File] {
            for owner in [1000, 0] {
                stat.st_uid = owner;
                assert_eq!(check_public(&stat, 1000, place), Ok(()));
            }
            stat.st_uid = 1001;
            assert_eq!(
                check_public(&stat, 1000, place),
                Err(SecretFileError::InsecureOwner)
            );
        }
    }

    #[test]
    fn group_or_other_write_is_tolerated_only_on_a_sticky_ancestor() {
        // SAFETY: `stat` is plain integers, for which zero is a value.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        stat.st_uid = 1000;
        for writable in [0o020, 0o002, 0o022] {
            for sticky in [0, libc::S_ISVTX] {
                stat.st_mode = libc::S_IFDIR | 0o755 | writable | sticky;
                let refused = Some(DirectoryFault::WritableByOthers);
                assert_eq!(fault(&stat, 1000, Place::Parent), refused);
                assert_eq!(
                    fault(&stat, 1000, Place::Ancestor),
                    if sticky == 0 { refused } else { None }
                );
            }
        }
    }
}
