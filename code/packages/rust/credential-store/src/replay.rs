//! The replay-ceiling table (RAD02 6.4.11): for each sender and key, the
//! highest frame counter accepted, so that an old frame is never accepted
//! again.
//!
//! The whole table is **one record**, kept without a fallback: an older table
//! must never come back. Two rules do the work:
//!
//! 1. a frame is delivered only after a table whose ceiling covers it
//!    committed and sealed; and
//! 2. an entry leaves only by retiring its whole key, in one write that also
//!    records the retirement.
//!
//! Payload layout: `"RPL1" | entries u16 | retired u16 |` entries of
//! `sender 8, key id 1, key check 8, ceiling 8` and retirements of
//! `key id 1, key check 8`.
//!
//! As with the counter region there is no reset or format here:
//!
//! ```compile_fail
//! use credential_store::replay::ReplayStore;
//! use credential_store::fake::FakeFlash;
//! fn factory_reset(table: &mut ReplayStore<'_, &mut FakeFlash, 4, 4>) {
//!     table.reset(mono_clock::Wait::NoWait);
//! }
//! ```

use mono_clock::Wait;

use crate::flash::FlashRegion;
use crate::layout::{Config, ConfigError, PAYLOAD_MAX};
use crate::mutant::mutant;
use crate::store::{Opened, RotatingStore, Written};

/// The record kind of a replay table.
const KIND: u8 = 0xC2;
const MAGIC: [u8; 4] = *b"RPL1";
const HEAD: usize = 8;
const ENTRY: usize = 25;
const RETIRED: usize = 9;

/// A key, named by its identifier and a one-way check value of the key itself
/// (never by a sequence number that wraps).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeyRef {
    /// The protocol's key identifier.
    pub id: u8,
    /// A one-way check value computed from the key.
    pub check: [u8; 8],
}

/// Shows the identifier only. The check value is derived from the key and
/// does not belong in a log.
impl core::fmt::Debug for KeyRef {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("KeyRef")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A sender's address, for example an 802.15.4 extended address.
pub type Sender = [u8; 8];

#[derive(Clone, Copy)]
struct Entry {
    sender: Sender,
    key: KeyRef,
    /// The ceiling on flash: frames up to here are covered.
    stored: u64,
    /// The highest counter accepted in this run.
    highest: u64,
}

#[derive(Clone, Copy)]
struct Table<const E: usize, const K: usize> {
    entries: [Option<Entry>; E],
    retired: [Option<KeyRef>; K],
}

/// The fixed parameters of a replay store.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReplayConfig {
    /// Slots, at least 3.
    pub slots: u8,
    /// Whole erase blocks per slot.
    pub blocks_per_slot: u16,
    /// How far ahead of an accepted counter the ceiling is reserved.
    pub reserve: u64,
}

impl ReplayConfig {
    /// Bytes of the largest table of `entries` entries and `retired` keys.
    pub const fn payload_len(entries: usize, retired: usize) -> usize {
        HEAD + ENTRY * entries + RETIRED * retired
    }

    pub(crate) fn store(&self, entries: usize, retired: usize) -> Result<Config, ConfigError> {
        let len = Self::payload_len(entries, retired);
        if entries == 0 || retired == 0 || len > usize::from(PAYLOAD_MAX) {
            return Err(ConfigError::Profile);
        }
        Ok(Config {
            slots: self.slots,
            blocks_per_slot: self.blocks_per_slot,
            kind: KIND,
            // At most `PAYLOAD_MAX`, checked above.
            payload_max: len as u16,
            keep_fallback: false,
        })
    }
}

/// The empty table as a record: what provisioning writes first.
#[cfg(any(test, feature = "provisioning"))]
pub(crate) fn empty_record() -> [u8; HEAD] {
    let mut out = [0; HEAD];
    out[..4].copy_from_slice(&MAGIC);
    out
}

/// Why a frame is not delivered, or a change not made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReplayError {
    /// Blank, or an empty record: provisioning has not happened.
    NotProvisioned,
    /// The record is lost. Nothing is delivered from any sender.
    Corrupt,
    /// The store does not say, could not seal, or the table is malformed.
    Unavailable,
    /// Not open, or closed after a write that did not commit and seal.
    NotOpen,
    /// The key is retired.
    Retired,
    /// No entry: only admission makes one.
    NoEntry,
    /// The counter is not above the highest accepted.
    Replayed,
    /// The sender already has an entry under this key.
    Exists,
    /// No room.
    Full,
    /// The table did not commit and seal; open again.
    NotCommitted,
}

/// The replay check of RAD02 6.4.11 over one region.
pub struct ReplayStore<'a, F: FlashRegion, const E: usize, const K: usize> {
    pub(crate) store: RotatingStore<'a, F>,
    encode: &'a mut [u8],
    reserve: u64,
    table: Table<E, K>,
    ready: bool,
}

