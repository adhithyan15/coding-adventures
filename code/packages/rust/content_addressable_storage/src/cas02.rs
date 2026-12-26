//! CAS02 profile: explicit hash injection, content addresses, a narrow
//! backend protocol, and a verification facade.
//!
//! This module is the second CAS02 implementation after Python, kept
//! behavior-identical to it. Content addresses are content hashes; asking
//! for bytes by hash either returns exactly those bytes or fails typed.
//! Nothing here knows about Kiln, Git, JSON, or any toolchain.
//!
//! Two deliberate Rust translations of the CAS02 spec, both documented here
//! rather than hidden: a missing backend read returns `None` (the way Rust
//! maps spell absence) instead of raising the spec's missing-key error, and
//! identifier checks use explicit full-span matching instead of end anchors,
//! so no regex-engine subtlety can admit a trailing newline or partial match.

use std::cell::Cell;
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Errors: the closed failure vocabulary.
// ---------------------------------------------------------------------------

/// Invalid address, algorithm, payload type, or provider output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidDigest {
    /// Human-readable failure kind. Never carries payload bytes.
    pub message: String,
}

/// The selected backend reported an absent address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingObject {
    /// The address that was not found.
    pub address: Digest,
}

/// Stored bytes violate the address or the exact-content obligation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptObject {
    /// The address whose bytes failed verification.
    pub address: Digest,
}

/// A provider operation failed, retaining its original cause.
#[derive(Debug)]
pub struct BackendError {
    /// Human-readable failure kind. Never carries payload bytes.
    pub message: String,
    cause: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl BackendError {
    /// A backend failure with no deeper cause.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cause: None,
        }
    }

    /// A backend failure retaining its original cause.
    pub fn with_cause(
        message: impl Into<String>,
        cause: Box<dyn std::error::Error + Send + Sync>,
    ) -> Self {
        Self {
            message: message.into(),
            cause: Some(cause),
        }
    }
}

/// The explicit size bound of a selected backend was exceeded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectTooLarge {
    /// The rejected size in bytes.
    pub size: usize,
    /// The backend's bound in bytes.
    pub limit: usize,
}

/// Insertion can refuse for size or fail at the provider, nothing else.
#[derive(Debug)]
pub enum PutError {
    /// The payload exceeded the backend's explicit bound.
    TooLarge(ObjectTooLarge),
    /// The provider operation itself failed.
    Backend(BackendError),
}

/// Every failure the facade can report. Translating a backend-specific
/// error into this vocabulary (never a stringly catch-all) is what keeps
/// the failure kinds closed.
#[derive(Debug)]
pub enum Error {
    /// Invalid address, algorithm, or provider output.
    InvalidDigest(InvalidDigest),
    /// The selected backend reported an absent address.
    MissingObject(MissingObject),
    /// Stored bytes violate the address or exact-content obligation.
    CorruptObject(CorruptObject),
    /// A provider operation failed, retaining its original cause.
    Backend(BackendError),
    /// The explicit size bound of a selected backend was exceeded.
    TooLarge(ObjectTooLarge),
}

macro_rules! display_error {
    ($name:ty) => {
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{self:?}")
            }
        }
    };
}

display_error!(InvalidDigest);
display_error!(MissingObject);
display_error!(CorruptObject);
display_error!(ObjectTooLarge);

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BackendError: {}", self.message)
    }
}

impl fmt::Display for PutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PutError::TooLarge(e) => write!(f, "{e}"),
            PutError::Backend(e) => write!(f, "{e}"),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidDigest(e) => write!(f, "{e}"),
            Error::MissingObject(e) => write!(f, "{e}"),
            Error::CorruptObject(e) => write!(f, "{e}"),
            Error::Backend(e) => write!(f, "{e}"),
            Error::TooLarge(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for InvalidDigest {}
impl std::error::Error for MissingObject {}
impl std::error::Error for CorruptObject {}
impl std::error::Error for ObjectTooLarge {}

impl std::error::Error for BackendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

impl std::error::Error for PutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PutError::TooLarge(e) => Some(e),
            PutError::Backend(e) => Some(e),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::InvalidDigest(e) => Some(e),
            Error::MissingObject(e) => Some(e),
            Error::CorruptObject(e) => Some(e),
            Error::Backend(e) => Some(e),
            Error::TooLarge(e) => Some(e),
        }
    }
}

