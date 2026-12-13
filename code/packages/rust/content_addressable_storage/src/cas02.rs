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

use std::fmt;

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
pub trait ObjectBackend {
    /// Return bytes, or `None` for absence.
    fn read(&self, address: &Digest) -> Result<Option<Vec<u8>>, BackendError>;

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
        let data = self
            .backend
            .read(address)
            .map_err(Error::Backend)?
            .ok_or_else(|| {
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
#[derive(Debug, Default)]
pub struct MemoryBackend {
    objects: std::cell::RefCell<std::collections::HashMap<Digest, Vec<u8>>>,
}

impl MemoryBackend {
    /// An empty per-instance store.
    pub fn new() -> Self {
        Self::default()
    }
}

impl ObjectBackend for MemoryBackend {
    fn read(&self, address: &Digest) -> Result<Option<Vec<u8>>, BackendError> {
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