impl<'a, F: FlashRegion, const E: usize, const K: usize> ReplayStore<'a, F, E, K> {
    const NONE: Table<E, K> = Table {
        entries: [None; E],
        retired: [None; K],
    };

    /// `work` must hold `Config::workspace_len` and `encode`
    /// `ReplayConfig::payload_len(E, K)` bytes.
    pub fn new(
        flash: F,
        config: ReplayConfig,
        work: &'a mut [u8],
        encode: &'a mut [u8],
    ) -> Result<Self, ConfigError> {
        let store = RotatingStore::new(flash, config.store(E, K)?, work)?;
        Self::over(store, config.reserve, encode)
    }

    pub(crate) fn over(
        store: RotatingStore<'a, F>,
        reserve: u64,
        encode: &'a mut [u8],
    ) -> Result<Self, ConfigError> {
        if encode.len() < ReplayConfig::payload_len(E, K) {
            return Err(ConfigError::Buffer);
        }
        Ok(ReplayStore {
            store,
            encode,
            reserve,
            table: Self::NONE,
            ready: false,
        })
    }

    fn decode(bytes: &[u8]) -> Option<Table<E, K>> {
        if bytes.len() < HEAD || bytes[..4] != MAGIC {
            return None;
        }
        let entries = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
        let retired = usize::from(u16::from_le_bytes([bytes[6], bytes[7]]));
        if entries > E || retired > K || bytes.len() != ReplayConfig::payload_len(entries, retired)
        {
            return None;
        }
        let eight = |at: usize| {
            let mut out = [0; 8];
            out.copy_from_slice(&bytes[at..at + 8]);
            out
        };
        let key = |at: usize| KeyRef {
            id: bytes[at],
            check: eight(at + 1),
        };
        let mut table = Self::NONE;
        for (i, slot) in table.entries.iter_mut().take(entries).enumerate() {
            let at = HEAD + i * ENTRY;
            let ceiling = u64::from_le_bytes(eight(at + 17));
            *slot = Some(Entry {
                sender: eight(at),
                key: key(at + 8),
                stored: ceiling,
                highest: ceiling,
            });
        }
        for (i, slot) in table.retired.iter_mut().take(retired).enumerate() {
            *slot = Some(key(HEAD + entries * ENTRY + i * RETIRED));
        }
        Some(table)
    }

    /// Reads the table. Frames at or below a stored ceiling are then refused.
    pub fn open(&mut self, wait: Wait) -> Result<(), ReplayError> {
        self.ready = false;
        self.table = Self::NONE;
        let empty_is_a_table = mutant!(self.store.mutants, EmptyAsZero);
        let table = match self.store.open(wait) {
            Opened::Current { record, report } if report.sealed => {
                if record.is_empty() && empty_is_a_table {
                    Self::NONE
                } else if record.is_empty() {
                    return Err(ReplayError::NotProvisioned);
                } else {
                    Self::decode(record).ok_or(ReplayError::Unavailable)?
                }
            }
            Opened::Current { .. } | Opened::Unknown => return Err(ReplayError::Unavailable),
            Opened::Unformatted => {
                if mutant!(self.store.mutants, FormatOnUnformatted) {
                    let _ = self.store.format(wait);
                }
                return Err(ReplayError::NotProvisioned);
            }
            Opened::Corrupt => return Err(ReplayError::Corrupt),
        };
        self.table = table;
        self.ready = true;
        Ok(())
    }

    /// Writes `table`. Anything but committed and sealed closes the store.
    fn commit(&mut self, table: &Table<E, K>, wait: Wait) -> Result<(), ReplayError> {
        let mut at = HEAD;
        let mut entries = 0u16;
        for e in table.entries.iter().flatten() {
            self.encode[at..at + 8].copy_from_slice(&e.sender);
            self.encode[at + 8] = e.key.id;
            self.encode[at + 9..at + 17].copy_from_slice(&e.key.check);
            self.encode[at + 17..at + 25].copy_from_slice(&e.stored.to_le_bytes());
            at += ENTRY;
            entries += 1;
        }
        let mut retired = 0u16;
        for k in table.retired.iter().flatten() {
            self.encode[at] = k.id;
            self.encode[at + 1..at + 9].copy_from_slice(&k.check);
            at += RETIRED;
            retired += 1;
        }
        self.encode[..4].copy_from_slice(&MAGIC);
        self.encode[4..6].copy_from_slice(&entries.to_le_bytes());
        self.encode[6..8].copy_from_slice(&retired.to_le_bytes());
        match self.store.write(&self.encode[..at], wait) {
            Ok(Written::Committed { sealed: true }) => Ok(()),
            Ok(Written::Committed { sealed: false })
                if mutant!(self.store.mutants, DeliverUnsealed) =>
            {
                Ok(())
            }
            _ => {
                self.ready = false;
                Err(ReplayError::NotCommitted)
            }
        }
    }

    fn is_retired(&self, key: KeyRef) -> bool {
        // By check value alone: the same key under another identifier is the
        // same key.
        self.table
            .retired
            .iter()
            .flatten()
            .any(|k| k.check == key.check)
    }