impl From<PutError> for Error {
    fn from(error: PutError) -> Self {
        match error {
            PutError::TooLarge(e) => Error::TooLarge(e),
            PutError::Backend(e) => Error::Backend(e),
        }
    }
}

impl From<BackendError> for Error {
    fn from(error: BackendError) -> Self {
        Error::Backend(error)
    }
}

impl From<InvalidDigest> for Error {
    fn from(error: InvalidDigest) -> Self {
        Error::InvalidDigest(error)
    }
}

// ---------------------------------------------------------------------------
// Identifiers: exact matching without end-anchor subtleties.
// ---------------------------------------------------------------------------

fn valid_name(name: &str) -> bool {
    // `[a-z][a-z0-9_-]{0,31}`, checked by hand: no regex crate in the
    // dependency closure, and no anchor semantics to get wrong.
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 32 || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
}

fn valid_hex(text: &str) -> bool {
    // Even length 2..=128 over lowercase hex only. Uppercase, odd-length,
    // and overlong encodings are rejected, never repaired.
    let bytes = text.as_bytes();
    bytes.len() >= 2
        && bytes.len() <= 128
        && bytes.len().is_multiple_of(2)
        && bytes
            .iter()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn check_algorithm_name(name: &str) -> Result<(), InvalidDigest> {
    if valid_name(name) {
        Ok(())
    } else {
        Err(InvalidDigest {
            message: "algorithm must be a canonical lowercase identifier".to_string(),
        })
    }
}

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

fn to_hex(value: &[u8]) -> String {
    let mut out = String::with_capacity(value.len() * 2);
    for byte in value {
        out.push(HEX_DIGITS[(byte >> 4) as usize] as char);
        out.push(HEX_DIGITS[(byte & 0xF) as usize] as char);
    }
    out
}

fn nibble(code: u8) -> u8 {
    // Callers check shape first; only `0-9a-f` reach here.
    if code <= b'9' {
        code - b'0'
    } else {
        code - b'a' + 10
    }
}

fn from_hex(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    (0..bytes.len())
        .step_by(2)
        .map(|i| nibble(bytes[i]) * 16 + nibble(bytes[i + 1]))
        .collect()
}

// ---------------------------------------------------------------------------
// Digest: an immutable algorithm-qualified address.
// ---------------------------------------------------------------------------

/// An immutable algorithm-qualified digest, never an authority grant.
///
/// Bytes are copied on construction: ownership, not convention, keeps an
/// address fixed after creation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Digest {
    algorithm: String,
    value: Vec<u8>,
}

impl Digest {
    /// Build and validate an address. Rejects bad identifiers and value
    /// lengths outside 1 through 64 bytes.
    pub fn new(algorithm: &str, value: &[u8]) -> Result<Self, InvalidDigest> {
        check_algorithm_name(algorithm)?;
        if value.is_empty() || value.len() > 64 {
            return Err(InvalidDigest {
                message: "digest must contain 1 through 64 immutable bytes".to_string(),
            });
        }
        Ok(Self {
            algorithm: algorithm.to_string(),
            value: value.to_vec(),
        })
    }

    /// Canonical algorithm identifier, e.g. `sha256`.
    pub fn algorithm(&self) -> &str {
        &self.algorithm
    }

    /// A copy of the digest bytes.
    pub fn value(&self) -> Vec<u8> {
        self.value.clone()
    }

    /// Canonical lowercase hexadecimal representation.
    pub fn hex(&self) -> String {
        to_hex(&self.value)
    }

    /// Parse canonical lowercase hex. Rejects uppercase, odd-length,
    /// overlong, and partial encodings instead of repairing them.
    pub fn from_hex(algorithm: &str, text: &str) -> Result<Self, InvalidDigest> {
        if !valid_hex(text) {
            return Err(InvalidDigest {
                message: "digest encoding must be canonical lowercase hex".to_string(),
            });
        }
        Self::new(algorithm, &from_hex(text))
    }
}

