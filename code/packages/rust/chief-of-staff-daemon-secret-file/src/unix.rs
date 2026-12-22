use super::{SecretFileError, MAX_PATH_BYTES};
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

fn open_parent(path: &Path) -> Result<(OwnedFd, CString), SecretFileError> {
    if !path.is_absolute() || path.as_os_str().as_bytes().len() > MAX_PATH_BYTES {
        return Err(SecretFileError::InvalidPath);
    }
    let components: Vec<_> = path.components().collect();
    if components.len() < 2 || components[0] != Component::RootDir {
        return Err(SecretFileError::InvalidPath);
    }
    let name = match components.last() {
        Some(Component::Normal(name)) => c_string(name)?,
        _ => return Err(SecretFileError::InvalidPath),
    };
    let root = unsafe {
        libc::open(
            c"/".as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    let mut directory = owned_fd(root).map_err(|_| SecretFileError::ParentUnavailable)?;
    for component in &components[1..components.len() - 1] {
        let Component::Normal(part) = component else {
            return Err(SecretFileError::InvalidPath);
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
