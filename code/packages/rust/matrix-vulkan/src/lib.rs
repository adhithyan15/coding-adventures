//! Selected-device Vulkan compute for bounded MatrixIR graphs.

use std::fmt;

use matrix_ir::{DType, Graph, Op, TensorId};

mod affine;
mod command;
mod float_add;
mod multiply;

pub use affine::{F32AffineDriver, F32AffineError, F32AffineExecutor, F32AffinePlan};
pub use command::CommandError;
use command::CommandExecutor;
pub use float_add::{F32AddDriver, F32AddError, F32AddExecutor, F32AddPlan};
pub use multiply::{F32MulExecutor, F32MulPlan, MulDriver, MulError};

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
        let layout =
            BinaryLayout::from_graph(graph, Kernel::I32Add).ok_or(AddError::InvalidGraph)?;
        Ok(Self {
            words: layout.words,
        })
    }

    pub fn word_count(self) -> u32 {
        self.words
    }

    pub fn byte_len(self) -> usize {
        self.layout().byte_len()
    }

    fn layout(self) -> BinaryLayout {
        BinaryLayout { words: self.words }
    }
}

#[derive(Clone, Copy)]
enum Kernel {
    I32Add,
    F32Mul,
    F32Add,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BinaryLayout {
    words: u32,
}

impl BinaryLayout {
    fn from_graph(graph: &Graph, kernel: Kernel) -> Option<Self> {
        let ([first, second], [output], [op], []) = (
            graph.inputs.as_slice(),
            graph.outputs.as_slice(),
            graph.ops.as_slice(),
            graph.constants.as_slice(),
        ) else {
            return None;
        };
        let (lhs, rhs, target, dtype) = match (kernel, op) {
            (Kernel::I32Add, Op::Add { lhs, rhs, output }) => (*lhs, *rhs, *output, DType::I32),
            (Kernel::F32Mul, Op::Mul { lhs, rhs, output }) => (*lhs, *rhs, *output, DType::F32),
            (Kernel::F32Add, Op::Add { lhs, rhs, output }) => (*lhs, *rhs, *output, DType::F32),
            _ => return None,
        };
        let [first_in_table, second_in_table, output_in_table] = graph.tensors.as_slice() else {
            return None;
        };
        if first != first_in_table
            || second != second_in_table
            || first.id != TensorId(0)
            || second.id != TensorId(1)
            || output_in_table.id != TensorId(2)
            || target != *output
            || *output != output_in_table.id
            || !((lhs == first.id && rhs == second.id) || (lhs == second.id && rhs == first.id))
        {
            return None;
        }
        let [words] = first.shape.dims.as_slice() else {
            return None;
        };
        if !(1..=MAX_WORDS).contains(words)
            || graph
                .tensors
                .iter()
                .any(|tensor| tensor.dtype != dtype || tensor.shape != first.shape)
        {
            return None;
        }
        Some(Self { words: *words })
    }

    fn byte_len(self) -> usize {
        self.words as usize * WORD_BYTES
    }

    fn validate_inputs<const INPUTS: usize>(
        self,
        inputs: [&[u8]; INPUTS],
    ) -> Result<(), CommandError> {
        for (input, bytes) in inputs.into_iter().enumerate() {
            if bytes.len() != self.byte_len() {
                return Err(CommandError::InputLength {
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

impl From<CommandError> for AddError {
    fn from(error: CommandError) -> Self {
        match error {
            CommandError::InputLength {
                input,
                expected,
                actual,
            } => Self::InputLength {
                input,
                expected,
                actual,
            },
            CommandError::Busy => Self::Busy,
            CommandError::Idle => Self::Idle,
            CommandError::Retired => Self::Retired,
            CommandError::Prepare(error) => Self::Prepare(error),
            CommandError::Submit(error) => Self::Submit(error),
            CommandError::Wait(error) => Self::Wait(error),
            CommandError::Readback(error) => Self::Readback(error),
            CommandError::ReadbackLength { expected, actual } => {
                Self::ReadbackLength { expected, actual }
            }
        }
    }
}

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

/// A selected Add device with a single outstanding command.
pub struct I32AddExecutor<D: AddDriver>(CommandExecutor<D>);

impl<D: AddDriver> I32AddExecutor<D> {
    pub fn new(driver: D) -> Self {
        Self(CommandExecutor::new(driver))
    }

    /// Upload both operands and submit one command.
    pub fn submit(&mut self, plan: I32AddPlan, inputs: [&[u8]; 2]) -> Result<(), AddError> {
        self.0
            .submit(plan.layout(), inputs, |driver, inputs| {
                driver.prepare(plan, inputs)
            })
            .map_err(AddError::from)
    }

    /// Poll or wait for the current command, yielding bytes once.
    pub fn wait(&mut self, timeout_ns: u64) -> Result<Readback, AddError> {
        self.0.wait(timeout_ns).map_err(AddError::from)
    }
}