    /// An entry belongs to a sender **and the key itself**: it is matched on
    /// the check value, not on `key.id`. That is stricter than going by the
    /// spec's "key identifier": a new key that reuses one does not inherit the
    /// old key's entry, and the same key under another one does not get a
    /// fresh window (RAD02 6.4.11: a recorded check value reuses its entries).
    fn find(&self, sender: Sender, key: KeyRef) -> Option<usize> {
        self.table
            .entries
            .iter()
            .position(|e| matches!(e, Some(e) if e.sender == sender && e.key.check == key.check))
    }

    /// The highest counter accepted (or covered) for a sender under a key.
    pub fn highest(&self, sender: Sender, key: KeyRef) -> Option<u64> {
        self.find(sender, key)
            .and_then(|i| self.table.entries[i])
            .map(|e| e.highest)
    }

    /// Whether an authenticated frame with `counter` may be delivered now.
    /// `Ok` means deliver.
    pub fn accept(
        &mut self,
        sender: Sender,
        key: KeyRef,
        counter: u64,
        wait: Wait,
    ) -> Result<(), ReplayError> {
        if !self.ready {
            return Err(ReplayError::NotOpen);
        }
        if self.is_retired(key) {
            return Err(ReplayError::Retired);
        }
        let found = self.find(sender, key);
        let (i, mut entry) = match found.and_then(|i| self.table.entries[i].map(|e| (i, e))) {
            Some(pair) => pair,
            None if mutant!(self.store.mutants, AbsentIsNew) => {
                let free = self.table.entries.iter().position(Option::is_none);
                let entry = Entry {
                    sender,
                    key,
                    stored: 0,
                    highest: 0,
                };
                (free.ok_or(ReplayError::Full)?, entry)
            }
            None => return Err(ReplayError::NoEntry),
        };
        if counter <= entry.highest {
            return Err(ReplayError::Replayed);
        }
        if counter > entry.stored {
            entry.stored = counter.saturating_add(self.reserve);
            let mut next = self.table;
            if mutant!(self.store.mutants, RaiseDropsOthers) {
                next.entries = [None; E];
            }
            next.entries[i] = Some(entry);
            self.commit(&next, wait)?;
            if mutant!(self.store.mutants, RaiseDropsOthers) {
                self.table = next;
            }
        }
        entry.highest = counter;
        self.table.entries[i] = Some(entry);
        Ok(())
    }

    /// Admission: the only way to a new entry. The caller has already checked
    /// that the frame authenticates under an accepted key and, where the
    /// protocol has a freshness exchange, that it succeeded; `start` is the
    /// proven counter, or else the frame's. `Ok` means the entry is committed
    /// and the admitting frame may be delivered.
    pub fn admit(
        &mut self,
        sender: Sender,
        key: KeyRef,
        start: u64,
        wait: Wait,
    ) -> Result<(), ReplayError> {
        if !self.ready {
            return Err(ReplayError::NotOpen);
        }
        if self.is_retired(key) && !mutant!(self.store.mutants, AdmitRetired) {
            return Err(ReplayError::Retired);
        }
        let existing = self.find(sender, key);
        let i = match existing {
            // Installing a recorded key again reuses its entry.
            Some(i) if mutant!(self.store.mutants, ReinstallIsFresh) => i,
            Some(_) => return Err(ReplayError::Exists),
            None => self
                .table
                .entries
                .iter()
                .position(Option::is_none)
                .ok_or(ReplayError::Full)?,
        };
        let entry = Entry {
            sender,
            key,
            stored: start.saturating_add(self.reserve),
            highest: start,
        };
        let mut next = self.table;
        next.entries[i] = Some(entry);
        let committed = self.commit(&next, wait);
        if !mutant!(self.store.mutants, DeliverBeforeAdmit) {
            committed?;
        }
        self.table = next;
        Ok(())
    }

    /// Retires a whole key: one write removes all its entries and records the
    /// retirement. Until it has committed, the ceilings stay in force.
    pub fn retire(&mut self, key: KeyRef, wait: Wait) -> Result<(), ReplayError> {
        if !self.ready {
            return Err(ReplayError::NotOpen);
        }
        if self.is_retired(key) {
            return Ok(());
        }
        let mut next = self.table;
        for e in next.entries.iter_mut() {
            if matches!(e, Some(e) if e.key.check == key.check) {
                *e = None;
            }
        }
        if !mutant!(self.store.mutants, RemoveWithoutRecord) {
            let free = next
                .retired
                .iter()
                .position(Option::is_none)
                .ok_or(ReplayError::Full)?;
            next.retired[free] = Some(key);
        }
        if mutant!(self.store.mutants, DropBeforeCommit) {
            self.table = next;
            let committed = self.commit(&next, wait);
            self.ready = true;
            return committed;
        }
        self.commit(&next, wait)?;
        self.table = next;
        Ok(())
    }
}
