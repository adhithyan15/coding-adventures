//! Port 3: a secret store that locks, forgets and fibs.

use fault_plan::FaultPlan;

use crate::{Secret, SecretError, SecretStore, Slot};

/// The operations a fault can be aimed at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SecretOp {
    Load,
    Save,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SecretEffect {
    /// The call fails and nothing changes.
    Fail(SecretError),
    /// Everything is gone before the call runs (the app was reinstalled).
    Lost,
    /// `save` says `Ok` and keeps nothing.
    NotKept,
}

/// The secret store fake.
#[derive(Default)]
pub struct FakeSecrets {
    values: [Option<Secret>; 3],
    plan: FaultPlan<SecretOp, SecretEffect>,
}

fn index(slot: Slot) -> usize {
    match slot {
        Slot::PairedServer => 0,
        Slot::DeviceKey => 1,
        Slot::LanClient => 2,
    }
}

impl FakeSecrets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject(&mut self, op: SecretOp, effect: SecretEffect) {
        self.plan.queue(op, effect);
    }

    /// Applies the faults common to every operation; true if a save should
    /// be silently dropped.
    fn start(&mut self, op: SecretOp) -> Result<bool, SecretError> {
        match self.plan.next(op) {
            Some(SecretEffect::Fail(error)) => Err(error),
            Some(SecretEffect::Lost) => {
                self.values = [None, None, None];
                Ok(false)
            }
            Some(SecretEffect::NotKept) => Ok(true),
            None => Ok(false),
        }
    }
}

impl SecretStore for FakeSecrets {
    fn load(&mut self, slot: Slot) -> Result<Option<Secret>, SecretError> {
        self.start(SecretOp::Load)?;
        Ok(self.values[index(slot)].clone())
    }

    fn save(&mut self, slot: Slot, value: &Secret) -> Result<(), SecretError> {
        if !self.start(SecretOp::Save)? {
            self.values[index(slot)] = Some(value.clone());
        }
        Ok(())
    }

    fn delete(&mut self, slot: Slot) -> Result<(), SecretError> {
        self.start(SecretOp::Delete)?;
        self.values[index(slot)] = None;
        Ok(())
    }
}
