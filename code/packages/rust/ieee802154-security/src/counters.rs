//! Outgoing frame counters that survive a reset.
//!
//! CCM* is safe only while a (key, nonce) pair is never used twice, and the
//! nonce is made of the source address, the frame counter and the security
//! level. A device that forgets its counter when it restarts, and begins at
//! zero again, gives away the XOR of two plaintexts and lets tags be forged.
//!
//! So the counter is not kept here. It is *reserved* in a persistent store, a
//! block at a time, before any value in the block is used:
//!
//! ```text
//! stored record r = "every counter below r may already have been used"
//!
//!   load r ──► store r+N (durably) ──► hand out r, r+1, ... r+N-1
//!                                         │
//!                  reset here ◄───────────┘
//!   load r+N ──► the unused remainder of the old block is skipped, never reused
//! ```
//!
//! Everything fails closed: no record, an unreachable or damaged store, a
//! record that went backwards, or the end of the 32-bit space each yield a
//! typed error and no counter.
//!
//! There is one counter per source address, shared by all of that device's
//! keys. A counter per key *identifier* would repeat nonces whenever two
//! identifiers named the same key.

use crate::SecurityError;
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;

/// The largest counter that may be sent. IEEE 802.15.4 reserves `0xffff_ffff`.
pub const MAX_OUTGOING_FRAME_COUNTER: u32 = u32::MAX - 1;

/// One past the last usable counter, as stored in a record.
const COUNTER_LIMIT: u64 = MAX_OUTGOING_FRAME_COUNTER as u64 + 1;

/// Why a counter store could not do its job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterStoreError {
    /// The store cannot be reached or the write failed.
    Unavailable,
    /// A record exists but cannot be trusted (for example a torn write).
    Corrupt,
    /// The record was not what the caller expected: someone else wrote it.
    Conflict,
}

impl fmt::Display for CounterStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "frame counter store is unavailable",
            Self::Corrupt => "frame counter record is corrupt",
            Self::Conflict => "frame counter record changed concurrently",
        })
    }
}

impl std::error::Error for CounterStoreError {}

/// The persistent record behind the outgoing counters, supplied by the caller.
///
/// A record is one number per source address: the first counter that has *not*
/// been reserved yet.
pub trait FrameCounterStore {
    /// Read the record. `Ok(None)` means there has never been one.
    fn load(&mut self, source_address: u64) -> Result<Option<u64>, CounterStoreError>;

    /// Replace the record only if it still equals `expected`, atomically.
    /// `Ok` promises that the new value will survive a reset.
    fn compare_and_store(
        &mut self,
        source_address: u64,
        expected: Option<u64>,
        reserved_until: u64,
    ) -> Result<(), CounterStoreError>;
}

impl<S: FrameCounterStore + ?Sized> FrameCounterStore for &mut S {
    fn load(&mut self, source_address: u64) -> Result<Option<u64>, CounterStoreError> {
        (**self).load(source_address)
    }

    fn compare_and_store(
        &mut self,
        source_address: u64,
        expected: Option<u64>,
        reserved_until: u64,
    ) -> Result<(), CounterStoreError> {
        (**self).compare_and_store(source_address, expected, reserved_until)
    }
}

/// The right to send one frame.
///
/// Only [`OutgoingFrameCounters`] makes these. A lease is spent by moving it
/// into [`seal_frame`](crate::seal_frame) or
/// [`seal_zigbee`](crate::seal_zigbee). It cannot be cloned, and its counter
/// cannot be read, so it cannot be turned into a second nonce:
///
/// ```compile_fail,E0599
/// use ieee802154_security::{testing::InMemoryFrameCounterStore, OutgoingFrameCounters};
/// use std::num::NonZeroU32;
/// let mut counters =
///     OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
/// counters.provision(1, 0).unwrap();
/// let lease = counters.reserve_next(1).unwrap();
/// let copy = lease.clone();
/// ```
///
/// Spending it twice does not compile:
///
/// ```compile_fail,E0382
/// use ieee802154_security::{
///     seal_zigbee, testing::InMemoryFrameCounterStore, Aes128Key, OutgoingFrameCounters,
/// };
/// use std::num::NonZeroU32;
/// let mut counters =
///     OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
/// counters.provision(1, 0).unwrap();
/// let lease = counters.reserve_next(1).unwrap();
/// let key = Aes128Key::new([0; 16]);
/// seal_zigbee(lease, 0x2d, b"", Some(0), b"first", &key);
/// seal_zigbee(lease, 0x2d, b"", Some(0), b"second", &key);
/// ```
///
/// The counter has no getter:
///
/// ```compile_fail,E0599
/// use ieee802154_security::{testing::InMemoryFrameCounterStore, OutgoingFrameCounters};
/// use std::num::NonZeroU32;
/// let mut counters =
///     OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
/// counters.provision(1, 0).unwrap();
/// let lease = counters.reserve_next(1).unwrap();
/// let counter = lease.value();
/// ```
///
/// ```compile_fail,E0599
/// use ieee802154_security::{testing::InMemoryFrameCounterStore, OutgoingFrameCounters};
/// use std::num::NonZeroU32;
/// let mut counters =
///     OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
/// counters.provision(1, 0).unwrap();
/// let lease = counters.reserve_next(1).unwrap();
/// let counter = lease.frame_counter();
/// ```
///
/// while spending it once does:
///
/// ```
/// use ieee802154_security::{
///     seal_zigbee, testing::InMemoryFrameCounterStore, Aes128Key, OutgoingFrameCounters,
/// };
/// use std::num::NonZeroU32;
/// let mut counters =
///     OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), NonZeroU32::MIN);
/// counters.provision(1, 0).unwrap();
/// let lease = counters.reserve_next(1).unwrap();
/// let key = Aes128Key::new([0; 16]);
/// seal_zigbee(lease, 0x2d, b"", Some(0), b"first", &key).unwrap();
/// ```
#[derive(PartialEq, Eq)]
pub struct OutgoingFrameCounterLease {
    source_address: u64,
    frame_counter: u32,
}

