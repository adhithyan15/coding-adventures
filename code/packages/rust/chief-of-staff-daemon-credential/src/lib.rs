//! Race-resistant owner-only local credential persistence for the D18 Chief daemon.

#![deny(missing_docs)]

use chief_of_staff_daemon_policy::{
    generate_local_credential, LocalAuthError, LocalBearerAuthorizer,
};
use coding_adventures_zeroize::Zeroizing;
use core::fmt::{self, Display, Formatter};
use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

const ENCODED_CREDENTIAL_BYTES: usize = 64;
// Unix gets the same bound from the shared walk in the secret-file crate.
#[cfg(windows)]
const MAX_PATH_BYTES: usize = 4096;

/// Stable, payload-blind credential-file failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialFileError {
    /// The supplied path was not a bounded absolute path with a regular final name.
    InvalidPath,
    /// The parent directory chain could not be opened without following links.
    ParentUnavailable,
    /// Unix: another user could change what is in the credential's directory,
    /// or could move that directory aside; see [`UnsafeDirectoryReason`].
    ///
    /// Nothing was read or created.
    UnsafeParentDirectory(UnsafeDirectoryReason),
    /// The credential file could not be opened, read, written, or synchronized.
    AccessFailed,
    /// The path resolved to a link, reparse point, directory, or other non-regular object.
    UnsafeFileType,
    /// The existing file is not owned by the current effective user.
    InsecureOwner,
    /// The existing file grants access beyond its owner.
    InsecurePermissions,
    /// The existing file was not exactly one canonical 64-byte lowercase-hex credential.
    InvalidCredential,
    /// The file at the final name has mode `000`: a previous creator stopped before finishing;
    /// remove the file and restart.
    ///
    /// Only older versions of this adapter created the final name before it was complete, so this
    /// is a leftover on disk and waiting cannot repair it. The adapter never removes or
    /// overwrites a file at the final name, which leaves that decision to the operator.
    IncompletePublication,
    /// The operating-system random source could not generate a fresh credential.
    RandomnessUnavailable,
}

/// Why the directories leading to the credential were refused.
///
/// The messages never include a path: the operator already knows the one they
/// configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsafeDirectoryReason {
    /// The credential's own directory belongs to neither this user nor root.
    ParentOwner,
    /// The credential's own directory is writable by group or others.
    ParentWritable,
    /// A directory above it belongs to neither this user nor root.
    AncestorOwner,
    /// A directory above it is writable by group or others and is not sticky.
    AncestorWritable,
}

impl Display for CredentialFileError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidPath => "chief credential: invalid path",
            Self::ParentUnavailable => "chief credential: parent unavailable",
            Self::UnsafeParentDirectory(reason) => match reason {
                UnsafeDirectoryReason::ParentOwner => {
                    "chief credential: the credential file's directory is owned by another user; \
                     it must be owned by the daemon's user or root"
                }
                UnsafeDirectoryReason::ParentWritable => {
                    "chief credential: the credential file's directory is writable by group or \
                     others; run chmod go-w on it"
                }
                UnsafeDirectoryReason::AncestorOwner => {
                    "chief credential: a directory above the credential file is owned by another \
                     user; every one must be owned by the daemon's user or root"
                }
                UnsafeDirectoryReason::AncestorWritable => {
                    "chief credential: a directory above the credential file is writable by group \
                     or others and not sticky; run chmod go-w on it"
                }
            },
            Self::AccessFailed => "chief credential: access failed",
            Self::UnsafeFileType => "chief credential: unsafe file type",
            Self::InsecureOwner => "chief credential: insecure owner",
            Self::InsecurePermissions => "chief credential: insecure permissions",
            Self::InvalidCredential => "chief credential: invalid credential",
            Self::IncompletePublication => {
                "chief credential: incomplete publication; remove the credential file and restart"
            }
            Self::RandomnessUnavailable => "chief credential: randomness unavailable",
        })
    }
}

impl std::error::Error for CredentialFileError {}

