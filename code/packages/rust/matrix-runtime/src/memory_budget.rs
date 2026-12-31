//! Admission against the buffer schedule emitted by the placement planner.
//!
//! The planner's lifetime annotations are the source of truth here. In
//! particular, a tensor's current residency can move before its old buffer
//! is freed, so counting a single buffer per tensor would understate memory.

use crate::{plan, PlanError, Registry};
use compute_ir::{ComputeGraph, ExecutorId, PlacedOp, Residency, CPU_EXECUTOR};
use matrix_ir::{Graph, TensorId};
use std::collections::{BTreeMap, HashMap};

/// Errors from planning with a snapshot of available logical buffer bytes.
#[derive(Clone, Debug)]
pub enum MemoryPlanError {
    /// The ordinary placement planner refused the input or registry.
    Planning(PlanError),
    /// No tried placement fit. These values describe the first exceeded
    /// executor in the original cost-ranked plan.
    BudgetExceeded {
        executor: ExecutorId,
        required_peak_bytes: u64,
        available_bytes: u64,
    },
    /// The input or literal descriptor disagrees with its tensor-table entry.
    IngressMetadataMismatch { tensor: TensorId },
    /// The tensor's logical byte size is not representable as a u64.
    TensorBytesOverflow { tensor: TensorId },
    /// A live-byte total is not representable as a u64.
    LiveBytesOverflow { executor: ExecutorId },
    /// The emitted schedule claimed a residency that was already live.
    DuplicateAllocation { residency: Residency },
    /// The emitted schedule released a residency that was not live.
    UnallocatedFree { residency: Residency },
}

impl From<PlanError> for MemoryPlanError {
    fn from(error: PlanError) -> Self {
        Self::Planning(error)
    }
}

/// Lower using the ordinary planner and admit the plan against a snapshot
/// of available logical buffer bytes.
///
/// A missing snapshot entry leaves that executor unrestricted. A tight budget
/// can exclude a device from compute placement without moving host ingress.
/// If needed, up to one exclusion per executor and one all-CPU candidate are
/// tried. This is a placement heuristic and can miss a mixed plan that fits.
///
/// Budgets cover explicit planned buffers. The function neither reserves
/// memory nor accounts for backend scratch, staging, or concurrent work.
pub fn plan_with_memory_budget(
    graph: &Graph,
    registry: &Registry,
    available_bytes: &HashMap<ExecutorId, u64>,
) -> Result<ComputeGraph, MemoryPlanError> {
    if available_bytes.is_empty() {
        return Ok(plan(graph, registry)?);
    }
    validate_byte_metadata(graph)?;
    let ordinary = plan(graph, registry)?;
    let Some(first) = first_overrun(&ordinary, available_bytes)? else {
        return Ok(ordinary);
    };
    drop(ordinary);

    let mut candidates = registry.clone();
    let mut overrun = first;
    let mut excluded_cpu = false;
    while candidates.get(overrun.executor).is_some_and(|e| e.healthy) {
        candidates.set_healthy(overrun.executor, false);
        excluded_cpu |= overrun.executor == CPU_EXECUTOR;
        let Some(placed) = retry_placement(graph, &candidates)? else {
            break;
        };
        match first_overrun(&placed, available_bytes)? {
            None => return Ok(placed),
            Some(next) => overrun = next,
        }
    }

    // CPU ingress can have a larger peak in a mixed schedule than in an
    // all-CPU schedule because the original ingress remains allocated after
    // an outgoing transfer. Give all-CPU the same budget check before refusal.
    if excluded_cpu {
        let mut cpu_only = registry.clone();
        for executor in registry.all().iter().filter(|e| e.id != CPU_EXECUTOR) {
            cpu_only.set_healthy(executor.id, false);
        }
        if let Some(placed) = retry_placement(graph, &cpu_only)? {
            if first_overrun(&placed, available_bytes)?.is_none() {
                return Ok(placed);
            }
        }
    }

    Err(MemoryPlanError::BudgetExceeded {
        executor: first.executor,
        required_peak_bytes: first.required_peak_bytes,
        available_bytes: first.available_bytes,
    })
}