impl fmt::Debug for OutgoingFrameCounterLease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OutgoingFrameCounterLease(..)")
    }
}

impl OutgoingFrameCounterLease {
    /// Consume the lease, yielding the nonce ingredients to a send path.
    pub(crate) fn spend(self) -> (u64, u32) {
        (self.source_address, self.frame_counter)
    }
}

/// The unused part of the block reserved by this instance.
#[derive(Debug, Clone, Copy)]
struct Block {
    next: u64,
    end: u64,
}

/// Hands out strictly increasing frame counters backed by a
/// [`FrameCounterStore`].
#[derive(Debug)]
pub struct OutgoingFrameCounters<S> {
    store: S,
    block_size: NonZeroU32,
    blocks: BTreeMap<u64, Block>,
}

impl<S: FrameCounterStore> OutgoingFrameCounters<S> {
    /// `block_size` trades store writes against counters skipped per reset.
    pub fn new(store: S, block_size: NonZeroU32) -> Self {
        Self {
            store,
            block_size,
            blocks: BTreeMap::new(),
        }
    }

    /// Create the record for a source address that has never sent under its
    /// keys, for instance at commissioning. A missing record is never assumed
    /// to mean this: after a wiped store, install new keys first.
    ///
    /// An existing record is left alone and reported as
    /// [`SecurityError::FrameCounterAlreadyProvisioned`].
    pub fn provision(
        &mut self,
        source_address: u64,
        first_counter: u32,
    ) -> Result<(), SecurityError> {
        self.write(source_address, None, u64::from(first_counter))
            .map_err(|error| match error {
                SecurityError::FrameCounterStore(CounterStoreError::Conflict) => {
                    SecurityError::FrameCounterAlreadyProvisioned
                }
                other => other,
            })
    }

    /// The next counter for `source_address`, reserving a new block first
    /// when the current one is spent.
    pub fn reserve_next(
        &mut self,
        source_address: u64,
    ) -> Result<OutgoingFrameCounterLease, SecurityError> {
        let block = match self.blocks.get(&source_address) {
            Some(block) if block.next < block.end => *block,
            spent => self.reserve_block(source_address, spent.map(|block| block.end))?,
        };
        let frame_counter =
            u32::try_from(block.next).map_err(|_| SecurityError::OutgoingFrameCounterExhausted)?;
        self.blocks.insert(
            source_address,
            Block {
                next: block.next + 1,
                end: block.end,
            },
        );
        Ok(OutgoingFrameCounterLease {
            source_address,
            frame_counter,
        })
    }

    fn reserve_block(
        &mut self,
        source_address: u64,
        previous_end: Option<u64>,
    ) -> Result<Block, SecurityError> {
        let start = self
            .store
            .load(source_address)
            .map_err(SecurityError::FrameCounterStore)?
            .ok_or(SecurityError::FrameCounterUnprovisioned)?;
        if previous_end.is_some_and(|end| start < end) {
            return Err(SecurityError::FrameCounterStoreRegressed);
        }
        if start >= COUNTER_LIMIT {
            return Err(SecurityError::OutgoingFrameCounterExhausted);
        }
        let end = COUNTER_LIMIT.min(start + u64::from(self.block_size.get()));
        self.write(source_address, Some(start), end)?;
        Ok(Block { next: start, end })
    }

    /// Store, then read back: a store that reports success without keeping
    /// the value would otherwise cause reuse after the next reset.
    fn write(
        &mut self,
        source_address: u64,
        expected: Option<u64>,
        value: u64,
    ) -> Result<(), SecurityError> {
        self.store
            .compare_and_store(source_address, expected, value)
            .map_err(SecurityError::FrameCounterStore)?;
        match self.store.load(source_address) {
            Ok(Some(stored)) if stored == value => Ok(()),
            Ok(_) => Err(SecurityError::FrameCounterStoreRegressed),
            Err(error) => Err(SecurityError::FrameCounterStore(error)),
        }
    }
}
