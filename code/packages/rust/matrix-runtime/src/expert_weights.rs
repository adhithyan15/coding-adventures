//! Byte-budgeted host cache for immutable expert weights carried by a caller.

use std::{
    collections::{TryReserveError, VecDeque},
    fmt,
};

/// The expert and immutable generation within one model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpertWeightKey {
    pub expert_id: usize,
    pub generation: u64,
}

/// A lookup or fill that could not provide a complete weight payload.
#[derive(Debug)]
pub enum ExpertWeightError<E> {
    /// The requested extent was zero.
    EmptyExtent,
    /// The requested payload exceeds the entire cache budget.
    Oversize { requested: usize, capacity: usize },
    /// An admitted key has a different extent from the request.
    ExtentMismatch { cached: usize, requested: usize },
    /// The source reported a count other than the requested extent.
    CountMismatch { expected: usize, actual: usize },
    /// A single byte slice cannot represent the requested extent.
    UnrepresentableExtent { requested: usize },
    /// Cache metadata or fill memory could not be reserved.
    Allocation(TryReserveError),
    /// The source refused the fill.
    Read(E),
}

impl<E: fmt::Display> fmt::Display for ExpertWeightError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExtent => f.write_str("expert weight extent must be positive"),
            Self::Oversize {
                requested,
                capacity,
            } => write!(
                f,
                "expert weight extent {requested} exceeds cache cap {capacity}"
            ),
            Self::ExtentMismatch { cached, requested } => {
                write!(
                    f,
                    "cached expert extent is {cached} bytes, requested {requested}"
                )
            }
            Self::CountMismatch { expected, actual } => {
                write!(
                    f,
                    "weight source returned {actual} bytes, expected {expected}"
                )
            }
            Self::UnrepresentableExtent { requested } => {
                write!(
                    f,
                    "expert weight extent {requested} exceeds the addressable slice length"
                )
            }
            Self::Allocation(error) => write!(f, "could not reserve expert cache memory: {error}"),
            Self::Read(error) => write!(f, "could not read expert weights: {error}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for ExpertWeightError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Allocation(error) => Some(error),
            Self::Read(error) => Some(error),
            _ => None,
        }
    }
}

struct Entry {
    key: ExpertWeightKey,
    bytes: Vec<u8>,
}

/// One model's immutable weight payloads in least-to-most recent order.
///
/// The capacity counts logical payload bytes. Each fill runs within the
/// capacity by evicting older payloads before allocating its destination.
pub struct ExpertWeightCache {
    capacity_bytes: usize,
    resident_bytes: usize,
    entries: VecDeque<Entry>,
}

impl ExpertWeightCache {
    /// Create an empty cache with the supplied logical payload cap.
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity_bytes,
            resident_bytes: 0,
            entries: VecDeque::new(),
        }
    }

    /// Logical bytes retained after completed fills.
    pub fn resident_bytes(&self) -> usize {
        self.resident_bytes
    }

    /// Borrow a complete payload for this key.
    ///
    /// A matching hit refreshes the entry. A miss supplies an exact-sized
    /// writable slice to `read` after making room. Reporting the exact
    /// extent certifies the complete fill. The callback verifies that the
    /// bytes belong to the key's immutable generation. Earlier evictions
    /// remain in effect if the fill fails.
    pub fn get_or_load<E>(
        &mut self,
        key: ExpertWeightKey,
        extent: usize,
        read: impl FnOnce(ExpertWeightKey, &mut [u8]) -> Result<usize, E>,
    ) -> Result<&[u8], ExpertWeightError<E>> {
        if extent == 0 {
            return Err(ExpertWeightError::EmptyExtent);
        }
        if let Some(index) = self.entries.iter().position(|entry| entry.key == key) {
            let cached = self.entries[index].bytes.len();
            if cached != extent {
                return Err(ExpertWeightError::ExtentMismatch {
                    cached,
                    requested: extent,
                });
            }
            let entry = self.entries.remove(index).expect("found cache entry");
            self.entries.push_back(entry);
        } else {
            if extent > self.capacity_bytes {
                return Err(ExpertWeightError::Oversize {
                    requested: extent,
                    capacity: self.capacity_bytes,
                });
            }
            if extent > isize::MAX as usize {
                return Err(ExpertWeightError::UnrepresentableExtent { requested: extent });
            }
            let remaining = self.capacity_bytes - extent;
            while self.resident_bytes > remaining {
                let evicted = self
                    .entries
                    .pop_front()
                    .expect("accounted resident payload");
                self.resident_bytes -= evicted.bytes.len();
            }

            // Keeping the retained sum at most cap - extent avoids
            // arithmetic overflow while charging the in-flight payload.
            self.entries
                .try_reserve(1)
                .map_err(ExpertWeightError::Allocation)?;
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(extent)
                .map_err(ExpertWeightError::Allocation)?;
            bytes.resize(extent, 0);
            let actual = read(key, &mut bytes).map_err(ExpertWeightError::Read)?;
            if actual != extent {
                return Err(ExpertWeightError::CountMismatch {
                    expected: extent,
                    actual,
                });
            }
            self.resident_bytes += extent;
            self.entries.push_back(Entry { key, bytes });
        }
        Ok(&self.entries.back().expect("completed weight lookup").bytes)
    }
}
