//! Request-boundary availability for logical buffer admission.

use crate::{plan_with_memory_budget, MemoryPlanError, Registry, CPU_EXECUTOR};
use compute_ir::{ComputeGraph, ExecutorId};
use matrix_ir::Graph;
use std::collections::{BTreeSet, HashMap};

/// A caller's logical buffer capacity and disjoint existing charges at one epoch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BufferAvailabilityReading {
    /// Executor that owns this logical allocation capacity.
    pub executor: ExecutorId,
    /// Caller-defined observation boundary.
    pub epoch: u64,
    /// Total logical capacity against which both charges apply.
    pub capacity_bytes: u64,
    /// Capacity already consumed by existing allocations.
    pub occupied_bytes: u64,
    /// Additional commitments that are separate from occupied bytes.
    pub reserved_bytes: u64,
}

/// Readings that cannot establish one complete set of logical buffer caps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvailabilitySnapshotError {
    /// The provider reported an executor outside the requested roster.
    UnexpectedExecutor { executor: ExecutorId },
    /// An executor appeared more than once in the provider's response.
    DuplicateExecutor { executor: ExecutorId },
    /// A reading belongs to a different observation boundary.
    EpochMismatch {
        executor: ExecutorId,
        expected_epoch: u64,
        observed_epoch: u64,
    },
    /// Existing allocations and other commitments exceed the declared capacity.
    Overcommitted {
        executor: ExecutorId,
        capacity_bytes: u64,
        occupied_bytes: u64,
        reserved_bytes: u64,
    },
    /// A requested executor has no reading.
    MissingExecutor { executor: ExecutorId },
}

/// Failure at a distinct stage of availability-bound planning.
#[derive(Clone, Debug)]
pub enum AvailabilityPlanError<E> {
    /// The provider refused the single snapshot request.
    Capture(E),
    /// The response could not establish all requested caps.
    Snapshot(AvailabilitySnapshotError),
    /// Existing memory-admitted placement failed with the validated caps.
    Planning(MemoryPlanError),
}

/// Request one snapshot and pass its validated caps to memory-admitted planning.
///
/// The provider receives ascending healthy executor IDs plus CPU ingress, even
/// when CPU compute is unavailable. Each reading must match the request's
/// epoch. The provider is responsible for coherent measurement and disjoint
/// charges. This call validates the readings before placement and acquires no
/// reservations. Candidate placement retries share the same snapshot.
pub fn plan_with_availability_snapshot<E>(
    graph: &Graph,
    registry: &Registry,
    expected_epoch: u64,
    capture: impl FnOnce(&[ExecutorId]) -> Result<Vec<BufferAvailabilityReading>, E>,
) -> Result<ComputeGraph, AvailabilityPlanError<E>> {
    let required: Vec<_> = registry
        .all()
        .iter()
        .filter(|entry| entry.healthy)
        .map(|entry| entry.id)
        .chain(std::iter::once(CPU_EXECUTOR))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let readings = capture(&required).map_err(AvailabilityPlanError::Capture)?;
    let caps = checked_caps(&required, expected_epoch, readings)
        .map_err(AvailabilityPlanError::Snapshot)?;
    plan_with_memory_budget(graph, registry, &caps).map_err(AvailabilityPlanError::Planning)
}

fn checked_caps(
    required: &[ExecutorId],
    expected_epoch: u64,
    readings: Vec<BufferAvailabilityReading>,
) -> Result<HashMap<ExecutorId, u64>, AvailabilitySnapshotError> {
    let mut available = HashMap::with_capacity(required.len());
    for reading in readings {
        let BufferAvailabilityReading {
            executor,
            epoch,
            capacity_bytes,
            occupied_bytes,
            reserved_bytes,
        } = reading;
        if required.binary_search(&executor).is_err() {
            return Err(AvailabilitySnapshotError::UnexpectedExecutor { executor });
        }
        if available.contains_key(&executor) {
            return Err(AvailabilitySnapshotError::DuplicateExecutor { executor });
        }
        if epoch != expected_epoch {
            return Err(AvailabilitySnapshotError::EpochMismatch {
                executor,
                expected_epoch,
                observed_epoch: epoch,
            });
        }
        // Subtract each charge before processing the next. A mathematical
        // sum that exceeds u64::MAX also exceeds any representable capacity.
        let free = capacity_bytes
            .checked_sub(occupied_bytes)
            .and_then(|remaining| remaining.checked_sub(reserved_bytes))
            .ok_or(AvailabilitySnapshotError::Overcommitted {
                executor,
                capacity_bytes,
                occupied_bytes,
                reserved_bytes,
            })?;
        available.insert(executor, free);
    }
    if let Some(&executor) = required
        .iter()
        .find(|executor| !available.contains_key(executor))
    {
        return Err(AvailabilitySnapshotError::MissingExecutor { executor });
    }
    Ok(available)
}
