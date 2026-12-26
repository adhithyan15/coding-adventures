//! # record-log
//!
//! A crash-safe, append-only log of checksummed records
//! (spec `code/specs/DQ00-record-log.md`).
//!
//! ## The promise
//!
//! *If [`Log::append`] returned `Ok`, the record is there after any crash.*
//! Everything else in the crate exists to keep that promise honest: a record
//! is checksummed so that half of one is never mistaken for a whole one, the
//! medium is synced before `append` returns, and damage that cannot be an
//! interrupted last write makes [`Log::open`] refuse rather than guess.
//!
//! One record is the unit of atomicity. A user writes one state transition per
//! record and never needs a multi-record transaction.
//!
//! ## The medium
//!
//! Storage is injected through [`LogMedium`]: a fixed number of equal
//! *segments*, each of which can be appended to, synced and erased as a whole.
//! That is what files and NOR flash have in common.
//!
//! ```text
//!   segment 0        segment 1        segment 2       segment 3
//!   [hdr r r r r ]   [hdr r r      ]  (erased)        (erased)
//!    generation 4     generation 5     free            free
//! ```
//!
//! Segments are ordered by the *generation* in their header, not by their
//! number. When the newest is full, a free one is started. When space runs
//! low, [`Log::compact`] writes the live state as a *snapshot* into fresh
//! segments and erases the old ones.
//!
//! ## Example
//!
//! ```
//! # #[cfg(feature = "fake")] {
//! use record_log::{Entry, Geometry, Log, LogLimits, MemoryMedium};
//!
//! let geometry = Geometry { segments: 4, segment_bytes: 256, erased: 0xFF, write_unit: 1 };
//! let limits = LogLimits { max_record: 64, reserve_segments: 1 };
//! let mut medium = MemoryMedium::new(geometry);
//!
//! let (mut log, _) = Log::open(&mut medium, limits, &mut |_, _| {}).unwrap();
//! log.append(b"took order 7").unwrap(); // durable once this returns
//! drop(log); // "crash"
//!
//! let mut seen = Vec::new();
//! Log::open(&mut medium, limits, &mut |_, entry| {
//!     if let Entry::Record(bytes) = entry {
//!         seen.push(bytes.to_vec());
//!     }
//! })
//! .unwrap();
//! assert_eq!(seen, [b"took order 7".to_vec()]);
//! # }
//! ```
//!
//! ## What it does not promise
//!
//! CRC-32 detects accidents, not tampering. A bit flip in the very last
//! acknowledged record cannot be told from a torn write, and that record is
//! dropped as [`Tail::Torn`].

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod crc;
mod format;
mod log;
mod medium;
mod recovery;
mod segment;
mod store;

#[cfg(feature = "fake")]
mod fake;
#[cfg(feature = "fake")]
mod fake_store;

#[cfg(test)]
mod property_tests;

pub use crate::log::{
    Entry, Log, LogError, LogLimits, Lsn, Position, RecordReader, Recovery, SnapshotSource, Tail,
};
pub use crate::medium::{Geometry, LogMedium};
pub use crate::store::{LogSource, RecordSource, RecordStore};

#[cfg(feature = "fake")]
pub use crate::fake::{FaultyMedium, MediumEffect, MediumError, MediumOp, MemoryMedium};
#[cfg(feature = "fake")]
pub use crate::fake_store::{FaultyRecordStore, StoreEffect, StoreOp};

/// The CRC-32 used on the medium (IEEE 802.3, reflected, as in zlib).
///
/// Public so that a medium, a test or another tool reading the format does not
/// need a second copy of it.
///
/// ```
/// assert_eq!(record_log::crc32(b"123456789"), 0xCBF4_3926);
/// ```
pub fn crc32(data: &[u8]) -> u32 {
    crc::Crc32::new().update(data).finish()
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(all(doctest, feature = "fake"))]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
