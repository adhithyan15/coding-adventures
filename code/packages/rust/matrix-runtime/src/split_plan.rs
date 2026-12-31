//! Bounded two-executor placement search using the ordinary emitter.

use crate::{plan, planner::emit_fixed_placement, PlanError, RegisteredExecutor, Registry};
use compute_ir::{
    ComputeGraph, ExecutorId, PlacedOp, PlacedTensor, PlacementScore, PlacementScoreError,
    CPU_EXECUTOR,
};
use matrix_ir::{DType, Graph, Op, Tensor, TensorId};
use std::collections::{HashMap, HashSet};

const MAX_OPS: usize = 64;
const MAX_TENSORS: usize = 128;
const MAX_CHOICES: usize = 8;
const MAX_TENSOR_RANK: usize = 4;
// Individual tensor extent supported by the current native dispatchers.
const MAX_TENSOR_BYTES: u64 = 16 * 1024 * 1024;

/// The exact selected schedule and its logical placement estimates.
#[derive(Debug)]
pub struct SplitPlacement {
    plan: ComputeGraph,
    score: PlacementScore,
    ordinary: bool,
}

impl SplitPlacement {
    /// Borrow the exact plan, including the event layout and final residencies.
    pub fn plan(&self) -> &ComputeGraph {
        &self.plan
    }

    /// Consume the selection and pass its plan to a caller-owned executor.
    pub fn into_plan(self) -> ComputeGraph {
        self.plan
    }

    /// Estimates and logical footprints of the exact selected plan.
    pub fn score(&self) -> &PlacementScore {
        &self.score
    }

    /// Whether the exact ordinary result was selected.
    pub fn uses_ordinary_plan(&self) -> bool {
        self.ordinary
    }
}

/// A workload, inventory, or budget refused by bounded split planning.
#[derive(Debug)]
pub enum SplitPlanError {
    InvalidGraph(matrix_ir::IrError),
    GraphLimit {
        field: &'static str,
        actual: usize,
        maximum: usize,
    },
    TooManyChoices {
        actual: usize,
        maximum: usize,
    },
    UnsupportedLiteralIngress,
    UnsupportedOperation {
        op_index: usize,
    },
    UnsupportedTensor {
        tensor: TensorId,
    },
    InvalidInput {
        tensor: TensorId,
    },
    NonCanonicalOutput {
        op_index: usize,
        expected: TensorId,
        actual: TensorId,
    },
    InvalidAccelerator {
        executor: ExecutorId,
    },
    UnavailableExecutor {
        executor: ExecutorId,
    },
    UnavailableBandwidth {
        executor: ExecutorId,
    },
    BudgetOutsidePair {
        executor: ExecutorId,
    },
    NoCapableExecutor {
        op_index: usize,
    },
    Planning(PlanError),
    InvalidPlan(PlacementScoreError),
    LayoutMismatch,
    NoPlacementFits {
        executor: ExecutorId,
        required_peak_bytes: u64,
        available_bytes: u64,
    },
}

