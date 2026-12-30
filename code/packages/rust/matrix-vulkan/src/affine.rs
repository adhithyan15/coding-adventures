//! Typed admission for one device-resident binary32 affine layer.

use std::fmt;

use matrix_ir::{DType, Graph, Op, TensorId};

use crate::{
    command::CommandExecutor, AddDriver, BinaryLayout, CommandError, DriverError, Readback,
    MAX_WORDS,
};

/// A validated MatrixIR graph for `sample * coefficient + intercept`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct F32AffinePlan {
    pub(super) layout: BinaryLayout,
}

impl F32AffinePlan {
    pub fn from_graph(graph: &Graph) -> Result<Self, F32AffineError> {
        let ([sample, coefficient, intercept], [out], [product, sum], []) = (
            graph.inputs.as_slice(),
            graph.outputs.as_slice(),
            graph.ops.as_slice(),
            graph.constants.as_slice(),
        ) else {
            return Err(F32AffineError::InvalidGraph);
        };
        let [stored_sample, stored_coefficient, stored_intercept, scaled, prediction] =
            graph.tensors.as_slice()
        else {
            return Err(F32AffineError::InvalidGraph);
        };
        let [words] = sample.shape.dims.as_slice() else {
            return Err(F32AffineError::InvalidGraph);
        };
        if !(1..=MAX_WORDS).contains(words)
            || [sample, coefficient, intercept]
                != [stored_sample, stored_coefficient, stored_intercept]
            || graph.tensors.iter().enumerate().any(|(i, tensor)| {
                tensor.id != TensorId(i as u32)
                    || tensor.dtype != DType::F32
                    || tensor.shape != sample.shape
            })
            || *out != prediction.id
            || !matches!(product, Op::Mul { lhs, rhs, output }
                if *lhs == sample.id && *rhs == coefficient.id && *output == scaled.id)
            || !matches!(sum, Op::Add { lhs, rhs, output }
                if *lhs == scaled.id && *rhs == intercept.id && *output == prediction.id)
        {
            return Err(F32AffineError::InvalidGraph);
        }
        Ok(Self {
            layout: BinaryLayout { words: *words },
        })
    }

    pub fn word_count(self) -> u32 {
        self.layout.words
    }

    pub fn byte_len(self) -> usize {
        self.layout.byte_len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum F32AffineError {
    InvalidGraph,
    Command(CommandError),
}

impl fmt::Display for F32AffineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan F32 affine: {self:?}")
    }
}

impl std::error::Error for F32AffineError {}

/// Prepare the fixed two-operation job in one command with one result.
pub trait F32AffineDriver: AddDriver {
    fn prepare_affine(
        &mut self,
        plan: F32AffinePlan,
        inputs: [&[u8]; 3],
    ) -> Result<Self::Command, DriverError>;
}

/// An explicitly selected affine device with one outstanding command.
pub struct F32AffineExecutor<D: F32AffineDriver>(CommandExecutor<D>);

impl<D: F32AffineDriver> F32AffineExecutor<D> {
    pub fn new(driver: D) -> Self {
        Self(CommandExecutor::new(driver))
    }

    /// Upload sample, coefficient, and intercept, then submit both kernels.
    pub fn submit(
        &mut self,
        plan: F32AffinePlan,
        inputs: [&[u8]; 3],
    ) -> Result<(), F32AffineError> {
        self.0
            .submit(plan.layout, inputs, |driver, inputs| {
                driver.prepare_affine(plan, inputs)
            })
            .map_err(F32AffineError::Command)
    }

    /// Poll or wait for completion, yielding only the prediction.
    pub fn wait(&mut self, timeout_ns: u64) -> Result<Readback, F32AffineError> {
        self.0.wait(timeout_ns).map_err(F32AffineError::Command)
    }
}
