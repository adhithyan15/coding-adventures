//! Typed admission for exact binary32 multiplication.

use std::fmt;

use matrix_ir::Graph;

use crate::{
    command::CommandExecutor, AddDriver, BinaryLayout, CommandError, DriverError, Kernel, Readback,
};

/// A validated one-operation MatrixIR graph with F32 vector operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct F32MulPlan {
    pub(super) layout: BinaryLayout,
}

impl F32MulPlan {
    pub fn from_graph(graph: &Graph) -> Result<Self, MulError> {
        let layout =
            BinaryLayout::from_graph(graph, Kernel::F32Mul).ok_or(MulError::InvalidGraph)?;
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
pub enum MulError {
    InvalidGraph,
    Command(CommandError),
}

impl fmt::Display for MulError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan F32 Mul: {self:?}")
    }
}

impl std::error::Error for MulError {}

/// Uses the same command ownership and fence rules as the Add driver.
pub trait MulDriver: AddDriver {
    fn prepare_mul(
        &mut self,
        plan: F32MulPlan,
        inputs: [&[u8]; 2],
    ) -> Result<Self::Command, DriverError>;
}

/// A selected F32 Mul device with a single outstanding command.
pub struct F32MulExecutor<D: MulDriver>(CommandExecutor<D>);

impl<D: MulDriver> F32MulExecutor<D> {
    pub fn new(driver: D) -> Self {
        Self(CommandExecutor::new(driver))
    }

    /// Upload both operands and submit one F32 Mul command.
    pub fn submit(&mut self, plan: F32MulPlan, inputs: [&[u8]; 2]) -> Result<(), MulError> {
        self.0
            .submit(plan.layout, inputs, |driver, inputs| {
                driver.prepare_mul(plan, inputs)
            })
            .map_err(MulError::Command)
    }

    /// Poll or wait for the current command, yielding bytes once.
    pub fn wait(&mut self, timeout_ns: u64) -> Result<Readback, MulError> {
        self.0.wait(timeout_ns).map_err(MulError::Command)
    }
}