/// Search at most 256 CPU and accelerator assignments and select the lowest
/// emitted serialized estimate whose logical peaks fit the supplied caps.
///
/// A missing cap leaves that executor unrestricted. The original ordinary
/// result comes first when eligible, then the assignment masks in ascending
/// order. The selected plan keeps observable outputs at their final
/// residencies. This function only plans and accounts for explicit buffers.
///
/// The bounded workload is F32 Add, Neg and MatMul with host input ingress.
/// Both compute executors must be healthy and registered. See MX04 for the
/// shape, graph-size, and capability rules.
pub fn plan_split(
    graph: &Graph,
    registry: &Registry,
    accelerator: ExecutorId,
    available_bytes: &HashMap<ExecutorId, u64>,
) -> Result<SplitPlacement, SplitPlanError> {
    validate_workload(graph)?;
    if accelerator == CPU_EXECUTOR {
        return Err(SplitPlanError::InvalidAccelerator {
            executor: accelerator,
        });
    }
    let cpu = eligible_executor(registry, CPU_EXECUTOR)?;
    let device = eligible_executor(registry, accelerator)?;
    if let Some(executor) = available_bytes
        .keys()
        .copied()
        .filter(|id| *id != CPU_EXECUTOR && *id != accelerator)
        .min()
    {
        return Err(SplitPlanError::BudgetOutsidePair { executor });
    }

    let mut assignments = Vec::with_capacity(graph.ops.len());
    let mut choices = Vec::new();
    for (index, op) in graph.ops.iter().enumerate() {
        let runs_on_cpu = supports(graph, op, cpu);
        let runs_on_device = supports(graph, op, device);
        match (runs_on_cpu, runs_on_device) {
            (false, false) => return Err(SplitPlanError::NoCapableExecutor { op_index: index }),
            (true, true) => choices.push(index),
            _ => {}
        }
        assignments.push(if runs_on_cpu {
            CPU_EXECUTOR
        } else {
            accelerator
        });
    }
    if choices.len() > MAX_CHOICES {
        return Err(SplitPlanError::TooManyChoices {
            actual: choices.len(),
            maximum: MAX_CHOICES,
        });
    }

    let mut winner: Option<SplitPlacement> = None;
    let mut first_refusal = None;
    let mut consider = |candidate, ordinary| {
        let score = check_candidate(graph, &candidate)?;
        if let Some(refusal) = budget_refusal(&score, available_bytes) {
            first_refusal.get_or_insert(refusal);
        } else if winner.as_ref().is_none_or(|best| {
            score.serial_estimated_ns.unwrap_or(0) < best.score.serial_estimated_ns.unwrap_or(0)
        }) {
            winner = Some(SplitPlacement {
                plan: candidate,
                score,
                ordinary,
            });
        }
        Ok(())
    };

    let ordinary = plan(graph, registry).map_err(SplitPlanError::Planning)?;
    let ordinary_assignments = ordinary.ops.iter().filter_map(|event| match event {
        PlacedOp::Compute { executor, .. } => Some(*executor),
        _ => None,
    });
    if ordinary_assignments.enumerate().all(|(index, executor)| {
        assignments.get(index).is_some_and(|&default| {
            executor == default || (executor == accelerator && choices.contains(&index))
        })
    }) {
        consider(ordinary, true)?;
    }

    for mask in 0..(1 << choices.len()) {
        for (bit, &index) in choices.iter().enumerate() {
            assignments[index] = if mask & (1 << bit) == 0 {
                CPU_EXECUTOR
            } else {
                accelerator
            };
        }
        let candidate = emit_fixed_placement(graph, registry, &assignments)
            .map_err(SplitPlanError::Planning)?;
        consider(candidate, false)?;
    }
    winner.ok_or_else(|| first_refusal.expect("at least one assignment was considered"))
}

fn eligible_executor(
    registry: &Registry,
    executor: ExecutorId,
) -> Result<&RegisteredExecutor, SplitPlanError> {
    let record = registry
        .get(executor)
        .filter(|entry| entry.healthy)
        .ok_or(SplitPlanError::UnavailableExecutor { executor })?;
    if record.profile.host_to_device_bw == 0 || record.profile.device_to_host_bw == 0 {
        return Err(SplitPlanError::UnavailableBandwidth { executor });
    }
    Ok(record)
}

fn validate_workload(graph: &Graph) -> Result<(), SplitPlanError> {
    for (field, actual, maximum) in [
        ("operations", graph.ops.len(), MAX_OPS),
        ("tensors", graph.tensors.len(), MAX_TENSORS),
        ("inputs", graph.inputs.len(), MAX_TENSORS),
        ("outputs", graph.outputs.len(), MAX_TENSORS),
    ] {
        if actual > maximum {
            return Err(SplitPlanError::GraphLimit {
                field,
                actual,
                maximum,
            });
        }
    }
    if !graph.constants.is_empty() {
        return Err(SplitPlanError::UnsupportedLiteralIngress);
    }
    for (op_index, op) in graph.ops.iter().enumerate() {
        if !matches!(op, Op::Add { .. } | Op::Neg { .. } | Op::MatMul { .. }) {
            return Err(SplitPlanError::UnsupportedOperation { op_index });
        }
    }
    for tensor in &graph.tensors {
        if tensor.dtype != DType::F32
            || tensor.shape.rank() > MAX_TENSOR_RANK
            || !tensor
                .shape
                .byte_size(tensor.dtype)
                .is_some_and(|n| n <= MAX_TENSOR_BYTES)
        {
            return Err(SplitPlanError::UnsupportedTensor { tensor: tensor.id });
        }
    }
    graph.validate().map_err(SplitPlanError::InvalidGraph)?;
    let mut inputs = HashSet::new();
    for input in &graph.inputs {
        if input.id.0 as usize >= graph.inputs.len()
            || graph.tensor(input.id) != Some(input)
            || !inputs.insert(input.id)
        {
            return Err(SplitPlanError::InvalidInput { tensor: input.id });
        }
    }
    // This workload has no literals. MX01 reserves the first IDs for
    // inputs and assigns each subsequent operation the next fresh ID.
    for (op_index, op) in graph.ops.iter().enumerate() {
        let expected = TensorId((graph.inputs.len() + op_index) as u32);
        let actual = op.output();
        if actual != expected {
            return Err(SplitPlanError::NonCanonicalOutput {
                op_index,
                expected,
                actual,
            });
        }
    }
    Ok(())
}

