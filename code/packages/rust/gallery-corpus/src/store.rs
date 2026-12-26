//! The only thing the corpus asks of its host: "give me the bytes of this name".
//!
//! Names are **relative, slash-separated and boring**. A store backed by a
//! directory can join an accepted name to its root without any further
//! thought, because `..`, absolute paths, backslashes, drive letters and
//! option-like names (`-outfile`) are all refused here, in one place.

use std::collections::BTreeMap;

/// The longest accepted name, in bytes.
pub const MAX_NAME_BYTES: usize = 200;

/// Why a read failed. No variant carries file contents or host paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The name is not a safe relative name.
    BadName,
    /// Nothing is stored under the name.
    NotFound,
    /// The item is larger than the caller allows.
    TooLarge { limit: usize },
    /// The backing medium failed: I/O error, permission, disk full.
    Io,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadName => f.write_str("unsafe name"),
            Self::NotFound => f.write_str("not found"),
            Self::TooLarge { limit } => write!(f, "larger than {limit} bytes"),
            Self::Io => f.write_str("storage failure"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Read-only access to named byte strings.
pub trait ByteStore {
    /// The bytes stored under `name`, refusing anything over `max_len`.
    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError>;
}

/// Accepts `segment(/segment)*` where a segment is `[A-Za-z0-9._-]+` and does
/// not begin with `.` or `-`.
///
/// ```
/// use gallery_corpus::check_name;
/// assert!(check_name("jpeg/420-none-9x7.jpg").is_ok());
/// assert!(check_name("../../etc/passwd").is_err());
/// assert!(check_name("-outfile").is_err());
/// ```
pub fn check_name(name: &str) -> Result<(), StoreError> {
    let segment_ok = |segment: &str| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && !segment.starts_with('-')
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    if name.len() <= MAX_NAME_BYTES && name.split('/').all(segment_ok) {
        Ok(())
    } else {
        Err(StoreError::BadName)
    }
}

/// [`ByteStore::read`] for a store you do not have to trust.
///
/// The name is checked before the store sees it, and the length is checked
/// after, so an implementation that ignores `max_len` cannot push an oversized
/// item into the caller.
pub fn read_bounded(
    store: &dyn ByteStore,
    name: &str,
    max_len: usize,
) -> Result<Vec<u8>, StoreError> {
    check_name(name)?;
    let bytes = store.read(name, max_len)?;
    if bytes.len() > max_len {
        return Err(StoreError::TooLarge { limit: max_len });
    }
    Ok(bytes)
}

/// A store held in memory, for tests and for callers that already have bytes.
#[derive(Clone, Debug, Default)]
pub struct MemoryStore {
    items: BTreeMap<String, Vec<u8>>,
}

impl MemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores `bytes` under `name`, replacing what was there.
    pub fn insert(&mut self, name: &str, bytes: Vec<u8>) {
        self.items.insert(name.to_string(), bytes);
    }
}

impl ByteStore for MemoryStore {
    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        let item = self.items.get(name).ok_or(StoreError::NotFound)?;
        if item.len() > max_len {
            return Err(StoreError::TooLarge { limit: max_len });
        }
        Ok(item.clone())
    }
}