/// Load one existing owner-only credential, or create one under an absent file name.
///
/// The path must be absolute and its parent directory must already exist. The adapter never
/// overwrites an existing file. It rejects links and non-regular objects, validates existing
/// ownership and access controls before reading, caps the read at 65 bytes, and returns secret
/// material in a zeroizing allocation.
///
/// On Unix the directories are checked first. Every one from `/` to the
/// credential must be owned by the effective user or root and must not be
/// writable by group or others; a sticky directory above the credential's own
/// directory, such as `/tmp`, is the one exception. Windows does not yet check
/// who may change the directories.
///
/// On Unix a new credential is finished in a temporary file beside the final name and then
/// hard-linked into place, so the final name never holds a partial file. The parent's filesystem
/// must therefore support hard links.
pub fn load_or_create_credential(path: &Path) -> Result<Zeroizing<String>, CredentialFileError> {
    #[cfg(unix)]
    {
        unix::load_or_create(path)
    }
    #[cfg(windows)]
    {
        windows::load_or_create(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(CredentialFileError::AccessFailed)
    }
}

fn fresh_credential() -> Result<Zeroizing<String>, CredentialFileError> {
    generate_local_credential().map_err(|error| match error {
        LocalAuthError::RandomnessUnavailable => CredentialFileError::RandomnessUnavailable,
        LocalAuthError::InvalidCredentialEncoding | LocalAuthError::AuthenticationFailed => {
            CredentialFileError::InvalidCredential
        }
    })
}

fn validate_credential(bytes: &[u8]) -> Result<Zeroizing<String>, CredentialFileError> {
    if bytes.len() != ENCODED_CREDENTIAL_BYTES {
        return Err(CredentialFileError::InvalidCredential);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| CredentialFileError::InvalidCredential)?;
    LocalBearerAuthorizer::new(text).map_err(|_| CredentialFileError::InvalidCredential)?;
    Ok(Zeroizing::new(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A per-process counter for temporary names. Tests run in parallel, and
    /// the clock is coarse (microseconds on macOS, 100 ns on Windows), so two
    /// of them can read the same time: process id and clock alone can name one
    /// path twice. The counter makes every name in this process distinct; the
    /// time keeps names distinct across runs that reuse a pid.
    fn unique_suffix() -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Create a directory only its owner can use, whatever the umask: the
    /// loader refuses one that group or others can write.
    ///
    /// Only Unix has a mode to set, so the builder is changed only there:
    /// on Windows a `mut` binding would be unused, which `-D warnings`
    /// rejects.
    fn create_private_dir(path: &Path) {
        #[cfg(unix)]
        let builder = {
            let mut builder = fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        builder.create(path).unwrap();
    }

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let temporary_root = fs::canonicalize(std::env::temp_dir()).unwrap();
            let path = temporary_root.join(format!(
                "chief-credential-{label}-{}-{}-{nonce}",
                std::process::id(),
                unique_suffix()
            ));
            create_private_dir(&path);
            Self(path)
        }

        fn credential(&self) -> PathBuf {
            self.0.join("operator.credential")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn creates_once_then_loads_the_identical_canonical_credential() {
        let directory = TestDirectory::new("round-trip");
        let path = directory.credential();
        let first = load_or_create_credential(&path).unwrap();
        let second = load_or_create_credential(&path).unwrap();
        assert_eq!(&*first, &*second);
        assert_eq!(fs::read(&path).unwrap(), first.as_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn concurrent_creators_converge_without_overwrite() {
        let directory = TestDirectory::new("race");
        let path = Arc::new(directory.credential());
        let barrier = Arc::new(Barrier::new(8));
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let path = Arc::clone(&path);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    load_or_create_credential(&path).unwrap().to_string()
                })
            })
            .collect();
        let credentials: Vec<_> = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect();
        assert!(credentials
            .iter()
            .all(|credential| credential == &credentials[0]));
    }

    #[test]
    fn invalid_existing_content_is_preserved_and_rejected() {
        let directory = TestDirectory::new("invalid");
        let path = directory.credential();
        load_or_create_credential(&path).unwrap();
        fs::write(&path, b"not-a-credential").unwrap();
        assert!(matches!(
            load_or_create_credential(&path),
            Err(CredentialFileError::InvalidCredential)
        ));
        assert_eq!(fs::read(path).unwrap(), b"not-a-credential");
    }

    #[test]
    fn missing_parent_and_relative_paths_fail_closed() {
        let directory = TestDirectory::new("paths");
        assert!(matches!(
            load_or_create_credential(Path::new("relative.credential")),
            Err(CredentialFileError::InvalidPath)
        ));
        assert!(matches!(
            load_or_create_credential(&directory.0.join("missing/credential")),
            Err(CredentialFileError::ParentUnavailable)
        ));
    }

    #[test]
    fn errors_are_stable_and_payload_blind() {
        let expected = [
            (
                CredentialFileError::InvalidPath,
                "chief credential: invalid path",
            ),
            (
                CredentialFileError::ParentUnavailable,
                "chief credential: parent unavailable",
            ),
            (
                CredentialFileError::AccessFailed,
                "chief credential: access failed",
            ),
            (
                CredentialFileError::UnsafeFileType,
                "chief credential: unsafe file type",
            ),
            (
                CredentialFileError::InsecureOwner,
                "chief credential: insecure owner",
            ),
            (
                CredentialFileError::InsecurePermissions,
                "chief credential: insecure permissions",
            ),
            (
                CredentialFileError::InvalidCredential,
                "chief credential: invalid credential",
            ),
            (
                CredentialFileError::RandomnessUnavailable,
                "chief credential: randomness unavailable",
            ),
        ];
        for (error, message) in expected {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn directory_refusals_name_the_problem_and_the_fix() {
        let expected = [
            (
                UnsafeDirectoryReason::ParentOwner,
                "chief credential: the credential file's directory is owned by another user; \
                 it must be owned by the daemon's user or root",
            ),
            (
                UnsafeDirectoryReason::ParentWritable,
                "chief credential: the credential file's directory is writable by group or \
                 others; run chmod go-w on it",
            ),
            (
                UnsafeDirectoryReason::AncestorOwner,
                "chief credential: a directory above the credential file is owned by another \
                 user; every one must be owned by the daemon's user or root",
            ),
            (
                UnsafeDirectoryReason::AncestorWritable,
                "chief credential: a directory above the credential file is writable by group \
                 or others and not sticky; run chmod go-w on it",
            ),
        ];
        for (reason, message) in expected {
            let error = CredentialFileError::UnsafeParentDirectory(reason);
            assert_eq!(error.to_string(), message);
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_directories_and_broad_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let directory = TestDirectory::new("unsafe");
        let target = directory.0.join("target");
        fs::write(
            &target,
            b"0000000000000000000000000000000000000000000000000000000000000000",
        )
        .unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

        let link = directory.credential();
        symlink(&target, &link).unwrap();
        assert!(matches!(
            load_or_create_credential(&link),
            Err(CredentialFileError::UnsafeFileType)
        ));
        fs::remove_file(&link).unwrap();

        fs::create_dir(&link).unwrap();
        assert!(matches!(
            load_or_create_credential(&link),
            Err(CredentialFileError::UnsafeFileType)
        ));
        fs::remove_dir(&link).unwrap();

        fs::copy(&target, &link).unwrap();
        fs::set_permissions(&link, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(matches!(
            load_or_create_credential(&link),
            Err(CredentialFileError::InsecurePermissions)
        ));

        let real_parent = directory.0.join("real-parent");
        let linked_parent = directory.0.join("linked-parent");
        create_private_dir(&real_parent);
        symlink(&real_parent, &linked_parent).unwrap();
        assert!(matches!(
            load_or_create_credential(&linked_parent.join("credential")),
            Err(CredentialFileError::ParentUnavailable)
        ));
    }
}
