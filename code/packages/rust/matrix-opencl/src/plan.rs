//! Admission produces a bounded transaction before invoking any driver calls.

use std::collections::{HashMap, HashSet};

use compute_ir::{BufferId, ComputeGraph, ExecutorId, PlacedOp, PlacedTensor};
use matrix_ir::{DType, Op, TensorId};

use crate::{extent, Failure, MAX_DIMENSION, MAX_OPERATIONS, MAX_RANK, MAX_RESIDENT, MAX_TENSORS};

pub(super) struct DispatchPlan<'a> {
    pub(super) commands: Vec<Command<'a>>,
}

pub(super) enum Command<'a> {
    Allocate {
        buffer: BufferId,
        length: usize,
        initial: Option<&'a [u8]>,
    },
    Free(BufferId),
    Binary {
        kernel: BinaryKernel,
        lhs: BufferId,
        rhs: BufferId,
        output: BufferId,
        elements: usize,
        op_index: u32,
    },
}

#[derive(Clone, Copy)]
pub(super) enum BinaryKernel {
    Add,
    Mul,
}

impl BinaryKernel {
    fn admit(op: &Op, multiply: bool) -> Option<(Self, [TensorId; 3])> {
        match *op {
            Op::Add { lhs, rhs, output } => Some((Self::Add, [lhs, rhs, output])),
            Op::Mul { lhs, rhs, output } if multiply => Some((Self::Mul, [lhs, rhs, output])),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Add => "Add",
            Self::Mul => "Mul",
        }
    }
}

/// Simulate lifetimes and limits before touching any actual buffer.
struct Admission<'a> {
    commands: Vec<Command<'a>>,
    capacities: HashMap<BufferId, usize>,
    staged: HashSet<BufferId>,
    replaceable: HashSet<BufferId>,
    tensors: HashMap<TensorId, BufferId>,
    declared: HashSet<TensorId>,
    bytes_budgeted: usize,
    buffers_budgeted: usize,
}

impl<'a> DispatchPlan<'a> {
    pub(super) fn new(
        id: ExecutorId,
        graph: &'a ComputeGraph,
        existing: HashMap<BufferId, (usize, bool)>,
        multiply: bool,
    ) -> Result<Self, Failure> {
        if [
            graph.tensors.len(),
            graph.inputs.len(),
            graph.outputs.len(),
            graph.constants.len(),
        ]
        .into_iter()
        .any(|len| len > MAX_TENSORS)
            || graph.ops.len() > MAX_OPERATIONS
        {
            return Err(Failure::limit());
        }
        // Mixed packets keep the full tensor table for stable IDs. Apply
        // device limits to packet references before validating graph lifetimes.
        for tensor in graph.inputs.iter().chain(&graph.outputs) {
            check_local_tensor(id, tensor)?;
            if graph.tensor(tensor.id) != Some(tensor) {
                return Err(Failure::invalid("binding differs from OpenCL tensor table"));
            }
        }
        let check_reference = |tensor| {
            let descriptor = graph
                .tensor(tensor)
                .ok_or_else(|| Failure::invalid("invalid placed OpenCL graph"))?;
            check_local_tensor(id, descriptor)
        };
        for constant in &graph.constants {
            check_reference(constant.tensor)?;
        }
        // Reject unsupported variants before the legacy validator walks
        // their variable-length operands.
        for operation in &graph.ops {
            match operation {
                PlacedOp::Alloc { residency, .. } | PlacedOp::Free { residency }
                    if residency.executor == id => {}
                PlacedOp::Compute { op, executor, .. } if *executor == id => {
                    let (_, tensors) =
                        BinaryKernel::admit(op, multiply).ok_or_else(Failure::unsupported)?;
                    for tensor in tensors {
                        check_reference(tensor)?;
                    }
                }
                _ => return Err(Failure::unsupported()),
            }
        }
        graph
            .validate()
            .map_err(|_| Failure::invalid("invalid placed OpenCL graph"))?;
        let mut admission = Admission {
            commands: Vec::new(),
            bytes_budgeted: existing.values().map(|&(length, _)| length).sum(),
            buffers_budgeted: existing.len(),
            replaceable: existing
                .iter()
                .filter_map(|(&id, &(_, reserved))| reserved.then_some(id))
                .collect(),
            capacities: existing
                .into_iter()
                .map(|(id, (length, _))| (id, length))
                .collect(),
            staged: HashSet::new(),
            tensors: HashMap::new(),
            declared: HashSet::new(),
        };
        for input in &graph.inputs {
            let buffer = input.residency.buffer;
            admission.check_length(buffer, length(input)?)?;
            admission.bind(input.id, buffer)?;
        }
        for constant in &graph.constants {
            let descriptor = graph.tensor(constant.tensor).ok_or_else(Failure::missing)?;
            if descriptor.residency != constant.residency {
                return Err(Failure::invalid("literal differs from OpenCL tensor table"));
            }
            let buffer = descriptor.residency.buffer;
            admission.allocate(buffer, length(descriptor)?, Some(&constant.bytes))?;
            admission.bind(constant.tensor, buffer)?;
        }
        for (index, operation) in graph.ops.iter().enumerate() {
            match operation {
                PlacedOp::Alloc { residency, bytes } if residency.executor == id => {
                    admission.allocate(residency.buffer, extent(*bytes)?, None)?;
                }
                PlacedOp::Free { residency } if residency.executor == id => {
                    admission.free(residency.buffer)?;
                }
                PlacedOp::Compute { op, executor, .. } if *executor == id => {
                    let (kernel, [lhs, rhs, output]) =
                        BinaryKernel::admit(op, multiply).ok_or_else(Failure::unsupported)?;
                    let (left, right, result) = (
                        graph.tensor(lhs).ok_or_else(Failure::missing)?,
                        graph.tensor(rhs).ok_or_else(Failure::missing)?,
                        graph.tensor(output).ok_or_else(Failure::missing)?,
                    );
                    if left.shape != right.shape || left.shape != result.shape {
                        return Err(Failure::invalid(&format!(
                            "OpenCL {} requires equal shapes",
                            kernel.name()
                        )));
                    }
                    admission.binary(kernel, left, right, result, index as u32)?;
                }
                _ => return Err(Failure::unsupported()),
            }
        }
        for output in &graph.outputs {
            let buffer = admission.bound(output.id)?;
            admission.check_length(buffer, length(output)?)?;
        }
        Ok(Self {
            commands: admission.commands,
        })
    }
}

