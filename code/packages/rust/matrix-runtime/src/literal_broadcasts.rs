//! Prepare frozen MatrixIR broadcasts for a selected backend profile.

use crate::{tensor_layout::broadcast_into, BackendProfile};
use matrix_ir::{Constant, Graph, IrError, Op, Tensor, TensorId};
use std::fmt;

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_INDEX_STEPS: u64 = 2 * 1024 * 1024;
const MAX_LITERALS: usize = 1024;

/// Aggregate allowance for newly expanded literal bytes and coordinate work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiteralBroadcastBudget {
    /// Maximum added constant payload bytes, capped at 8 MiB.
    pub added_bytes: u64,
    /// Maximum per-element index steps, capped at 2,097,152.
    pub index_steps: u64,
}

impl Default for LiteralBroadcastBudget {
    fn default() -> Self {
        Self {
            added_bytes: MAX_BYTES,
            index_steps: MAX_INDEX_STEPS,
        }
    }
}

/// Work and storage added to the prepared graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiteralBroadcastReport {
    /// Number of broadcasts changed to constants.
    pub folded: usize,
    /// Bytes in the new literal data.
    pub added_bytes: u64,
    /// Charged coordinate work, elements times max(1, rank).
    pub index_steps: u64,
}

/// Why the input graph could not be prepared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiteralBroadcastError {
    /// Existing graph does not satisfy MatrixIR validation.
    InvalidGraph(IrError),
    /// An input or literal disagrees with its tensor-table descriptor.
    InvalidTensorDescriptor(TensorId),
    /// A tensor has more than one definition.
    AmbiguousTensor(TensorId),
    /// A fresh index, tensor size, or allocation does not fit.
    Capacity,
    /// Planned materializations exceed the byte, work, or count limits.
    BudgetExceeded,
}

impl fmt::Display for LiteralBroadcastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGraph(e) => write!(f, "invalid MatrixIR graph: {e:?}"),
            Self::InvalidTensorDescriptor(id) => {
                write!(f, "inconsistent tensor descriptor {}", id.0)
            }
            Self::AmbiguousTensor(id) => write!(f, "tensor {} has multiple definitions", id.0),
            Self::Capacity => f.write_str("literal broadcast exceeds addressable capacity"),
            Self::BudgetExceeded => f.write_str("literal broadcast preparation exceeds its budget"),
        }
    }
}

impl std::error::Error for LiteralBroadcastError {}

#[derive(Clone, Copy)]
enum Definition {
    Runtime,
    Literal(usize),
}

struct Replacement {
    operation: usize,
    source: usize,
    output: TensorId,
    bytes: usize,
}

/// Prepare static broadcasts when the selected profile supports Const but not
/// Broadcast. Dynamic broadcasts and already-supported operations remain intact.
///
/// This opt-in pass preserves all existing tensor IDs and graph bindings.
/// If preparation is unnecessary, it returns without validating the graph.
/// The graph's logical contents remain unchanged when preparation fails.
pub fn materialize_literal_broadcasts(
    graph: &mut Graph,
    target: &BackendProfile,
    budget: LiteralBroadcastBudget,
) -> Result<LiteralBroadcastReport, LiteralBroadcastError> {
    let constant = Op::Const {
        constant: 0,
        output: TensorId(0),
    };
    let mut report = LiteralBroadcastReport::default();
    if !supports_op(target, &constant)
        || !graph
            .ops
            .iter()
            .any(|op| matches!(op, Op::Broadcast { .. }) && !supports_op(target, op))
    {
        return Ok(report);
    }

    let definitions = definitions(graph)?;
    let mut plan = Vec::new();
    reserve(&mut plan, graph.ops.len().min(MAX_LITERALS))?;
    for (operation, op) in graph.ops.iter().enumerate() {
        let Op::Broadcast { input, output, .. } = op else {
            continue;
        };
        let Some(Definition::Literal(source)) = definitions[input.0 as usize] else {
            continue;
        };
        let expanded = &graph.tensors[output.0 as usize];
        if !supports_tensor(target, expanded) {
            continue;
        }
        let elements = expanded
            .shape
            .numel()
            .ok_or(LiteralBroadcastError::Capacity)?;
        if elements == 0 {
            continue;
        }
        let bytes = expanded
            .shape
            .byte_size(expanded.dtype)
            .ok_or(LiteralBroadcastError::Capacity)?;
        let index_steps = elements
            .checked_mul(expanded.shape.rank().max(1) as u64)
            .ok_or(LiteralBroadcastError::BudgetExceeded)?;
        charge(&mut report, budget, bytes, index_steps)?;
        let bytes = usize::try_from(bytes).map_err(|_| LiteralBroadcastError::Capacity)?;
        plan.push(Replacement {
            operation,
            source,
            output: *output,
            bytes,
        });
    }
    if plan.is_empty() {
        return Ok(report);
    }

    // Check every new identifier and materialize the complete plan before
    // publishing any literal or replacing any operation.
    let mut staged = Vec::new();
    reserve(&mut staged, plan.len())?;
    check_fresh_indices(graph.tensors.len(), plan.len())?;
    check_fresh_indices(graph.constants.len(), plan.len())?;
    for (index, replacement) in plan.iter().enumerate() {
        let source = &graph.constants[replacement.source];
        let mut expanded = graph.tensors[replacement.output.0 as usize].clone();
        expanded.id = TensorId((graph.tensors.len() + index) as u32);
        let mut bytes = Vec::new();
        reserve(&mut bytes, replacement.bytes)?;
        bytes.resize(replacement.bytes, 0);
        broadcast_into(
            &source.bytes,
            &source.tensor.shape.dims,
            &expanded.shape.dims,
            expanded.dtype.size_bytes(),
            &mut bytes,
        );
        let literal = Constant {
            tensor: expanded.clone(),
            bytes,
        };
        staged.push((expanded, literal));
    }
    reserve(&mut graph.tensors, plan.len())?;
    reserve(&mut graph.constants, plan.len())?;
    for (replacement, (tensor, literal)) in plan.into_iter().zip(staged) {
        let constant = graph.constants.len() as u32;
        graph.tensors.push(tensor);
        graph.constants.push(literal);
        graph.ops[replacement.operation] = Op::Const {
            constant,
            output: replacement.output,
        };
    }
    Ok(report)
}