fn validate_byte_metadata(graph: &Graph) -> Result<(), MemoryPlanError> {
    // Ingress is charged from these descriptors, while the planner sizes
    // transfer destinations from the table. Both must describe the same tensor.
    let ingress = graph
        .inputs
        .iter()
        .chain(graph.constants.iter().map(|literal| &literal.tensor));
    for tensor in ingress {
        if graph.tensor(tensor.id) != Some(tensor) {
            return Err(MemoryPlanError::IngressMetadataMismatch { tensor: tensor.id });
        }
    }
    // The legacy planner substitutes zero when a tensor's size cannot be
    // represented. Reject that case before trusting its allocation schedule.
    for tensor in &graph.tensors {
        if tensor.shape.byte_size(tensor.dtype).is_none() {
            return Err(MemoryPlanError::TensorBytesOverflow { tensor: tensor.id });
        }
    }
    Ok(())
}

fn retry_placement(
    graph: &Graph,
    candidates: &Registry,
) -> Result<Option<ComputeGraph>, MemoryPlanError> {
    match plan(graph, candidates) {
        Ok(placed) => Ok(Some(placed)),
        Err(PlanError::EmptyRegistry | PlanError::NoCapableExecutor { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[derive(Clone, Copy)]
struct Overrun {
    executor: ExecutorId,
    required_peak_bytes: u64,
    available_bytes: u64,
}

fn first_overrun(
    graph: &ComputeGraph,
    available_bytes: &HashMap<ExecutorId, u64>,
) -> Result<Option<Overrun>, MemoryPlanError> {
    for (executor, required_peak_bytes) in allocation_peaks(graph)? {
        if let Some(&available_bytes) = available_bytes.get(&executor) {
            if required_peak_bytes > available_bytes {
                return Ok(Some(Overrun {
                    executor,
                    required_peak_bytes,
                    available_bytes,
                }));
            }
        }
    }
    Ok(None)
}

fn allocation_peaks(graph: &ComputeGraph) -> Result<BTreeMap<ExecutorId, u64>, MemoryPlanError> {
    let mut ledger = AllocationLedger::default();
    for input in &graph.inputs {
        let bytes = input
            .shape
            .byte_size(input.dtype)
            .ok_or(MemoryPlanError::TensorBytesOverflow { tensor: input.id })?;
        ledger.allocate(input.residency, bytes)?;
    }
    for literal in &graph.constants {
        ledger.allocate(literal.residency, literal.bytes.len() as u64)?;
    }
    for op in &graph.ops {
        match op {
            PlacedOp::Alloc { residency, bytes } => ledger.allocate(*residency, *bytes)?,
            PlacedOp::Free { residency } => ledger.free(*residency)?,
            PlacedOp::Compute { .. } | PlacedOp::Transfer { .. } => {
                // Alloc and Free already describe the live buffer overlap.
            }
        }
    }
    Ok(ledger
        .devices
        .into_iter()
        .map(|(id, usage)| (id, usage.peak))
        .collect())
}

#[derive(Default)]
struct Usage {
    live: u64,
    peak: u64,
}

#[derive(Default)]
struct AllocationLedger {
    allocations: HashMap<Residency, u64>,
    devices: BTreeMap<ExecutorId, Usage>,
}

impl AllocationLedger {
    fn allocate(&mut self, residency: Residency, bytes: u64) -> Result<(), MemoryPlanError> {
        if self.allocations.insert(residency, bytes).is_some() {
            return Err(MemoryPlanError::DuplicateAllocation { residency });
        }
        let executor = residency.executor;
        let usage = self.devices.entry(executor).or_default();
        usage.live = usage
            .live
            .checked_add(bytes)
            .ok_or(MemoryPlanError::LiveBytesOverflow { executor })?;
        usage.peak = usage.peak.max(usage.live);
        Ok(())
    }

    fn free(&mut self, residency: Residency) -> Result<(), MemoryPlanError> {
        let bytes = self
            .allocations
            .remove(&residency)
            .ok_or(MemoryPlanError::UnallocatedFree { residency })?;
        let usage = self
            .devices
            .get_mut(&residency.executor)
            .expect("allocation has recorded usage");
        usage.live -= bytes;
        Ok(())
    }
}