fn supports(graph: &Graph, op: &Op, executor: &RegisteredExecutor) -> bool {
    executor.supports_op(op.wire_tag())
        && executor.supports_dtype(DType::F32.wire_tag())
        && executor.profile.gflops_f32 > 0
        && op.inputs().into_iter().chain([op.output()]).all(|id| {
            graph.tensor(id).is_some_and(|tensor| {
                tensor.shape.rank() <= usize::from(executor.profile.max_tensor_rank)
                    && tensor
                        .shape
                        .dims
                        .iter()
                        .all(|&dim| dim <= executor.profile.max_dim)
            })
        })
}

fn budget_refusal(
    score: &PlacementScore,
    caps: &HashMap<ExecutorId, u64>,
) -> Option<SplitPlanError> {
    score.executors.iter().find_map(|(&executor, footprint)| {
        let &available_bytes = caps.get(&executor)?;
        let required_peak_bytes = footprint.peak_live_bytes;
        (required_peak_bytes > available_bytes).then_some(SplitPlanError::NoPlacementFits {
            executor,
            required_peak_bytes,
            available_bytes,
        })
    })
}

fn check_candidate(graph: &Graph, plan: &ComputeGraph) -> Result<PlacementScore, SplitPlanError> {
    let score = plan
        .placement_score()
        .map_err(SplitPlanError::InvalidPlan)?;
    if plan.inputs.len() != graph.inputs.len()
        || plan.tensors.len() != graph.tensors.len()
        || plan.outputs.len() != graph.outputs.len()
        || !plan.constants.is_empty()
        || !graph
            .tensors
            .iter()
            .zip(&plan.tensors)
            .all(|(source, placed)| same_tensor(source, placed))
    {
        return Err(SplitPlanError::LayoutMismatch);
    }
    let mut current = HashMap::new();
    let mut writer = HashMap::new();
    for (input, placed) in graph.inputs.iter().zip(&plan.inputs) {
        if !same_tensor(input, placed) || placed.residency.executor != CPU_EXECUTOR {
            return Err(SplitPlanError::LayoutMismatch);
        }
        current.insert(placed.id, placed.residency);
        writer.insert(placed.residency, placed.id);
    }
    let mut source_ops = graph.ops.iter();
    for event in &plan.ops {
        let (tensor, at) = match event {
            PlacedOp::Compute { op, .. } => {
                if source_ops.next() != Some(op) {
                    return Err(SplitPlanError::LayoutMismatch);
                }
                let id = op.output();
                (id, plan.tensors[id.0 as usize].residency)
            }
            PlacedOp::Transfer { tensor, dst, .. } => (*tensor, *dst),
            PlacedOp::Alloc { residency, .. } | PlacedOp::Free { residency } => {
                writer.remove(residency);
                continue;
            }
        };
        current.insert(tensor, at);
        writer.insert(at, tensor);
    }
    if source_ops.next().is_some() {
        return Err(SplitPlanError::LayoutMismatch);
    }
    for (&id, placed) in graph.outputs.iter().zip(&plan.outputs) {
        if !graph
            .tensor(id)
            .is_some_and(|source| same_tensor(source, placed))
            || current.get(&id) != Some(&placed.residency)
            || writer.get(&placed.residency) != Some(&id)
        {
            return Err(SplitPlanError::LayoutMismatch);
        }
    }
    Ok(score)
}

fn same_tensor(source: &Tensor, placed: &PlacedTensor) -> bool {
    source.id == placed.id && source.dtype == placed.dtype && source.shape == placed.shape
}

#[cfg(test)]
mod tests;
