//! Port 4: a log on a disk that tears, fills and loses power.
//!
//! A *crash* stops the store: every call fails until [`FakeJournal::reboot`],
//! which is the program starting again and finding what survived.

use alloc::vec::Vec;

use fault_plan::FaultPlan;

use crate::{JournalError, JournalStore};

/// The operations a fault can be aimed at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JournalOp {
    Load,
    Append,
    Replace,
    Truncate,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum JournalEffect {
    /// The call fails and nothing changes.
    Fail(JournalError),
    /// Power is lost before the call does anything.
    Crash,
    /// Power is lost part way: an append keeps its first `keep` bytes (a torn
    /// tail); a replace keeps the whole old log.
    Torn { keep: usize },
    /// The change is made durable, then power is lost before anyone hears.
    DoneThenCrash,
    /// The log now holds these bytes instead (another version wrote it).
    Rewritten(Vec<u8>),
}

/// What the store reports while the power is off.
const DOWN: JournalError = JournalError::Os(-1);

/// The most bytes the fake keeps.
const CAPACITY: usize = 32 * 1024 * 1024;

/// The journal fake.
#[derive(Default)]
pub struct FakeJournal {
    bytes: Vec<u8>,
    crashed: bool,
    plan: FaultPlan<JournalOp, JournalEffect>,
}

/// How a change should go.
enum Change {
    Whole,
    ThenCrash,
    Torn(usize),
}

impl FakeJournal {
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that already holds `bytes`: the disk after a restart.
    pub fn holding(bytes: Vec<u8>) -> Self {
        FakeJournal {
            bytes,
            ..Self::default()
        }
    }

    pub fn inject(&mut self, op: JournalOp, effect: JournalEffect) {
        self.plan.queue(op, effect);
    }

    /// Lets `skip` calls of `op` through first, to cut between any two.
    pub fn inject_after(&mut self, op: JournalOp, skip: u32, effect: JournalEffect) {
        self.plan.queue_after(op, skip, effect);
    }

    /// What is on the disk, whatever the program believes.
    pub fn durable(&self) -> &[u8] {
        &self.bytes
    }

    pub fn reboot(&mut self) {
        self.crashed = false;
    }

    fn start(&mut self, op: JournalOp) -> Result<Change, JournalError> {
        if self.crashed {
            return Err(DOWN);
        }
        match self.plan.next(op) {
            Some(JournalEffect::Fail(error)) => Err(error),
            Some(JournalEffect::Crash) => {
                self.crashed = true;
                Err(DOWN)
            }
            Some(JournalEffect::Torn { keep }) => {
                self.crashed = true;
                Ok(Change::Torn(keep))
            }
            Some(JournalEffect::DoneThenCrash) => {
                self.crashed = true;
                Ok(Change::ThenCrash)
            }
            Some(JournalEffect::Rewritten(bytes)) => {
                self.bytes = bytes;
                Ok(Change::Whole)
            }
            None => Ok(Change::Whole),
        }
    }
}

impl JournalStore for FakeJournal {
    fn load(&mut self) -> Result<Vec<u8>, JournalError> {
        match self.start(JournalOp::Load)? {
            Change::Whole => Ok(self.bytes.clone()),
            Change::ThenCrash | Change::Torn(_) => Err(DOWN),
        }
    }

    fn append(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        let change = self.start(JournalOp::Append)?;
        if bytes.len() > CAPACITY.saturating_sub(self.bytes.len()) {
            return Err(JournalError::Full);
        }
        match change {
            Change::Torn(keep) => {
                self.bytes
                    .extend_from_slice(&bytes[..keep.min(bytes.len())]);
                Err(DOWN)
            }
            Change::ThenCrash => {
                self.bytes.extend_from_slice(bytes);
                Err(DOWN)
            }
            Change::Whole => {
                self.bytes.extend_from_slice(bytes);
                Ok(())
            }
        }
    }

    fn replace(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        let change = self.start(JournalOp::Replace)?;
        if bytes.len() > CAPACITY {
            return Err(JournalError::Full);
        }
        match change {
            Change::Torn(keep) => {
                // Writing over the old log in place loses it to a crash.
                if flawed!(replace_in_two_steps) {
                    self.bytes = bytes[..keep.min(bytes.len())].to_vec();
                }
                Err(DOWN)
            }
            Change::ThenCrash => {
                self.bytes = bytes.to_vec();
                Err(DOWN)
            }
            Change::Whole => {
                self.bytes = bytes.to_vec();
                Ok(())
            }
        }
    }

    fn truncate(&mut self, len: usize) -> Result<(), JournalError> {
        match self.start(JournalOp::Truncate)? {
            Change::Torn(_) => Err(DOWN),
            Change::ThenCrash => {
                self.bytes.truncate(len);
                Err(DOWN)
            }
            Change::Whole => {
                self.bytes.truncate(len);
                Ok(())
            }
        }
    }
}