// ---------------------------------------------------------------------------
// HashAlgorithm: an explicitly injected, immutable algorithm description.
// ---------------------------------------------------------------------------

/// An explicit provider required to be deterministic and pure.
///
/// No algorithm or host provider is selected implicitly. Hash collision
/// resistance is an assumption of the selected algorithm, not something
/// the store proves.
#[derive(Clone)]
pub struct HashAlgorithm {
    name: String,
    digest_size: usize,
    hash_bytes: fn(&[u8]) -> Vec<u8>,
}

impl HashAlgorithm {
    /// Bind a name, digest size (1 through 64), and hash function.
    pub fn new(
        name: &str,
        digest_size: usize,
        hash_bytes: fn(&[u8]) -> Vec<u8>,
    ) -> Result<Self, InvalidDigest> {
        check_algorithm_name(name)?;
        if !(1..=64).contains(&digest_size) {
            return Err(InvalidDigest {
                message: "digest size must be an integer from 1 through 64".to_string(),
            });
        }
        Ok(Self {
            name: name.to_string(),
            digest_size,
            hash_bytes,
        })
    }

    /// Hash opaque bytes and validate the provider result. A provider
    /// panic is a host bug and propagates; a wrong-sized result is data
    /// and becomes [InvalidDigest].
    pub fn digest(&self, data: &[u8]) -> Result<Digest, InvalidDigest> {
        let value = (self.hash_bytes)(data);
        if value.len() != self.digest_size {
            return Err(InvalidDigest {
                message: "hash provider returned the wrong size".to_string(),
            });
        }
        Digest::new(&self.name, &value)
    }

    /// Reject selection mismatches before any backend operation.
    pub fn validate(&self, address: &Digest) -> Result<(), InvalidDigest> {
        if address.algorithm() != self.name || address.value().len() != self.digest_size {
            return Err(InvalidDigest {
                message: "address does not match the selected hash algorithm".to_string(),
            });
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// ObjectBackend: the complete authority the facade accepts.
// ---------------------------------------------------------------------------

/// The narrow storage protocol: no path, list, delete, clock, environment,
/// network, process, or native-file API.
///
/// Missing reads return `None`. Insertion returns actual stored bytes and
/// never replaces an addressed object. Backends supply persistence
/// semantics; they do not acquire permissions by implementing this
/// interface.
pub trait ObjectBackend: std::fmt::Debug {
    /// Return bytes, or `None` for absence. A bound trip stays typed
    /// ([`ReadError::TooLarge`]) rather than degrading into a message.
    fn read(&self, address: &Digest) -> Result<Option<Vec<u8>>, ReadError>;

    /// Return actual new/existing bytes without replacing the object.
    fn put_if_absent(&self, address: &Digest, data: &[u8]) -> Result<Vec<u8>, PutError>;
}

// ---------------------------------------------------------------------------
// VerifiedCas: content verification over one backend and algorithm.
// ---------------------------------------------------------------------------

/// Content verification over one explicitly chosen backend and algorithm.
pub struct VerifiedCas<B> {
    backend: B,
    algorithm: HashAlgorithm,
}

impl<B: ObjectBackend> VerifiedCas<B> {
    /// Bind a backend and an algorithm. Nothing is verified until used.
    pub fn new(backend: B, algorithm: HashAlgorithm) -> Self {
        Self { backend, algorithm }
    }

    fn verified(&self, address: &Digest, data: &[u8]) -> Result<(), Error> {
        let actual = self.algorithm.digest(data)?;
        if actual != *address {
            return Err(Error::CorruptObject(CorruptObject {
                address: address.clone(),
            }));
        }
        Ok(())
    }

    /// Verify new and existing stored bytes, including collision cases.
    pub fn put(&self, data: &[u8]) -> Result<Digest, Error> {
        let address = self.algorithm.digest(data)?;
        let stored = self.backend.put_if_absent(&address, data)?;
        self.verified(&address, &stored)?;
        if stored != data {
            return Err(Error::CorruptObject(CorruptObject { address }));
        }
        Ok(address)
    }

    /// Check selection before delegation and verify every returned byte.
    pub fn get(&self, address: &Digest) -> Result<Vec<u8>, Error> {
        self.algorithm.validate(address)?;
        let data = self.backend.read(address)?.ok_or_else(|| {
            Error::MissingObject(MissingObject {
                address: address.clone(),
            })
        })?;
        self.verified(address, &data)?;
        Ok(data)
    }
}

// ---------------------------------------------------------------------------
// MemoryBackend: explicit per-instance in-memory backend.
// ---------------------------------------------------------------------------

/// An opaque map that never replaces an addressed object. Bytes are cloned
/// on the way in and on the way out, so no caller aliasing can move stored
/// bytes (the aliasing audit the Dart lane's review caught).
#[derive(Default)]
pub struct MemoryBackend {
    objects: std::cell::RefCell<std::collections::HashMap<Digest, Vec<u8>>>,
}

impl std::fmt::Debug for MemoryBackend {
    /// Reports the object count, never payload bytes: a derived `Debug`
    /// would dump every stored value into any diagnostic log line.
    /// Unreachable-by-proof defensive arm: the map is private and no
    /// method formats `self` while borrowed, so the borrow below cannot
    /// fail from outside; `try_borrow` keeps even a future reentrant
    /// caller fail-closed instead of panicking.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.objects.try_borrow() {
            Ok(objects) => f
                .debug_struct("MemoryBackend")
                .field("objects", &objects.len())
                .finish(),
            Err(_) => f
                .debug_struct("MemoryBackend")
                .field("objects", &"<borrowed>")
                .finish(),
        }
    }
}

impl MemoryBackend {
    /// An empty per-instance store.
    pub fn new() -> Self {
        Self::default()
    }
}

impl ObjectBackend for MemoryBackend {
    fn read(&self, address: &Digest) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(self.objects.borrow().get(address).cloned())
    }

