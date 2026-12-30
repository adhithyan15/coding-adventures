//! Typed admission for exact binary32 addition.

use std::fmt;

use matrix_ir::Graph;

use crate::{
    command::CommandExecutor, AddDriver, BinaryLayout, CommandError, DriverError, Kernel, Readback,
};

/// A validated one-operation MatrixIR graph with F32 vector operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct F32AddPlan {
    pub(super) layout: BinaryLayout,
}

impl F32AddPlan {
    pub fn from_graph(graph: &Graph) -> Result<Self, F32AddError> {
        let layout =
            BinaryLayout::from_graph(graph, Kernel::F32Add).ok_or(F32AddError::InvalidGraph)?;
        Ok(Self { layout })
    }

    pub fn word_count(self) -> u32 {
        self.layout.words
    }

    pub fn byte_len(self) -> usize {
        self.layout.byte_len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum F32AddError {
    InvalidGraph,
    Command(CommandError),
}

impl fmt::Display for F32AddError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan F32 Add: {self:?}")
    }
}

impl std::error::Error for F32AddError {}

/// Uses the same command ownership and fence rules as the Add driver.
pub trait F32AddDriver: AddDriver {
    fn prepare_f32_add(
        &mut self,
        plan: F32AddPlan,
        inputs: [&[u8]; 2],
    ) -> Result<Self::Command, DriverError>;
}

/// A selected F32 Add device with a single outstanding command.
pub struct F32AddExecutor<D: F32AddDriver>(CommandExecutor<D>);

impl<D: F32AddDriver> F32AddExecutor<D> {
    pub fn new(driver: D) -> Self {
        Self(CommandExecutor::new(driver))
    }

    /// Upload both operands and submit one F32 Add command.
    pub fn submit(&mut self, plan: F32AddPlan, inputs: [&[u8]; 2]) -> Result<(), F32AddError> {
        self.0
            .submit(plan.layout, inputs, |driver, inputs| {
                driver.prepare_f32_add(plan, inputs)
            })
            .map_err(F32AddError::Command)
    }

    /// Poll or wait for the current command, yielding bytes once.
    pub fn wait(&mut self, timeout_ns: u64) -> Result<Readback, F32AddError> {
        self.0.wait(timeout_ns).map_err(F32AddError::Command)
    }
}
