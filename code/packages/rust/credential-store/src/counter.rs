//! The counter-region profile (RAD02 6.4.11): frame counters and anything else
//! where a value used twice breaks a cipher.
//!
//! The record is a **ceiling** `S`: every value below `S` may have been used.
//! Every open raises it by the block size `R` before anything is handed out,
//! and every later write raises it by exactly `R` again:
//!
//! ```text
//! record on flash      S          open: first load commits S+R
//! usable               -          then the service stores S+2R
//! usable               S+R .. S+2R
//! ```
//!
//! Two writes, never one of `2R`: the fallback is then at most `R` behind, and
//! the next open's raise covers that.
//!
//! There is deliberately **no reset and no format** here, and no way to reach
//! the flash handle. A factory reset is never given this region:
//!
//! ```compile_fail
//! use credential_store::counter::CounterRegion;
//! use credential_store::fake::FakeFlash;
//! fn factory_reset(region: &mut CounterRegion<'_, &mut FakeFlash>) {
//!     region.reset(mono_clock::Wait::NoWait);
//! }
//! ```
//!
//! ```compile_fail
//! use credential_store::counter::CounterRegion;
//! use credential_store::fake::FakeFlash;
//! fn factory_reset(region: &mut CounterRegion<'_, &mut FakeFlash>) {
//!     region.format(mono_clock::Wait::NoWait);
//! }
//! ```
//!
//! ```compile_fail
//! use credential_store::counter::CounterRegion;
//! use credential_store::fake::FakeFlash;
//! fn factory_reset(region: &mut CounterRegion<'_, &mut FakeFlash>) {
//!     region.forced_reset(mono_clock::Wait::NoWait);
//! }
//! ```

use mono_clock::Wait;

use crate::flash::FlashRegion;
use crate::layout::{Config, ConfigError};
use crate::mutant::mutant;
use crate::store::{Opened, RotatingStore, Written};

/// The record kind of a counter region.
const KIND: u8 = 0xC1;
/// Payload: block size and ceiling.
const PAYLOAD: usize = 16;
/// Two spare slots (RAD02 6.4.11).
const SLOTS_MIN: u8 = 5;

/// The fixed parameters of a counter region.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CounterConfig {
    /// Slots, at least 5.
    pub slots: u8,
    /// Whole erase blocks per slot.
    pub blocks_per_slot: u16,
    /// `R`: the counter service's block size, fixed for the region's life.
    pub block: u64,
    /// The largest ceiling: no value at or above it is ever handed out.
    pub limit: u64,
}

impl CounterConfig {
    /// The store parameters this region uses.
    pub(crate) fn store(&self) -> Result<Config, ConfigError> {
        if self.slots < SLOTS_MIN {
            return Err(ConfigError::TooFewSlots);
        }
        if self.block == 0 || self.block > self.limit {
            return Err(ConfigError::Profile);
        }
        Ok(Config {
            slots: self.slots,
            blocks_per_slot: self.blocks_per_slot,
            kind: KIND,
            payload_max: PAYLOAD as u16,
            keep_fallback: true,
        })
    }

    pub(crate) fn record(&self, ceiling: u64) -> [u8; PAYLOAD] {
        let mut out = [0; PAYLOAD];
        out[..8].copy_from_slice(&self.block.to_le_bytes());
        out[8..].copy_from_slice(&ceiling.to_le_bytes());
        out
    }
}

/// Why no counter value is given.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CounterError {
    /// Blank, or an empty record: provisioning has not happened.
    NotProvisioned,
    /// No slot is valid. Only an operator can provision the region again.
    Corrupt,
    /// The store does not say, could not seal, or a write did not commit.
    /// Open again before anything else.
    Unavailable,
    /// The record was written with another block size, or is malformed.
    Mismatch,
    /// `expected` is not the record, or `new` is not `expected + R`.
    Refused,
    /// The next ceiling would pass the limit. The counter has stopped.
    Exhausted,
    /// Not open.
    NotOpen,
}

#[derive(Clone, Copy)]
struct State {
    ceiling: u64,
    raised: bool,
    recovered: bool,
}

/// The counter adapter. It alone holds the region's handle.
pub struct CounterRegion<'a, F: FlashRegion> {
    pub(crate) store: RotatingStore<'a, F>,
    config: CounterConfig,
    state: Option<State>,
}