    fn put_if_absent(&self, address: &Digest, data: &[u8]) -> Result<Vec<u8>, PutError> {
        let mut objects = self.objects.borrow_mut();
        if let Some(existing) = objects.get(address) {
            return Ok(existing.clone());
        }
        objects.insert(address.clone(), data.to_vec());
        Ok(data.to_vec())
    }
}

// ---------------------------------------------------------------------------
// FileBackend: path-based file backend, one portable implementation.
// ---------------------------------------------------------------------------

/// Exclusive-create attempts before staging gives up (spec: bounded 64).
const STAGE_ATTEMPTS: u64 = 64;

/// Removes its path on drop: temp files never survive their scope.
struct ScopedTemp {
    path: Option<PathBuf>,
}

impl Drop for ScopedTemp {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Path-based file backend at the shared `<root>/<algorithm>/<hex>` layout,
/// so blobs are interchangeable across languages. Explicit deltas versus a
/// descriptor-held profile: the root is re-checked (existence plus
/// directory-ness, never following symlinks) on every operation instead of
/// pinned by descriptor, and publication is check-then-hard-link, which
/// serializes concurrent same-address writers with first-publish-winning
/// bytes. Same-address writers always carry identical bytes (the address
/// derives from content), so the race is unobservable except under hash
/// collision, which the spec assumes away. Symlinks at the object and
/// namespace positions refuse loudly; parent components above the root are
/// traversed, never verified, so a planted intermediate symlink redirects
/// within hex-named files only (and the facade re-hash rejects wrong bytes
/// as corrupt).
///
/// Deployment requirement: restrict store-root writes to the owner. Every
/// residual check-then-act window needs directory-write access to exploit.
#[derive(Debug)]
pub struct FileBackend {
    root: PathBuf,
    max_bytes: usize,
    counter: Cell<u64>,
    closed: Cell<bool>,
}

impl FileBackend {
    /// Bind an explicitly existing root directory and byte bound. Binding
    /// failures (bad bound, missing root) are [BackendError]: they describe
    /// the binding, never an address.
    pub fn new(root: &Path, max_bytes: usize) -> Result<Self, BackendError> {
        if max_bytes == 0 {
            return Err(BackendError::new(
                "max_object_bytes must be a positive integer",
            ));
        }
        let backend = Self {
            root: root.to_path_buf(),
            max_bytes,
            counter: Cell::new(0),
            closed: Cell::new(false),
        };
        backend.live_root()?;
        Ok(backend)
    }

