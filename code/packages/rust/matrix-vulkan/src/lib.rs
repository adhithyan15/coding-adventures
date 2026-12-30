//! Selected-device Vulkan compute for a bounded MatrixIR graph.

use std::fmt;

use matrix_ir::{DType, Graph, Op, TensorId};

#[cfg(feature = "native-vulkan")]
pub mod native;

const MAX_WORDS: u32 = 65_536;
const WORD_BYTES: usize = 4;
#[cfg(feature = "native-vulkan")]
const WORKGROUP_WORDS: u32 = 64;

/// A validated one-operation MatrixIR graph with I32 vector operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct I32AddPlan {
    words: u32,
}

impl I32AddPlan {
    pub fn from_graph(graph: &Graph) -> Result<Self, AddError> {
        let (
            [first, second],
            [output],
            [Op::Add {
                lhs,
                rhs,
                output: target,
            }],
            [],
        ) = (
            graph.inputs.as_slice(),
            graph.outputs.as_slice(),
            graph.ops.as_slice(),
            graph.constants.as_slice(),
        )
        else {
            return Err(AddError::InvalidGraph);
        };
        let [first_in_table, second_in_table, output_in_table] = graph.tensors.as_slice() else {
            return Err(AddError::InvalidGraph);
        };
        if first != first_in_table
            || second != second_in_table
            || first.id != TensorId(0)
            || second.id != TensorId(1)
            || output_in_table.id != TensorId(2)
            || *target != *output
            || *output != output_in_table.id
            || !((*lhs == first.id && *rhs == second.id) || (*lhs == second.id && *rhs == first.id))
        {
            return Err(AddError::InvalidGraph);
        }
        let [words] = first.shape.dims.as_slice() else {
            return Err(AddError::InvalidGraph);
        };
        if !(1..=MAX_WORDS).contains(words)
            || graph
                .tensors
                .iter()
                .any(|tensor| tensor.dtype != DType::I32 || tensor.shape != first.shape)
        {
            return Err(AddError::InvalidGraph);
        }
        Ok(Self { words: *words })
    }

    pub fn word_count(self) -> u32 {
        self.words
    }

    pub fn byte_len(self) -> usize {
        self.words as usize * WORD_BYTES
    }

    fn validate_inputs(self, inputs: [&[u8]; 2]) -> Result<(), AddError> {
        for (input, bytes) in inputs.into_iter().enumerate() {
            if bytes.len() != self.byte_len() {
                return Err(AddError::InputLength {
                    input,
                    expected: self.byte_len(),
                    actual: bytes.len(),
                });
            }
        }
        Ok(())
    }
}

/// Failure reported by the selected backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverError {
    Busy,
    Unavailable(&'static str),
    Call { operation: &'static str, code: i32 },
    DeviceLost,
}

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("the Vulkan device already owns a command"),
            Self::Unavailable(reason) => f.write_str(reason),
            Self::Call { operation, code } => write!(f, "{operation} failed ({code})"),
            Self::DeviceLost => f.write_str("Vulkan device lost"),
        }
    }
}

impl std::error::Error for DriverError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceState {
    Pending,
    Complete,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Readback {
    Pending,
    Complete(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddError {
    InvalidGraph,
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

impl fmt::Display for AddError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan I32 Add: {self:?}")
    }
}

impl std::error::Error for AddError {}

/// Driver for the exact Add operation. The command owns its allocations.
/// An ordinary submit rejection leaves the command unsubmitted. A lost
/// device may have consumed it, so its destructor must honor the device's
/// ownership rules. An unfinished or unconfirmed wait retains ownership.
pub trait AddDriver {
    type Command;

    fn prepare(
        &mut self,
        plan: I32AddPlan,
        inputs: [&[u8]; 2],
    ) -> Result<Self::Command, DriverError>;
    fn submit(&mut self, command: &mut Self::Command) -> Result<(), DriverError>;
    fn wait(
        &mut self,
        command: &mut Self::Command,
        timeout_ns: u64,
    ) -> Result<FenceState, DriverError>;
    fn readback(
        &mut self,
        command: &mut Self::Command,
        output: &mut [u8],
    ) -> Result<usize, DriverError>;
}

struct Pending<C> {
    command: C,
    bytes: usize,
}

/// A selected Add device with a single outstanding command.
pub struct I32AddExecutor<D: AddDriver> {
    pending: Option<Pending<D::Command>>,
    driver: D,
    retired: bool,
}

impl<D: AddDriver> I32AddExecutor<D> {
    pub fn new(driver: D) -> Self {
        Self {
            driver,
            pending: None,
            retired: false,
        }
    }

    /// Upload both operands and submit one command.
    pub fn submit(&mut self, plan: I32AddPlan, inputs: [&[u8]; 2]) -> Result<(), AddError> {
        if self.retired {
            return Err(AddError::Retired);
        }
        if self.pending.is_some() {
            return Err(AddError::Busy);
        }
        plan.validate_inputs(inputs)?;
        let mut command = self
            .driver
            .prepare(plan, inputs)
            .map_err(|error| self.mark_loss(error, AddError::Prepare))?;
        self.driver
            .submit(&mut command)
            .map_err(|error| self.mark_loss(error, AddError::Submit))?;
        self.pending = Some(Pending {
            command,
            bytes: plan.byte_len(),
        });
        Ok(())
    }

    /// Poll or wait for the current command, yielding bytes once.
    pub fn wait(&mut self, timeout_ns: u64) -> Result<Readback, AddError> {
        if self.retired {
            return Err(AddError::Retired);
        }
        let pending = self.pending.as_mut().ok_or(AddError::Idle)?;
        match self.driver.wait(&mut pending.command, timeout_ns) {
            Ok(FenceState::Pending) => return Ok(Readback::Pending),
            Ok(FenceState::Complete) => {}
            Err(error) => {
                if error == DriverError::DeviceLost {
                    self.pending = None;
                }
                return Err(self.mark_loss(error, AddError::Wait));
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
            .map_err(|error| self.mark_loss(error, AddError::Readback))?;
        if written != output.len() {
            return Err(AddError::ReadbackLength {
                expected: output.len(),
                actual: written,
            });
        }
        Ok(Readback::Complete(output))
    }

    fn mark_loss(&mut self, error: DriverError, stage: fn(DriverError) -> AddError) -> AddError {
        self.retired |= error == DriverError::DeviceLost;
        stage(error)
    }
}
