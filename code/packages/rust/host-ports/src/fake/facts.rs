//! Port 6: hardware that needs permission, vanishes or talks nonsense.

use alloc::vec::Vec;

use fault_plan::FaultPlan;

use crate::{DeviceFacts, FactsError, HardwareFacts, UsbFacts};

/// The operations a fault can be aimed at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FactsOp {
    Device,
    Usb,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FactsEffect {
    /// The call fails: permission not given, malformed descriptor, and so on.
    Fail(FactsError),
    /// The USB devices are gone from this read on.
    Vanish,
}

/// The hardware facts fake.
#[derive(Default)]
pub struct FakeFacts {
    pub device: DeviceFacts,
    pub usb: Vec<UsbFacts>,
    plan: FaultPlan<FactsOp, FactsEffect>,
}

impl FakeFacts {
    pub fn new(device: DeviceFacts, usb: Vec<UsbFacts>) -> Self {
        FakeFacts {
            device,
            usb,
            plan: FaultPlan::new(),
        }
    }

    pub fn inject(&mut self, op: FactsOp, effect: FactsEffect) {
        self.plan.queue(op, effect);
    }

    fn start(&mut self, op: FactsOp) -> Result<(), FactsError> {
        match self.plan.next(op) {
            Some(FactsEffect::Fail(error)) => Err(error),
            Some(FactsEffect::Vanish) => {
                self.usb.clear();
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl HardwareFacts for FakeFacts {
    fn device(&mut self) -> Result<DeviceFacts, FactsError> {
        self.start(FactsOp::Device)?;
        Ok(self.device.clone())
    }

    fn usb(&mut self) -> Result<Vec<UsbFacts>, FactsError> {
        self.start(FactsOp::Usb)?;
        Ok(self.usb.clone())
    }
}