    /// Release the binding; repeat safely.
    pub fn close(&self) {
        self.closed.set(true);
    }

    /// Whether [close](Self::close) has been called.
    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    fn live_root(&self) -> Result<&Path, BackendError> {
        if self.closed.get() {
            return Err(BackendError::new("file backend is closed"));
        }
        match fs::symlink_metadata(&self.root) {
            Ok(meta) if meta.file_type().is_dir() => Ok(&self.root),
            Ok(_) => Err(BackendError::new(
                "backend root must be an existing directory",
            )),
            Err(e) => Err(BackendError::with_cause(
                "backend root is unavailable",
                Box::new(e),
            )),
        }
    }

    fn namespace(&self, address: &Digest) -> Result<PathBuf, BackendError> {
        let dir = self.live_root()?.join(address.algorithm());
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(BackendError::with_cause(
                    "namespace creation failed",
                    Box::new(e),
                ));
            }
        }
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.file_type().is_dir() => Ok(dir),
            Ok(_) => Err(BackendError::new("namespace is not a directory")),
            Err(e) => Err(BackendError::with_cause(
                "namespace is unavailable",
                Box::new(e),
            )),
        }
    }

    fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(ReadError::Backend(BackendError::with_cause(
                    "object stat failed",
                    Box::new(e),
                )));
            }
            Ok(meta) if !meta.file_type().is_file() => {
                return Err(ReadError::Backend(BackendError::new(
                    "object is not a regular file",
                )));
            }
            Ok(_) => {}
        }
        // The lstat above only classifies the fast paths. Authority comes
        // from the no-follow open plus the fstat of the opened descriptor:
        // a symlink swapped in after lstat refuses at open instead of
        // being followed, and a FIFO swapped in opens non-blocking
        // (unix) only to be refused here as non-regular.
        let file = match open_object_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(ReadError::Backend(BackendError::with_cause(
                    "object open failed",
                    Box::new(e),
                )));
            }
            Ok(file) => file,
        };
        match file.metadata() {
            Err(e) => {
                return Err(ReadError::Backend(BackendError::with_cause(
                    "object stat failed",
                    Box::new(e),
                )));
            }
            Ok(meta) if !meta.file_type().is_file() => {
                return Err(ReadError::Backend(BackendError::new(
                    "object is not a regular file",
                )));
            }
            Ok(_) => {}
        }
        // Bounded streaming read: no stat-then-read gap for a concurrent
        // writer to grow through. At most max+1 bytes are ever allocated,
        // and the bound trips with the witnessed size.
        let mut limited = file.take(self.max_bytes.saturating_add(1) as u64);
        let mut out = Vec::new();
        limited.read_to_end(&mut out).map_err(|e| {
            ReadError::Backend(BackendError::with_cause("object read failed", Box::new(e)))
        })?;
        if out.len() > self.max_bytes {
            return Err(ReadError::TooLarge(ObjectTooLarge {
                size: out.len(),
                limit: self.max_bytes,
            }));
        }
        Ok(Some(out))
    }

    fn io_error(operation: &str, error: std::io::Error) -> PutError {
        PutError::Backend(BackendError::with_cause(operation, Box::new(error)))
    }
}

/// Extra open flags refusing symlink-following and FIFO blocking, by
/// platform. Stable kernel ABIs (Linux O_NOFOLLOW 0o400000 / O_NONBLOCK
/// 0o4000, macOS O_NOFOLLOW 0x100 / O_NONBLOCK 0x4); zero elsewhere,
/// where the pre-open lstat check plus facade re-hash carry the refusal
/// instead (same documented delta as the Go lane's non-unix fallback).
/// The unix unit tests below prove the flags engage: a zeroed or wrong
/// constant follows the test symlink or blocks on the test FIFO and
/// fails them (the FIFO test caught 0x10, macOS O_SHLOCK, during
/// development).
#[cfg(target_os = "linux")]
const OBJECT_OPEN_FLAGS: i32 = 0o400000 | 0o4000;
#[cfg(target_os = "macos")]
const OBJECT_OPEN_FLAGS: i32 = 0x100 | 0x4;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[allow(dead_code)]
const OBJECT_OPEN_FLAGS: i32 = 0;

