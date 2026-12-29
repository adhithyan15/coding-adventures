//! Test support, behind the `testing` feature.
//!
//! **Never enable this in a product.** [`InMemoryFrameCounterStore`] forgets
//! everything when it is dropped: a second instance, or a restart, hands out
//! the same counters again, which repeats CCM* nonces and breaks both
//! confidentiality and authenticity. It exists for tests and simulators.
//!
//! An in-memory [`FrameCounterStore`] that can be told to fail.
//!
//! It stands in for flash or a database in tests and simulators. Dropping an
//! [`OutgoingFrameCounters`](crate::OutgoingFrameCounters) and building a new
//! one over the same store is a reset. It is **not** persistent: never use it
//! to protect a real key.

use crate::{CounterStoreError, FrameCounterStore};
use std::collections::BTreeMap;

/// What goes wrong with the next write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterWriteFault {
    /// Nothing is written and the caller is told so.
    Unavailable,
    /// The value is written but the acknowledgement is lost.
    AcknowledgementLost,
    /// Power fails mid-write: the record is damaged until repaired.
    Torn,
    /// The store claims success and keeps the old value.
    SilentlyDropped,
}

#[derive(Debug, Default)]
pub struct InMemoryFrameCounterStore {
    /// `None` marks a damaged record.
    records: BTreeMap<u64, Option<u64>>,
    next_write_fault: Option<CounterWriteFault>,
    next_load_fails: bool,
}

impl InMemoryFrameCounterStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fail_next_write(&mut self, fault: CounterWriteFault) {
        self.next_write_fault = Some(fault);
    }

    pub fn fail_next_load(&mut self) {
        self.next_load_fails = true;
    }

    /// Set a record directly, to model a repair or a rollback.
    pub fn overwrite(&mut self, source_address: u64, value: u64) {
        self.records.insert(source_address, Some(value));
    }

    pub fn record(&self, source_address: u64) -> Option<u64> {
        self.records.get(&source_address).copied().flatten()
    }
}

impl FrameCounterStore for InMemoryFrameCounterStore {
    fn load(&mut self, source_address: u64) -> Result<Option<u64>, CounterStoreError> {
        if std::mem::take(&mut self.next_load_fails) {
            return Err(CounterStoreError::Unavailable);
        }
        match self.records.get(&source_address) {
            None => Ok(None),
            Some(None) => Err(CounterStoreError::Corrupt),
            Some(Some(value)) => Ok(Some(*value)),
        }
    }

    fn compare_and_store(
        &mut self,
        source_address: u64,
        expected: Option<u64>,
        reserved_until: u64,
    ) -> Result<(), CounterStoreError> {
        let current = match self.records.get(&source_address) {
            None => None,
            Some(None) => return Err(CounterStoreError::Corrupt),
            Some(Some(value)) => Some(*value),
        };
        if current != expected {
            return Err(CounterStoreError::Conflict);
        }
        match self.next_write_fault.take() {
            None => {
                self.records.insert(source_address, Some(reserved_until));
                Ok(())
            }
            Some(CounterWriteFault::Unavailable) => Err(CounterStoreError::Unavailable),
            Some(CounterWriteFault::AcknowledgementLost) => {
                self.records.insert(source_address, Some(reserved_until));
                Err(CounterStoreError::Unavailable)
            }
            Some(CounterWriteFault::Torn) => {
                self.records.insert(source_address, None);
                Err(CounterStoreError::Unavailable)
            }
            Some(CounterWriteFault::SilentlyDropped) => Ok(()),
        }
    }
}