impl<'a> Admission<'a> {
    fn allocate(
        &mut self,
        buffer: BufferId,
        length: usize,
        initial: Option<&'a [u8]>,
    ) -> Result<(), Failure> {
        if self.capacities.contains_key(&buffer) && !self.replaceable.remove(&buffer) {
            return Err(Failure::invalid("OpenCL allocation already live"));
        }
        self.bytes_budgeted += length;
        self.buffers_budgeted += 1;
        if self.bytes_budgeted > MAX_RESIDENT || self.buffers_budgeted > MAX_TENSORS {
            return Err(Failure::limit());
        }
        self.capacities.insert(buffer, length);
        self.staged.insert(buffer);
        self.commands.push(Command::Allocate {
            buffer,
            length,
            initial,
        });
        Ok(())
    }

    fn free(&mut self, buffer: BufferId) -> Result<(), Failure> {
        self.capacities
            .remove(&buffer)
            .ok_or_else(Failure::missing)?;
        self.staged.remove(&buffer);
        self.replaceable.remove(&buffer);
        self.tensors.retain(|_, live| *live != buffer);
        self.commands.push(Command::Free(buffer));
        Ok(())
    }

    fn bind(&mut self, tensor: TensorId, buffer: BufferId) -> Result<(), Failure> {
        if !self.declared.insert(tensor) {
            return Err(Failure::invalid("tensor is defined twice"));
        }
        self.replaceable.remove(&buffer);
        self.tensors.insert(tensor, buffer);
        Ok(())
    }

    fn bound(&self, tensor: TensorId) -> Result<BufferId, Failure> {
        self.tensors
            .get(&tensor)
            .copied()
            .ok_or_else(Failure::missing)
    }

    fn check_length(&self, buffer: BufferId, length: usize) -> Result<(), Failure> {
        if self
            .capacities
            .get(&buffer)
            .is_none_or(|&capacity| capacity < length)
        {
            return Err(Failure::invalid("OpenCL buffer shorter than tensor"));
        }
        Ok(())
    }

    fn binary(
        &mut self,
        kernel: BinaryKernel,
        left: &PlacedTensor,
        right: &PlacedTensor,
        result: &PlacedTensor,
        op_index: u32,
    ) -> Result<(), Failure> {
        let lhs = self.bound(left.id)?;
        let rhs = self.bound(right.id)?;
        let output = result.residency.buffer;
        if !self.staged.contains(&output) || self.tensors.values().any(|&live| live == output) {
            return Err(Failure::invalid(&format!(
                "OpenCL {} needs a distinct staged output",
                kernel.name()
            )));
        }
        let bytes = length(result)?;
        for buffer in [lhs, rhs, output] {
            self.check_length(buffer, bytes)?;
        }
        self.bind(result.id, output)?;
        self.commands.push(Command::Binary {
            kernel,
            lhs,
            rhs,
            output,
            elements: bytes / 4,
            op_index,
        });
        Ok(())
    }
}

fn check_local_tensor(executor: ExecutorId, tensor: &PlacedTensor) -> Result<(), Failure> {
    if tensor.residency.executor != executor || tensor.dtype != DType::F32 {
        return Err(Failure::unsupported());
    }
    if tensor.shape.rank() > MAX_RANK || tensor.shape.dims.iter().any(|&d| d > MAX_DIMENSION) {
        return Err(Failure::limit());
    }
    length(tensor).map(|_| ())
}

fn length(tensor: &PlacedTensor) -> Result<usize, Failure> {
    extent(
        tensor
            .shape
            .byte_size(tensor.dtype)
            .ok_or_else(Failure::limit)?,
    )
}