#[cfg(unix)]
fn open_object_file(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(OBJECT_OPEN_FLAGS)
        .open(path)
}

#[cfg(not(unix))]
fn open_object_file(path: &Path) -> std::io::Result<fs::File> {
    fs::File::open(path)
}

/// Read-path failures: the bound or the provider, nothing else.
#[derive(Debug)]
pub enum ReadError {
    /// The object exceeded the backend's explicit bound while reading.
    TooLarge(ObjectTooLarge),
    /// The provider operation itself failed.
    Backend(BackendError),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::TooLarge(e) => write!(f, "{e}"),
            ReadError::Backend(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ReadError::TooLarge(e) => Some(e),
            ReadError::Backend(e) => Some(e),
        }
    }
}

impl From<ReadError> for PutError {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::TooLarge(e) => PutError::TooLarge(e),
            ReadError::Backend(e) => PutError::Backend(e),
        }
    }
}

impl From<ReadError> for Error {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::TooLarge(e) => Error::TooLarge(e),
            ReadError::Backend(e) => Error::Backend(e),
        }
    }
}

impl ObjectBackend for FileBackend {
    fn read(&self, address: &Digest) -> Result<Option<Vec<u8>>, ReadError> {
        let path = self
            .live_root()
            .map_err(ReadError::Backend)?
            .join(address.algorithm())
            .join(address.hex());
        self.read_file(&path)
    }

    fn put_if_absent(&self, address: &Digest, data: &[u8]) -> Result<Vec<u8>, PutError> {
        if data.len() > self.max_bytes {
            return Err(PutError::TooLarge(ObjectTooLarge {
                size: data.len(),
                limit: self.max_bytes,
            }));
        }
        let namespace = self.namespace(address).map_err(PutError::Backend)?;
        let final_path = namespace.join(address.hex());
        if let Some(existing) = self.read_file(&final_path)? {
            return Ok(existing);
        }
        for _ in 0..STAGE_ATTEMPTS {
            let next = self.counter.get().wrapping_add(1);
            self.counter.set(next);
            let staged = namespace.join(format!(".pending-{next}"));
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            let mut staged_file = match options.open(&staged) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(Self::io_error("object staging failed", e)),
            };
            let _temp = ScopedTemp {
                path: Some(staged.clone()),
            };
            if let Err(e) = staged_file
                .write_all(data)
                .and_then(|()| staged_file.sync_all())
            {
                return Err(Self::io_error("object staging failed", e));
            }
            drop(staged_file);
            // Shrink the publication race: re-check before linking.
            if let Some(raced) = self.read_file(&final_path)? {
                return Ok(raced);
            }
            match fs::hard_link(&staged, &final_path) {
                Ok(()) => return Ok(data.to_vec()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return self.read_file(&final_path)?.ok_or_else(|| {
                        PutError::Backend(BackendError::new("published object vanished"))
                    });
                }
                Err(e) => {
                    return Err(Self::io_error("object publication failed", e));
                }
            }
        }
        Err(PutError::Backend(BackendError::new(
            "could not stage object after 64 attempts",
        )))
    }
}

// ---------------------------------------------------------------------------
// Factory: select backends behind the interface.
// ---------------------------------------------------------------------------

/// Profile selection failures: unknown names and missing arguments.
#[derive(Debug)]
pub enum OpenError {
    /// No such profile. Carries the full message, including direction.
    UnknownProfile(String),
    /// A required argument was not supplied.
    MissingArg(&'static str),
    /// The selected backend refused to bind.
    Invalid(InvalidDigest),
    /// The selected backend failed during binding.
    Backend(BackendError),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::UnknownProfile(message) => write!(f, "{message}"),
            OpenError::MissingArg(message) => write!(f, "{message}"),
            OpenError::Invalid(e) => write!(f, "{e}"),
            OpenError::Backend(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OpenError::Invalid(e) => Some(e),
            OpenError::Backend(e) => Some(e),
            _ => None,
        }
    }
}

