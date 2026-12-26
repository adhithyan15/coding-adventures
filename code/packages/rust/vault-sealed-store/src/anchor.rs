//! # The freshness anchor (VLT01 F11, P1.20b)
//!
//! The freshness index (F1) remembers what the vault last wrote, but it lives
//! in the same directory as the records. Someone who can write that
//! directory can put back an *old* index together with an *old* record it
//! pins, and every file involved is authentic (F10).
//!
//! An anchor is the one fact kept somewhere else: for each namespace, the
//! highest index epoch the vault has written. Every index write advances the
//! epoch, so an index older than the anchor is an old copy put back, and an
//! absent index the anchor remembers was deleted.
//!
//! ```text
//!   storage directory (attacker may write)     anchor directory (owner only)
//!   ─────────────────────────────────────      ──────────────────────────────
//!   __vault__/freshness/chief-secrets          6368696566...  "41\n"
//!       epoch 37  ← put back by someone   ✗    37 < 41: Tamper
//! ```
//!
//! The anchor is trusted because of **where** it is, not because of
//! cryptography. A MAC would not help: an old copy of a MAC'd anchor is just
//! as valid as the current one.
//!
//! "Where" only means something if nobody else can write there. So on Unix
//! the directory, and every file read from it, must be **owned by the
//! effective user and not writable by group or others**, and must not be
//! reached through a symlink of its own name. A mode check alone would
//! accept another user's `0755` directory, holding whatever old epoch they
//! like.
//!
//! It also remembers **which vault** it belongs to (F12, P1.20d). Epochs
//! only order one vault's history. After a reset, a new vault starts again
//! from epoch 1, so the anchor has to know the history it holds is the new
//! vault's, and that an old vault put back in its place is not.

#[cfg(unix)]
use chief_of_staff_daemon_secret_file::{
    effective_user_id, no_follow_flag, open_without_following,
};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// Where a sealed store keeps the epochs it must never go below.
///
/// `load` returns the highest epoch recorded for a namespace, or `None` if
/// none was ever recorded. `advance` records an epoch and never lowers the
/// stored value. Both report failures as an [`AnchorError`], never by
/// pretending the anchor is absent: an anchor that cannot be read must not
/// quietly disable the check it exists for.
pub trait FreshnessAnchor: Send + Sync {
    /// The highest epoch recorded for `namespace`.
    fn load(&self, namespace: &str) -> Result<Option<u64>, AnchorError>;
    /// Record `epoch` for `namespace`, unless a higher one is already there.
    fn advance(&self, namespace: &str, epoch: u64) -> Result<(), AnchorError>;
    /// The vault this anchor's epochs belong to (F12), if one is recorded.
    fn vault_id(&self) -> Result<Option<[u8; VAULT_ID_BYTES]>, AnchorError>;
    /// Record `id` as this anchor's vault.
    ///
    /// With `reset`, `id` is recorded and then every epoch is forgotten:
    /// `init` calls this before it writes a new vault's manifest, because
    /// the new vault's history starts again from nothing. The id goes first,
    /// so a failure part-way never leaves the old id with no epochs. Without `reset`, this only adopts `id`
    /// into an anchor that records no vault yet, and refuses
    /// ([`AnchorError::Invalid`]) if it records a different one.
    fn bind_vault(&self, id: &[u8; VAULT_ID_BYTES], reset: bool) -> Result<(), AnchorError>;
}

/// The length of a vault id (F12): 16 random bytes.
pub const VAULT_ID_BYTES: usize = 16;

/// Why an anchor could not be read or written. Carries no paths and no
/// content, because it ends up in errors that may be logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorError {
    /// The filesystem refused (permissions, I/O, a full disk).
    Io,
    /// An anchor file exists but is not exactly a canonical epoch, or is not
    /// a regular file.
    Invalid,
    /// The anchor directory is a symlink, is owned by someone else, or is
    /// writable by group or others, so it cannot be trusted to be outside the
    /// attacker's reach.
    InsecureDirectory,
    /// An epoch or vault id file is owned by someone else, or is writable by
    /// group or others, so someone else could have chosen what it says.
    InsecureFile,
}