fn supports_op(profile: &BackendProfile, op: &Op) -> bool {
    profile.supported_ops & (1u32 << op.wire_tag()) != 0
}

fn supports_tensor(profile: &BackendProfile, tensor: &Tensor) -> bool {
    profile.supported_dtypes & (1u8 << tensor.dtype.wire_tag()) != 0
        && tensor.shape.rank() <= usize::from(profile.max_tensor_rank)
        && tensor.shape.dims.iter().all(|&d| d <= profile.max_dim)
}

fn define(
    definitions: &mut [Option<Definition>],
    id: TensorId,
    definition: Definition,
) -> Result<(), LiteralBroadcastError> {
    let slot = definitions
        .get_mut(id.0 as usize)
        .ok_or(LiteralBroadcastError::InvalidTensorDescriptor(id))?;
    if slot.replace(definition).is_some() {
        return Err(LiteralBroadcastError::AmbiguousTensor(id));
    }
    Ok(())
}

fn definitions(graph: &Graph) -> Result<Vec<Option<Definition>>, LiteralBroadcastError> {
    let mut definitions = Vec::new();
    reserve(&mut definitions, graph.tensors.len())?;
    definitions.resize(graph.tensors.len(), None);
    for input in &graph.inputs {
        if graph.tensor(input.id) != Some(input) {
            return Err(LiteralBroadcastError::InvalidTensorDescriptor(input.id));
        }
        define(&mut definitions, input.id, Definition::Runtime)?;
    }
    for (index, c) in graph.constants.iter().enumerate() {
        if graph.tensor(c.tensor.id) != Some(&c.tensor)
            || c.tensor.shape.byte_size(c.tensor.dtype) != Some(c.bytes.len() as u64)
        {
            return Err(LiteralBroadcastError::InvalidTensorDescriptor(c.tensor.id));
        }
        define(&mut definitions, c.tensor.id, Definition::Literal(index))?;
    }
    for op in &graph.ops {
        let origin = match op {
            Op::Const { constant, .. } => Definition::Literal(*constant as usize),
            _ => Definition::Runtime,
        };
        define(&mut definitions, op.output(), origin)?;
    }
    // The ordinary validator handles same-rank broadcast rules, declared
    // output types, constant slots, and topological order. The checks
    // above guarantee unambiguous provenance and safe literal indices.
    graph
        .validate()
        .map_err(LiteralBroadcastError::InvalidGraph)?;
    Ok(definitions)
}

fn charge(
    report: &mut LiteralBroadcastReport,
    budget: LiteralBroadcastBudget,
    bytes: u64,
    steps: u64,
) -> Result<(), LiteralBroadcastError> {
    let new_bytes = report
        .added_bytes
        .checked_add(bytes)
        .ok_or(LiteralBroadcastError::BudgetExceeded)?;
    let new_steps = report
        .index_steps
        .checked_add(steps)
        .ok_or(LiteralBroadcastError::BudgetExceeded)?;
    if new_bytes > budget.added_bytes.min(MAX_BYTES)
        || new_steps > budget.index_steps.min(MAX_INDEX_STEPS)
        || report.folded == MAX_LITERALS
    {
        return Err(LiteralBroadcastError::BudgetExceeded);
    }
    report.folded += 1;
    report.added_bytes = new_bytes;
    report.index_steps = new_steps;
    Ok(())
}

fn check_fresh_indices(current: usize, additional: usize) -> Result<(), LiteralBroadcastError> {
    current
        .checked_add(additional - 1)
        .and_then(|last| u32::try_from(last).ok())
        .ok_or(LiteralBroadcastError::Capacity)?;
    Ok(())
}

fn reserve<T>(destination: &mut Vec<T>, additional: usize) -> Result<(), LiteralBroadcastError> {
    destination
        .try_reserve_exact(additional)
        .map_err(|_| LiteralBroadcastError::Capacity)
}
