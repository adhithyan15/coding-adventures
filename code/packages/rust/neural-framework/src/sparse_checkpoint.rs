//! Bounded reads from a caller-owned sparse checkpoint snapshot.

use coding_adventures_sha256::sha256;
use std::{error, fmt, io};

mod membership;

pub use membership::{MembershipError, MembershipReport, MembershipScan};

/// Number of logical indices in the V1 sparse layout.
pub const LOGICAL_PAGE_COUNT: u32 = 1 << 20;
/// Extent of the authoritative root record.
pub const ROOT_BYTES: usize = 152;
/// Extent of one index node.
pub const NODE_BYTES: usize = 528;
/// Extent of a complete selected weights and optimizer page.
pub const PAGE_BYTES: usize = 52;

const DEPTH: u8 = 5;
const FANOUT: usize = 16;
const CHILDREN_OFFSET: usize = 16;
const EMPTY: [u8; 32] = [0; 32];

/// A bounded read of the current root or one immutable record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordAddress {
    Current,
    Node([u8; 32]),
    Page([u8; 32]),
}

/// The application's authoritative root and immutable object capability.
///
/// The caller coordinates root selection and retention before exposing the
/// source. A captured root's records remain available for the reader's lease.
pub trait RecordSource {
    /// Report the full stored extent or absence. If the extent equals
    /// `into.len()`, fill the slice completely. Otherwise the source can
    /// return the extent without reading a body. The caller supplies the
    /// bounded destination and the provider may refuse I/O independently.
    fn read_record(&mut self, address: RecordAddress, into: &mut [u8]) -> io::Result<Option<u64>>;
}

/// The immutable identity of the root held by a reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub cursor: u64,
    pub index_root: [u8; 32],
    pub request_fingerprint: [u8; 32],
}

/// The validated identity of a leased V1 root and its training profile.
///
/// An anchor describes identity. The application retains the referenced
/// records for every operation using the anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotAnchor {
    snapshot: SnapshotInfo,
    profile: [u8; 32],
}

impl SnapshotAnchor {
    /// Return the validated snapshot identity.
    pub fn snapshot(self) -> SnapshotInfo {
        self.snapshot
    }
}

/// A verified page of finite binary64 values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub index: u32,
    pub revision: u64,
    pub weights: [f64; 2],
    pub optimizer: [f64; 2],
}