impl std::fmt::Display for AnchorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Io => "freshness anchor: filesystem error",
            Self::Invalid => "freshness anchor: invalid anchor file",
            Self::InsecureDirectory => "freshness anchor: directory is not private to this user",
            Self::InsecureFile => "freshness anchor: file is not private to this user",
        })
    }
}

impl std::error::Error for AnchorError {}

/// The longest valid anchor file: `u64::MAX` is 20 digits, plus a newline.
const MAX_ANCHOR_BYTES: u64 = 21;

/// One file per namespace in an owner-only directory.
///
/// - File name: the namespace, hex-encoded, so no namespace can name a path.
/// - Content: the epoch in decimal, then `\n`. Nothing else is accepted: no
///   leading zeros, no sign, no whitespace.
/// - Writes: a temporary file in the same directory, synced, then renamed
///   over the old one, so a reader sees either the old epoch or the new one.
///
/// One file per namespace means two processes writing *different*
/// namespaces of one store never touch the same file.
pub struct FileFreshnessAnchor {
    directory: PathBuf,
    /// Serializes this instance's own read-modify-write. Other instances and
    /// other processes are excluded by the OS lock in `advance`.
    lock: Mutex<()>,
}

/// Where the vault id lives (F12). Not hex, so it cannot be an epoch file.
const VAULT_ID_FILE: &str = "vault-id";

/// The vault id file's exact size: 32 hex digits and a newline.
const VAULT_ID_FILE_BYTES: u64 = 2 * VAULT_ID_BYTES as u64 + 1;

/// The lock file every `advance` holds exclusively. Two writers that each
/// read 4 and then wrote 6 and 5 would otherwise leave the anchor at 5,
/// below an index at 6.
const LOCK_FILE: &str = ".lock";

/// Makes temporary file names unique within this process.
static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

impl FileFreshnessAnchor {
    /// Open (creating if needed) the anchor directory.
    ///
    /// On Unix the directory is created `0700`. An existing one that is a
    /// symlink, belongs to another user, or is writable by group or others is
    /// refused: such an anchor would sit inside the attacker's reach, and an
    /// anchor anyone can lower is worse than none because it reads as
    /// protection.
    ///
    /// This does not check the directory's parent or anything above it.
    /// Whoever can write the parent can rename the anchor away, so the caller
    /// must keep it in a directory only the owner can write, under ancestors
    /// that others cannot write. Every vault opener in the Chief daemon checks
    /// the parent (the KEK's directory); none checks the ancestors.
    pub fn open(directory: impl Into<PathBuf>) -> Result<Self, AnchorError> {
        let directory = directory.into();
        match fs::symlink_metadata(&directory) {
            Ok(metadata) => {
                // A link says where to look, and whoever made it chose that.
                if metadata.file_type().is_symlink() {
                    return Err(AnchorError::InsecureDirectory);
                }
                if !metadata.is_dir() {
                    return Err(AnchorError::Invalid);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                create_private_dir(&directory)?;
            }
            Err(_) => return Err(AnchorError::Io),
        }
        check_private_dir(&directory)?;
        Ok(Self {
            directory,
            lock: Mutex::new(()),
        })
    }

    fn path_for(&self, namespace: &str) -> PathBuf {
        let mut name = String::with_capacity(namespace.len() * 2);
        for byte in namespace.as_bytes() {
            name.push_str(&format!("{byte:02x}"));
        }
        self.directory.join(name)
    }

    fn read(path: &Path) -> Result<Option<u64>, AnchorError> {
        match read_private_file(path, MAX_ANCHOR_BYTES)? {
            Some(bytes) => parse_epoch(&bytes).map(Some).ok_or(AnchorError::Invalid),
            None => Ok(None),
        }
    }
}

impl FileFreshnessAnchor {
    /// Take the in-process mutex and the OS lock, in that order, for one
    /// read-modify-write. Both are released when the returned guards drop.
    fn exclusive(&self) -> Result<(std::sync::MutexGuard<'_, ()>, File), AnchorError> {
        let guard = self.lock.lock().map_err(|_| AnchorError::Io)?;
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).write(true);
        // A link here would have us create, and lock, a file somewhere else.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(no_follow_flag());
        }
        let lock = options
            .open(self.directory.join(LOCK_FILE))
            .map_err(|_| AnchorError::Io)?;
        lock.lock().map_err(|_| AnchorError::Io)?;
        Ok((guard, lock))
    }

    /// Replace `path` with `content`: a temporary file in the same
    /// directory, synced, renamed into place, then the directory synced.
    fn replace(&self, path: &Path, content: &[u8]) -> Result<(), AnchorError> {
        let temporary = self.directory.join(format!(
            ".tmp-{}-{}",
            std::process::id(),
            NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
        ));
        let written = (|| {
            let mut file = create_private_file(&temporary)?;
            file.write_all(content)?;
            file.sync_all()?;
            fs::rename(&temporary, path)?;
            sync_dir(&self.directory)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(AnchorError::Io);
        }
        Ok(())
    }

    fn read_vault_id(&self) -> Result<Option<[u8; VAULT_ID_BYTES]>, AnchorError> {
        let path = self.directory.join(VAULT_ID_FILE);
        match read_private_file(&path, VAULT_ID_FILE_BYTES)? {
            Some(bytes) => parse_vault_id(&bytes).map(Some).ok_or(AnchorError::Invalid),
            None => Ok(None),
        }
    }

    /// Delete every epoch file: the names that are non-empty lowercase hex.
    /// `.lock`, `vault-id` and temporary files are not hex, so they stay.
    fn forget_epochs(&self) -> Result<(), AnchorError> {
        for entry in fs::read_dir(&self.directory).map_err(|_| AnchorError::Io)? {
            let entry = entry.map_err(|_| AnchorError::Io)?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let is_epoch_file = !name.is_empty()
                && name.len() % 2 == 0
                && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if is_epoch_file {
                fs::remove_file(entry.path()).map_err(|_| AnchorError::Io)?;
            }
        }
        sync_dir(&self.directory).map_err(|_| AnchorError::Io)
    }
}