/// Return an [ObjectBackend] for a profile without touching backends.
///
/// Profiles: `memory`, `file`, and `auto` (this host's file backend). The
/// `linux`/`macos` names are rejected with direction: this lane exposes one
/// portable file backend, not the descriptor-held Linux profile.
pub fn open_backend(
    profile: &str,
    root: Option<&Path>,
    max_bytes: Option<usize>,
) -> Result<Box<dyn ObjectBackend>, OpenError> {
    match profile {
        "memory" => Ok(Box::new(MemoryBackend::new())),
        "file" | "auto" => {
            let Some(root) = root else {
                return Err(OpenError::MissingArg(
                    "file backend requires an explicit root",
                ));
            };
            let Some(max_bytes) = max_bytes else {
                return Err(OpenError::MissingArg(
                    "file backend requires explicit max_bytes",
                ));
            };
            Ok(Box::new(
                FileBackend::new(root, max_bytes).map_err(OpenError::Backend)?,
            ))
        }
        "linux" | "macos" => Err(OpenError::UnknownProfile(format!(
            "Rust exposes one portable file backend; use \"file\", not \"{profile}\"."
        ))),
        _ => Err(OpenError::UnknownProfile(format!(
            "unknown backend profile: \"{profile}\"."
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SCRATCH_SEQ: AtomicU64 = AtomicU64::new(0);

    fn scratch(tag: &str) -> PathBuf {
        let seq = SCRATCH_SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("rs_cas02_{tag}_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The opener must still do its ordinary job on every platform: open a
    /// regular file read-only and hand back exactly its bytes, and report a
    /// missing path as an error rather than creating it.
    ///
    /// This runs everywhere, deliberately. On Linux and macOS it shows the
    /// hardening flags do not break plain reads (a wrong constant such as
    /// O_DIRECTORY or O_WRONLY would). On Windows, where the two hardening
    /// tests below cannot run (no FIFOs, and symlinks need a privilege CI does
    /// not grant), it is the test of the documented plain-open fallback,
    /// and it keeps `scratch` exercised there instead of letting it rot as a
    /// Unix-only helper.
    #[test]
    fn object_open_reads_regular_files_and_refuses_missing_ones() {
        use std::io::Read;
        let dir = scratch("plain-open");
        let path = dir.join("object");
        fs::write(&path, b"cas02 object bytes").unwrap();
        let mut bytes = Vec::new();
        open_object_file(&path)
            .expect("a regular object file opens")
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"cas02 object bytes");

        let missing = dir.join("missing");
        assert!(
            open_object_file(&missing).is_err(),
            "opening a missing object must fail"
        );
        assert!(!missing.exists(), "the opener must never create the object");
    }

    /// Proves O_NOFOLLOW engages: opening a symlink through the object
    /// opener must fail. A zeroed or wrong flag constant would follow the
    /// link and fail this test. Unix-only: other platforms document the
    /// plain-open fallback.
    #[cfg(unix)]
    #[test]
    fn object_open_refuses_symlinks() {
        let dir = scratch("nofollow");
        let target = dir.join("target");
        fs::write(&target, b"secret").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(
            open_object_file(&link).is_err(),
            "symlink open must refuse (ELOOP)"
        );
    }

    /// Proves the open does not block on FIFOs: a wrong (zero) O_NONBLOCK
    /// constant would hang the opener, tripping the watchdog instead of
    /// hanging the suite. Unix-only; mkfifo ships with macOS and Linux.
    #[cfg(unix)]
    #[test]
    fn object_open_does_not_block_on_fifo() {
        let dir = scratch("fifo-open");
        let fifo = dir.join("fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo present on unix CI");
        assert!(status.success(), "mkfifo failed");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(open_object_file(&fifo).is_ok());
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap_or(false),
            "open blocked on FIFO"
        );
    }
}