impl<'a, F: FlashRegion> CounterRegion<'a, F> {
    /// A region on `flash` with a workspace of at least
    /// `Config::workspace_len` for a 16-byte payload.
    pub fn new(flash: F, config: CounterConfig, work: &'a mut [u8]) -> Result<Self, ConfigError> {
        let store = RotatingStore::new(flash, config.store()?, work)?;
        Ok(Self::over(store, config))
    }

    pub(crate) fn over(store: RotatingStore<'a, F>, config: CounterConfig) -> Self {
        CounterRegion {
            store,
            config,
            state: None,
        }
    }

    /// Opens the region. No value is usable yet: call `load`.
    pub fn open(&mut self, wait: Wait) -> Result<(), CounterError> {
        self.state = None;
        let empty_is_zero = mutant!(self.store.mutants, EmptyAsZero);
        let block = self.config.block;
        let (record, recovered) = match self.store.open(wait) {
            Opened::Current { record, report } if report.sealed => {
                let mut copy = [0; PAYLOAD];
                let len = record.len().min(PAYLOAD);
                copy[..len].copy_from_slice(&record[..len]);
                ((copy, record.len()), report.recovered)
            }
            Opened::Current { .. } | Opened::Unknown => return Err(CounterError::Unavailable),
            Opened::Unformatted => {
                if mutant!(self.store.mutants, FormatOnUnformatted) {
                    let _ = self.store.format(wait);
                }
                if !empty_is_zero {
                    return Err(CounterError::NotProvisioned);
                }
                (([0; PAYLOAD], 0), false)
            }
            Opened::Corrupt => return Err(CounterError::Corrupt),
        };
        let ceiling = match record {
            (_, 0) if empty_is_zero => 0,
            (_, 0) => return Err(CounterError::NotProvisioned),
            (bytes, PAYLOAD) => {
                let mut r = [0; 8];
                let mut s = [0; 8];
                r.copy_from_slice(&bytes[..8]);
                s.copy_from_slice(&bytes[8..]);
                if u64::from_le_bytes(r) != block {
                    return Err(CounterError::Mismatch);
                }
                u64::from_le_bytes(s)
            }
            _ => return Err(CounterError::Mismatch),
        };
        self.state = Some(State {
            ceiling,
            raised: false,
            recovered,
        });
        Ok(())
    }

    /// Writes `ceiling`; the state is dropped unless it committed and sealed.
    fn put(&mut self, state: State, ceiling: u64, wait: Wait) -> Result<(), CounterError> {
        if ceiling > self.config.limit {
            return Err(CounterError::Exhausted);
        }
        let outcome = self.store.write(&self.config.record(ceiling), wait);
        if outcome != Ok(Written::Committed { sealed: true })
            && !mutant!(self.store.mutants, UseBeforeCommit)
        {
            self.state = None;
            return Err(CounterError::Unavailable);
        }
        self.state = Some(State {
            ceiling,
            raised: true,
            ..state
        });
        Ok(())
    }

    /// The service's load. The first one after an open commits `S + R` and
    /// returns it; later ones return the record and commit nothing.
    pub fn load(&mut self, wait: Wait) -> Result<u64, CounterError> {
        let state = self.state.ok_or(CounterError::NotOpen)?;
        if !state.raised || mutant!(self.store.mutants, Load2) {
            let skip = mutant!(self.store.mutants, AlwaysA)
                || (mutant!(self.store.mutants, RaiseOnDoubtOnly) && !state.recovered);
            if skip {
                self.state = Some(State {
                    raised: true,
                    ..state
                });
            } else {
                let raised = state
                    .ceiling
                    .checked_add(self.config.block)
                    .ok_or(CounterError::Exhausted)?;
                self.put(state, raised, wait)?;
            }
        }
        self.state.map(|s| s.ceiling).ok_or(CounterError::NotOpen)
    }

    /// Raises the record from `expected` to `new = expected + R`. The values
    /// below `new` may be used only after this returned `Ok`.
    pub fn compare_and_store(
        &mut self,
        expected: u64,
        new: u64,
        wait: Wait,
    ) -> Result<(), CounterError> {
        let state = self.state.ok_or(CounterError::NotOpen)?;
        if !state.raised {
            return Err(CounterError::NotOpen);
        }
        let mut step = self.config.block;
        if mutant!(self.store.mutants, BigR) || mutant!(self.store.mutants, AlwaysA) {
            step *= 2;
        }
        if expected != state.ceiling || new.checked_sub(expected) != Some(step) {
            return Err(CounterError::Refused);
        }
        self.put(state, new, wait)
    }
}