/// `32 lowercase hex digits "\n"`, and nothing else.
fn parse_vault_id(bytes: &[u8]) -> Option<[u8; VAULT_ID_BYTES]> {
    let digits = bytes.strip_suffix(b"\n")?;
    if digits.len() != 2 * VAULT_ID_BYTES {
        return None;
    }
    let mut id = [0u8; VAULT_ID_BYTES];
    for (slot, pair) in id.iter_mut().zip(digits.chunks(2)) {
        let nibble = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        *slot = nibble(pair[0])? << 4 | nibble(pair[1])?;
    }
    Some(id)
}

fn format_vault_id(id: &[u8; VAULT_ID_BYTES]) -> String {
    let mut text: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    text.push('\n');
    text
}

/// `digits "\n"`, canonical: `0`, or no leading zero.
fn parse_epoch(bytes: &[u8]) -> Option<u64> {
    let digits = bytes.strip_suffix(b"\n")?;
    if digits.is_empty()
        || !digits.iter().all(u8::is_ascii_digit)
        || (digits.len() > 1 && digits[0] == b'0')
    {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

impl FreshnessAnchor for FileFreshnessAnchor {
    fn load(&self, namespace: &str) -> Result<Option<u64>, AnchorError> {
        Self::read(&self.path_for(namespace))
    }

    fn advance(&self, namespace: &str, epoch: u64) -> Result<(), AnchorError> {
        // Held across read, compare and rename.
        let _locks = self.exclusive()?;
        let path = self.path_for(namespace);
        if Self::read(&path)?.is_some_and(|current| current >= epoch) {
            return Ok(());
        }
        self.replace(&path, format!("{epoch}\n").as_bytes())
    }

    fn vault_id(&self) -> Result<Option<[u8; VAULT_ID_BYTES]>, AnchorError> {
        self.read_vault_id()
    }

    fn bind_vault(&self, id: &[u8; VAULT_ID_BYTES], reset: bool) -> Result<(), AnchorError> {
        let _locks = self.exclusive()?;
        if !reset {
            match self.read_vault_id()? {
                Some(existing) if existing == *id => return Ok(()),
                Some(_) => return Err(AnchorError::Invalid),
                None => {}
            }
        }
        self.replace(
            &self.directory.join(VAULT_ID_FILE),
            format_vault_id(id).as_bytes(),
        )?;
        if reset {
            // The new id first, then the epochs. A failure in between leaves
            // the new id over the old vault's epochs, with no manifest yet
            // (`init` writes it only after this returns), so the next `init`
            // resets again, and the old vault put back meanwhile is refused
            // because its id differs. The other order would leave the *old*
            // id with *no* epochs: the old vault put back would then match,
            // with nothing to hold its indexes to.
            self.forget_epochs()?;
        }
        Ok(())
    }
}

#[cfg(unix)]
fn create_private_dir(path: &Path) -> Result<(), AnchorError> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|_| AnchorError::Io)
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> Result<(), AnchorError> {
    fs::create_dir(path).map_err(|_| AnchorError::Io)
}

/// Whether something with this owner and mode can be trusted to hold only
/// what the effective user put there. Read access for others is harmless:
/// epochs and vault ids are not secrets. Write access is not.
#[cfg(unix)]
fn is_private(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.uid() == effective_user_id() && metadata.mode() & 0o022 == 0
}

/// Check the directory through an open handle that did not follow a link, so
/// the object inspected is the one the name really is.
///
/// Later operations use the path again rather than this handle. That is sound
/// only while the parent is private (see `open`), and each file read is
/// checked again on its own handle.
#[cfg(unix)]
fn check_private_dir(path: &Path) -> Result<(), AnchorError> {
    // `open` has already refused links and non-directories by name; a failure
    // here means the name changed under us, or cannot be opened at all.
    let directory = open_without_following(path, true).map_err(|_| AnchorError::Io)?;
    let metadata = directory.metadata().map_err(|_| AnchorError::Io)?;
    if !is_private(&metadata) {
        return Err(AnchorError::InsecureDirectory);
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_private_dir(_path: &Path) -> Result<(), AnchorError> {
    // Owners, modes and Windows ACLs are not inspected here. The directory
    // sits next to the owner-only KEK file, and every vault opener in the
    // Chief daemon checks that parent directory's ACL before opening.
    Ok(())
}

/// Read at most `limit + 1` bytes of an anchor file, or `None` if there is
/// none. The extra byte lets the parser see that a file is too long.
///
/// The type, owner and mode come from the handle the bytes are read from.
#[cfg(unix)]
fn read_private_file(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, AnchorError> {
    let file = match open_without_following(path, false) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        // A symlink fails the open (`ELOOP`). Name it for what it is.
        Err(_) => {
            return Err(match fs::symlink_metadata(path) {
                Ok(metadata) if !metadata.file_type().is_file() => AnchorError::Invalid,
                _ => AnchorError::Io,
            })
        }
    };
    let metadata = file.metadata().map_err(|_| AnchorError::Io)?;
    if !metadata.file_type().is_file() {
        return Err(AnchorError::Invalid);
    }
    if !is_private(&metadata) {
        return Err(AnchorError::InsecureFile);
    }
    read_bounded(file, limit).map(Some)
}

#[cfg(not(unix))]
fn read_private_file(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, AnchorError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(AnchorError::Io),
    };
    if !metadata.file_type().is_file() {
        return Err(AnchorError::Invalid);
    }
    let file = File::open(path).map_err(|_| AnchorError::Io)?;
    read_bounded(file, limit).map(Some)
}

fn read_bounded(file: File, limit: u64) -> Result<Vec<u8>, AnchorError> {
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| AnchorError::Io)?;
    Ok(bytes)
}

#[cfg(unix)]
fn create_private_file(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn create_private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
fn sync_dir(path: &Path) -> std::io::Result<()> {
    // The rename is durable only once the directory entry is.
    File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "vault-anchor-{label}-{}-{}",
                std::process::id(),
                NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn epochs_round_trip_and_never_go_down() {
        let dir = TempDir::new("monotonic");
        // `open` creates only the anchor directory itself, never missing
        // parents: a typo in a path should fail, not build a tree.
        assert_eq!(
            FileFreshnessAnchor::open(dir.0.join("a")).err(),
            Some(AnchorError::Io)
        );
        fs::create_dir(&dir.0).unwrap();
        let anchor = FileFreshnessAnchor::open(dir.0.join("a")).unwrap();
        assert_eq!(anchor.load("ns/x").unwrap(), None);
        anchor.advance("ns/x", 0).unwrap();
        assert_eq!(anchor.load("ns/x").unwrap(), Some(0));
        anchor.advance("ns/x", 7).unwrap();
        anchor.advance("ns/x", 3).unwrap();
        assert_eq!(anchor.load("ns/x").unwrap(), Some(7));
        anchor.advance("ns/x", u64::MAX).unwrap();
        assert_eq!(anchor.load("ns/x").unwrap(), Some(u64::MAX));
        // Namespaces do not share a file.
        assert_eq!(anchor.load("ns").unwrap(), None);
        // A fresh handle sees the same state.
        let again = FileFreshnessAnchor::open(dir.0.join("a")).unwrap();
        assert_eq!(again.load("ns/x").unwrap(), Some(u64::MAX));
    }

    #[test]
    fn concurrent_writers_never_lower_the_anchor() {
        // Separate instances, as separate processes would be. Each thread
        // advances its own increasing sequence, and the anchor must end at
        // the overall maximum and never be seen below an epoch already
        // acknowledged.
        let dir = TempDir::new("concurrent");
        FileFreshnessAnchor::open(&dir.0).unwrap();
        let threads: Vec<_> = (0..4u64)
            .map(|t| {
                let path = dir.0.clone();
                std::thread::spawn(move || {
                    let anchor = FileFreshnessAnchor::open(path).unwrap();
                    for i in 0..200u64 {
                        let epoch = i * 4 + t;
                        anchor.advance("ns", epoch).unwrap();
                        assert!(anchor.load("ns").unwrap().unwrap() >= epoch);
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        assert_eq!(anchor.load("ns").unwrap(), Some(199 * 4 + 3));
    }

    #[test]
    fn only_a_canonical_epoch_is_accepted() {
        for good in [&b"0\n"[..], b"41\n", b"18446744073709551615\n"] {
            assert!(parse_epoch(good).is_some(), "{good:?}");
        }
        for bad in [
            &b""[..],
            b"\n",
            b"41",
            b"041\n",
            b"+4\n",
            b" 4\n",
            b"4\n\n",
            b"18446744073709551616\n",
            b"4x\n",
        ] {
            assert_eq!(parse_epoch(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_damaged_anchor_is_an_error_not_absent() {
        let dir = TempDir::new("damaged");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        anchor.advance("ns", 5).unwrap();
        fs::write(anchor.path_for("ns"), b"five\n").unwrap();
        assert_eq!(anchor.load("ns"), Err(AnchorError::Invalid));
        assert_eq!(anchor.advance("ns", 6), Err(AnchorError::Invalid));
        fs::remove_file(anchor.path_for("ns")).unwrap();
        fs::create_dir(anchor.path_for("ns")).unwrap();
        assert_eq!(anchor.load("ns"), Err(AnchorError::Invalid));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_anchor_file_is_refused() {
        let dir = TempDir::new("symlink");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        let elsewhere = dir.0.join("elsewhere");
        fs::write(&elsewhere, b"9\n").unwrap();
        std::os::unix::fs::symlink(&elsewhere, anchor.path_for("ns")).unwrap();
        assert_eq!(anchor.load("ns"), Err(AnchorError::Invalid));
    }

    #[cfg(unix)]
    #[test]
    fn the_directory_must_be_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("private");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        let mode = fs::metadata(&dir.0).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        anchor.advance("ns", 1).unwrap();
        let file_mode = fs::metadata(anchor.path_for("ns"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(file_mode, 0o600);

        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(matches!(
            FileFreshnessAnchor::open(&dir.0),
            Err(AnchorError::InsecureDirectory)
        ));
        // A path that is a file, not a directory.
        let file = dir.0.join("not-a-dir");
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(&file, b"").unwrap();
        assert!(matches!(
            FileFreshnessAnchor::open(&file),
            Err(AnchorError::Invalid)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_anchor_directory_is_refused() {
        let dir = TempDir::new("dir-symlink");
        fs::create_dir(&dir.0).unwrap();
        let real = dir.0.join("real");
        FileFreshnessAnchor::open(&real).unwrap();
        let link = dir.0.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(matches!(
            FileFreshnessAnchor::open(&link),
            Err(AnchorError::InsecureDirectory)
        ));
        // Negative control: the directory itself is fine.
        assert!(FileFreshnessAnchor::open(&real).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn an_anchor_file_others_can_write_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("file-mode");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        let id = [3; VAULT_ID_BYTES];
        anchor.bind_vault(&id, false).unwrap();
        anchor.advance("ns", 5).unwrap();
        let epoch = anchor.path_for("ns");
        let vault_id = dir.0.join(VAULT_ID_FILE);
        let chmod = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
        };
        for mode in [0o620, 0o602, 0o666] {
            chmod(&epoch, mode);
            chmod(&vault_id, mode);
            assert_eq!(
                anchor.load("ns"),
                Err(AnchorError::InsecureFile),
                "{mode:o}"
            );
            assert_eq!(anchor.advance("ns", 6), Err(AnchorError::InsecureFile));
            assert_eq!(anchor.vault_id(), Err(AnchorError::InsecureFile));
            assert_eq!(
                anchor.bind_vault(&id, false),
                Err(AnchorError::InsecureFile)
            );
        }
        // Negative control: readable by others is not writable by others.
        for mode in [0o600, 0o644] {
            chmod(&epoch, mode);
            chmod(&vault_id, mode);
            assert_eq!(anchor.load("ns"), Ok(Some(5)), "{mode:o}");
            assert_eq!(anchor.vault_id(), Ok(Some(id)), "{mode:o}");
        }
    }

    /// Ownership, without a second account to hand. Root can give its own
    /// files away; anyone else can borrow a directory and a file that are
    /// already root's. Either way the path belongs to somebody else.
    #[cfg(unix)]
    #[test]
    fn an_anchor_owned_by_someone_else_is_refused() {
        use std::os::unix::fs::{chown, MetadataExt};
        let dir = TempDir::new("owner");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        anchor.advance("ns", 5).unwrap();
        anchor.bind_vault(&[3; VAULT_ID_BYTES], false).unwrap();
        // Our own files tell us who we are.
        let root = fs::metadata(&dir.0).unwrap().uid() == 0;
        if root {
            let other = Some(65_534);
            chown(anchor.path_for("ns"), other, None).unwrap();
            chown(dir.0.join(VAULT_ID_FILE), other, None).unwrap();
            assert_eq!(anchor.load("ns"), Err(AnchorError::InsecureFile));
            assert_eq!(anchor.vault_id(), Err(AnchorError::InsecureFile));
            chown(&dir.0, other, None).unwrap();
            assert!(matches!(
                FileFreshnessAnchor::open(&dir.0),
                Err(AnchorError::InsecureDirectory)
            ));
        } else {
            assert_eq!(
                FileFreshnessAnchor::read(Path::new("/etc/passwd")),
                Err(AnchorError::InsecureFile)
            );
            assert!(matches!(
                FileFreshnessAnchor::open("/usr"),
                Err(AnchorError::InsecureDirectory)
            ));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_lock_file_is_not_followed() {
        let dir = TempDir::new("lock-symlink");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        let elsewhere = dir.0.join("elsewhere");
        std::os::unix::fs::symlink(&elsewhere, dir.0.join(LOCK_FILE)).unwrap();
        assert_eq!(anchor.advance("ns", 1), Err(AnchorError::Io));
        assert_eq!(
            anchor.bind_vault(&[1; VAULT_ID_BYTES], false),
            Err(AnchorError::Io)
        );
        // Nothing was created through the link.
        assert!(!elsewhere.exists());
        // Negative control: without the link, the same calls succeed.
        fs::remove_file(dir.0.join(LOCK_FILE)).unwrap();
        anchor.advance("ns", 1).unwrap();
    }

    #[test]
    fn the_vault_id_round_trips_and_is_strict() {
        let dir = TempDir::new("vault-id");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        assert_eq!(anchor.vault_id().unwrap(), None);
        let id = [0xa5; VAULT_ID_BYTES];
        anchor.bind_vault(&id, false).unwrap();
        assert_eq!(anchor.vault_id().unwrap(), Some(id));
        assert_eq!(
            fs::read(dir.0.join(VAULT_ID_FILE)).unwrap(),
            format!("{}\n", "a5".repeat(VAULT_ID_BYTES)).into_bytes()
        );
        // Adopting is idempotent, and never replaces a different vault.
        anchor.bind_vault(&id, false).unwrap();
        assert_eq!(
            anchor.bind_vault(&[1; VAULT_ID_BYTES], false),
            Err(AnchorError::Invalid)
        );
        assert_eq!(anchor.vault_id().unwrap(), Some(id));
        // Anything but exactly 32 lowercase hex digits and a newline.
        for bad in [
            "A5".repeat(VAULT_ID_BYTES) + "\n",
            "a5".repeat(VAULT_ID_BYTES),
            "a5".repeat(VAULT_ID_BYTES) + "\n\n",
            "a5".repeat(VAULT_ID_BYTES - 1) + "\n",
            "g5".repeat(VAULT_ID_BYTES) + "\n",
            String::new(),
        ] {
            fs::write(dir.0.join(VAULT_ID_FILE), &bad).unwrap();
            assert_eq!(anchor.vault_id(), Err(AnchorError::Invalid), "{bad:?}");
            // And a damaged id is never treated as absent.
            assert_eq!(
                anchor.bind_vault(&id, false),
                Err(AnchorError::Invalid),
                "{bad:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_vault_id_is_refused() {
        let dir = TempDir::new("vault-id-symlink");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        let elsewhere = dir.0.join("elsewhere");
        fs::write(&elsewhere, "a5".repeat(VAULT_ID_BYTES) + "\n").unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.0.join(VAULT_ID_FILE)).unwrap();
        assert_eq!(anchor.vault_id(), Err(AnchorError::Invalid));
    }

    #[test]
    fn a_reset_forgets_every_epoch_and_records_the_new_vault() {
        let dir = TempDir::new("reset");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        anchor.bind_vault(&[1; VAULT_ID_BYTES], false).unwrap();
        anchor.advance("chief-secrets", 41).unwrap();
        anchor.advance("smart_home.hue.credentials", 7).unwrap();
        fs::write(dir.0.join("notes"), b"kept").unwrap();

        anchor.bind_vault(&[2; VAULT_ID_BYTES], true).unwrap();
        assert_eq!(anchor.vault_id().unwrap(), Some([2; VAULT_ID_BYTES]));
        assert_eq!(anchor.load("chief-secrets").unwrap(), None);
        assert_eq!(anchor.load("smart_home.hue.credentials").unwrap(), None);
        // Only epoch files go: the lock, and anything not hex-named, stay.
        assert!(dir.0.join(LOCK_FILE).exists());
        assert_eq!(fs::read(dir.0.join("notes")).unwrap(), b"kept");
        // The new vault's history starts again from epoch 1.
        anchor.advance("chief-secrets", 1).unwrap();
        assert_eq!(anchor.load("chief-secrets").unwrap(), Some(1));
    }

    #[test]
    fn a_failed_reset_has_already_recorded_the_new_vault() {
        // Review MEDIUM-2: if forgetting the epochs fails, the anchor must
        // not be left naming the old vault with no epochs.
        let dir = TempDir::new("reset-failure");
        let anchor = FileFreshnessAnchor::open(&dir.0).unwrap();
        anchor.bind_vault(&[1; VAULT_ID_BYTES], false).unwrap();
        anchor.advance("ns", 9).unwrap();
        // A hex-named directory: `forget_epochs` cannot remove it as a file.
        fs::create_dir(dir.0.join("abcd")).unwrap();
        assert_eq!(
            anchor.bind_vault(&[2; VAULT_ID_BYTES], true),
            Err(AnchorError::Io)
        );
        assert_eq!(anchor.vault_id().unwrap(), Some([2; VAULT_ID_BYTES]));
    }
}
