//! Shared host-side ownership for one dispatched command.

use std::fmt;

use crate::{AddDriver, BinaryLayout, DriverError, FenceState, Readback};

/// Failure at a validated command's submission, completion, or readback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandError {
    InputLength {
        input: usize,
        expected: usize,
        actual: usize,
    },
    Busy,
    Idle,
    Retired,
    Prepare(DriverError),
    Submit(DriverError),
    Wait(DriverError),
    Readback(DriverError),
    ReadbackLength {
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan command: {self:?}")
    }
}

impl std::error::Error for CommandError {}

struct Pending<C> {
    command: C,
    bytes: usize,
}

pub(super) struct CommandExecutor<D: AddDriver> {
    pending: Option<Pending<D::Command>>,
    driver: D,
    retired: bool,
}

impl<D: AddDriver> CommandExecutor<D> {
    pub(super) fn new(driver: D) -> Self {
        Self {
            driver,
            pending: None,
            retired: false,
        }
    }

    pub(super) fn submit<const INPUTS: usize>(
        &mut self,
        layout: BinaryLayout,
        inputs: [&[u8]; INPUTS],
        prepare: impl FnOnce(&mut D, [&[u8]; INPUTS]) -> Result<D::Command, DriverError>,
    ) -> Result<(), CommandError> {
        if self.retired {
            return Err(CommandError::Retired);
        }
        if self.pending.is_some() {
            return Err(CommandError::Busy);
        }
        layout.validate_inputs(inputs)?;
        let mut command = prepare(&mut self.driver, inputs)
            .map_err(|error| self.mark_loss(error, CommandError::Prepare))?;
        self.driver
            .submit(&mut command)
            .map_err(|error| self.mark_loss(error, CommandError::Submit))?;
        self.pending = Some(Pending {
            command,
            bytes: layout.byte_len(),
        });
        Ok(())
    }

    /// Poll or wait for the current command, yielding bytes once.
    pub(super) fn wait(&mut self, timeout_ns: u64) -> Result<Readback, CommandError> {
        if self.retired {
            return Err(CommandError::Retired);
        }
        let pending = self.pending.as_mut().ok_or(CommandError::Idle)?;
        match self.driver.wait(&mut pending.command, timeout_ns) {
            Ok(FenceState::Pending) => return Ok(Readback::Pending),
            Ok(FenceState::Complete) => {}
            Err(error) => {
                if error == DriverError::DeviceLost {
                    self.pending = None;
                }
                return Err(self.mark_loss(error, CommandError::Wait));
            }
        }
        let mut done = self
            .pending
            .take()
            .expect("the completed command is still owned");
        let mut output = vec![0; done.bytes];
        let written = self
            .driver
            .readback(&mut done.command, &mut output)
            .map_err(|error| self.mark_loss(error, CommandError::Readback))?;
        if written != output.len() {
            return Err(CommandError::ReadbackLength {
                expected: output.len(),
                actual: written,
            });
        }
        Ok(Readback::Complete(output))
    }

    fn mark_loss(
        &mut self,
        error: DriverError,
        stage: fn(DriverError) -> CommandError,
    ) -> CommandError {
        self.retired |= error == DriverError::DeviceLost;
        stage(error)
    }
}