/// Failure to acquire a root or read a selected record.
#[derive(Debug)]
pub enum Error {
    Source {
        address: RecordAddress,
        error: io::Error,
    },
    MissingRecord {
        address: RecordAddress,
    },
    RecordExtent {
        address: RecordAddress,
        expected: usize,
        actual: u64,
    },
    DigestMismatch {
        address: RecordAddress,
    },
    InvalidRoot,
    ProfileMismatch,
    PageOutOfRange {
        index: u32,
    },
    InvalidNode {
        digest: [u8; 32],
        level: u8,
    },
    InvalidPage {
        index: u32,
    },
    NonFinitePage {
        index: u32,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source { address, error } => write!(f, "source failed for {address:?}: {error}"),
            Self::MissingRecord { address } => write!(f, "missing record {address:?}"),
            Self::RecordExtent {
                address,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "record {address:?} has {actual} bytes, expected {expected}"
                )
            }
            Self::DigestMismatch { address } => write!(f, "digest mismatch for {address:?}"),
            Self::InvalidRoot => f.write_str("invalid sparse checkpoint root"),
            Self::ProfileMismatch => f.write_str("sparse checkpoint profile does not match"),
            Self::PageOutOfRange { index } => write!(f, "page {index} is outside the sparse index"),
            Self::InvalidNode { level, .. } => {
                write!(f, "invalid sparse checkpoint node at level {level}")
            }
            Self::InvalidPage { index } => {
                write!(f, "invalid identity or revision for page {index}")
            }
            Self::NonFinitePage { index } => write!(f, "nonfinite value in page {index}"),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Source { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// A selected-path reader holding the application-supplied source and one root.
pub struct SparseCheckpoint<S> {
    source: S,
    anchor: SnapshotAnchor,
}

impl<S: RecordSource> SparseCheckpoint<S> {
    /// Capture and validate the source's authoritative root.
    pub fn open(mut source: S, expected_profile: [u8; 32]) -> Result<Self, Error> {
        let root = read_fixed::<ROOT_BYTES>(&mut source, RecordAddress::Current)?;
        if sha256(&root[..120]) != field(&root, 120) {
            return Err(Error::DigestMismatch {
                address: RecordAddress::Current,
            });
        }
        if &root[..8] != b"NVROOT01"
            || u16::from_le_bytes(field(&root, 8)) != 1
            || u16::from_le_bytes(field(&root, 10)) != u16::from(DEPTH)
            || u32::from_le_bytes(field(&root, 12)) != LOGICAL_PAGE_COUNT
        {
            return Err(Error::InvalidRoot);
        }
        if field(&root, 24) != expected_profile {
            return Err(Error::ProfileMismatch);
        }
        let snapshot = SnapshotInfo {
            cursor: u64::from_le_bytes(field(&root, 16)),
            index_root: field(&root, 56),
            request_fingerprint: field(&root, 88),
        };
        if (snapshot.cursor == 0) != (snapshot.index_root == EMPTY)
            || (snapshot.cursor == 0 && snapshot.request_fingerprint != EMPTY)
        {
            return Err(Error::InvalidRoot);
        }
        Ok(Self {
            source,
            anchor: SnapshotAnchor {
                snapshot,
                profile: expected_profile,
            },
        })
    }

    /// Return the captured identity without consulting the source.
    pub fn snapshot(&self) -> SnapshotInfo {
        self.anchor.snapshot
    }

    /// Copy the opened root identity for a membership scan under a retained lease.
    pub fn anchor(&self) -> SnapshotAnchor {
        self.anchor
    }

    /// Read one complete page or report a logically absent child.
    pub fn read_page(&mut self, index: u32) -> Result<Option<Page>, Error> {
        if index >= LOGICAL_PAGE_COUNT {
            return Err(Error::PageOutOfRange { index });
        }
        let snapshot = self.snapshot();
        let mut digest = snapshot.index_root;
        for level in (1..=DEPTH).rev() {
            if digest == EMPTY {
                return Ok(None);
            }
            let node = read_node(&mut self.source, digest, level)?;
            let nibble = (index >> (4 * (level - 1))) & (FANOUT as u32 - 1);
            digest = field(&node, CHILDREN_OFFSET + nibble as usize * 32);
        }
        if digest == EMPTY {
            return Ok(None);
        }

        let raw = read_fixed::<PAGE_BYTES>(&mut self.source, RecordAddress::Page(digest))?;
        let revision = u64::from_le_bytes(field(&raw, 12));
        if &raw[..8] != b"NVPG0001"
            || u32::from_le_bytes(field(&raw, 8)) != index
            || !(1..=snapshot.cursor).contains(&revision)
        {
            return Err(Error::InvalidPage { index });
        }
        let values = [20, 28, 36, 44].map(|offset| f64::from_le_bytes(field(&raw, offset)));
        if !values.iter().all(|value| value.is_finite()) {
            return Err(Error::NonFinitePage { index });
        }
        Ok(Some(Page {
            index,
            revision,
            weights: [values[0], values[1]],
            optimizer: [values[2], values[3]],
        }))
    }
}

fn read_node(
    source: &mut impl RecordSource,
    digest: [u8; 32],
    level: u8,
) -> Result<[u8; NODE_BYTES], Error> {
    let node = read_fixed::<NODE_BYTES>(source, RecordAddress::Node(digest))?;
    if &node[..8] != b"NVNODE01" || node[8] != level || node[9..CHILDREN_OFFSET] != [0; 7] {
        return Err(Error::InvalidNode { digest, level });
    }
    Ok(node)
}

fn read_fixed<const N: usize>(
    source: &mut impl RecordSource,
    address: RecordAddress,
) -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    let actual = source
        .read_record(address, &mut bytes)
        .map_err(|error| Error::Source { address, error })?
        .ok_or(Error::MissingRecord { address })?;
    if actual != N as u64 {
        return Err(Error::RecordExtent {
            address,
            expected: N,
            actual,
        });
    }
    match address {
        RecordAddress::Node(digest) | RecordAddress::Page(digest) if sha256(&bytes) != digest => {
            return Err(Error::DigestMismatch { address });
        }
        _ => {}
    }
    Ok(bytes)
}

fn field<const N: usize>(record: &[u8], offset: usize) -> [u8; N] {
    record[offset..offset + N]
        .try_into()
        .expect("wire field has a fixed extent")
}
