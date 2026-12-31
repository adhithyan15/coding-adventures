//! Select among sealed placements using caller-supplied operation timings.
//!
//! A placement candidate borrows its source workload and registry. A cloned
//! registry can hide compute devices for one plan without changing which
//! physical inventory its executor IDs refer to.

use crate::{plan, PlanError, Registry};
use compute_ir::{ComputeGraph, ExecutorId, PlacementScore, PlacementScoreError};
use matrix_ir::{Graph, TensorId};
use std::{
    collections::{BTreeSet, HashMap},
    ptr,
};

/// A validated plan made by the standard planner from a specific inventory.
pub struct PlacementCandidate<'a> {
    workload: &'a Graph,
    inventory: &'a Registry,
    plan: ComputeGraph,
    score: PlacementScore,
}

impl PlacementCandidate<'_> {
    /// The exact placed graph to associate with captured observations.
    pub fn plan(&self) -> &ComputeGraph {
        &self.plan
    }
}

/// Errors constructing a sealed candidate from the ordinary planner.
#[derive(Clone, Debug)]
pub enum PlacementCandidateError {
    UnknownExecutor { executor: ExecutorId },
    InvalidTensorDefinition { tensor: TensorId },
    Planning(PlanError),
    InvalidPlan(PlacementScoreError),
}

pub(crate) fn placement_candidate<'a>(
    workload: &'a Graph,
    inventory: &'a Registry,
    excluded_from_compute: &[ExecutorId],
) -> Result<PlacementCandidate<'a>, PlacementCandidateError> {
    validate_definitions(workload)?;
    let placed = if excluded_from_compute.is_empty() {
        plan(workload, inventory)
    } else {
        let mut scoped = inventory.clone();
        for &executor in excluded_from_compute {
            if inventory.get(executor).is_none() {
                return Err(PlacementCandidateError::UnknownExecutor { executor });
            }
            scoped.set_healthy(executor, false);
        }
        plan(workload, &scoped)
    }
    .map_err(PlacementCandidateError::Planning)?;
    let score = placed
        .placement_score()
        .map_err(PlacementCandidateError::InvalidPlan)?;
    Ok(PlacementCandidate {
        workload,
        inventory,
        plan: placed,
        score,
    })
}

fn validate_definitions(workload: &Graph) -> Result<(), PlacementCandidateError> {
    // Ingress descriptors and operation results have exactly one logical
    // definition. Validated MatrixIR then receives ordinary planner checks.
    let mut defined = BTreeSet::new();
    let ingress = workload
        .inputs
        .iter()
        .chain(workload.constants.iter().map(|literal| &literal.tensor));
    for tensor in ingress {
        if workload.tensor(tensor.id) != Some(tensor) || !defined.insert(tensor.id) {
            return Err(PlacementCandidateError::InvalidTensorDefinition { tensor: tensor.id });
        }
    }
    for op in &workload.ops {
        let tensor = op.output();
        if workload.tensor(tensor).is_none() || !defined.insert(tensor) {
            return Err(PlacementCandidateError::InvalidTensorDefinition { tensor });
        }
    }
    Ok(())
}

/// One recorded operation. An explicit zero is measured; None is unmeasured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedOp {
    pub op_index: usize,
    pub measured_ns: Option<u64>,
}

/// One candidate and the exact graph and timing data from its observation.
#[derive(Clone, Copy)]
pub struct ObservedCandidate<'a> {
    pub candidate: &'a PlacementCandidate<'a>,
    pub observed_plan: &'a ComputeGraph,
    pub timings: &'a [ObservedOp],
}

/// The winning index and its observed and estimated measurements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedPlacement {
    pub candidate_index: usize,
    pub observed_serial_ns: u64,
    pub score: PlacementScore,
}

/// Errors validating or comparing observed placements.
#[derive(Clone, Debug)]
pub enum ObservedPlacementError {
    EmptyCandidates,
    UnknownBudgetExecutor {
        executor: ExecutorId,
    },
    InventoryMismatch {
        candidate_index: usize,
    },
    WorkloadMismatch {
        candidate_index: usize,
    },
    ObservedPlanMismatch {
        candidate_index: usize,
    },
    UnexpectedObservation {
        candidate_index: usize,
        op_index: usize,
    },
    DuplicateObservation {
        candidate_index: usize,
        op_index: usize,
    },
    UnmeasuredObservation {
        candidate_index: usize,
        op_index: usize,
    },
    MissingObservation {
        candidate_index: usize,
        op_index: usize,
    },
    ObservationOverflow {
        candidate_index: usize,
    },
    NoPlacementFits {
        candidate_index: usize,
        executor: ExecutorId,
        required_peak_bytes: u64,
        available_bytes: u64,
    },
}

/// Choose the shortest observed serialized compute and transfer sum.
///
/// Every observation must be complete and match its candidate's exact plan.
/// Executor limits are inclusive logical live bytes, with no restriction
/// for an executor omitted from the map. Equal sums prefer the first
/// candidate. The selector consumes observations without performing I/O.
pub fn choose_observed_placement(
    candidates: &[ObservedCandidate<'_>],
    available_bytes: &HashMap<ExecutorId, u64>,
) -> Result<ObservedPlacement, ObservedPlacementError> {
    let reference = candidates
        .first()
        .ok_or(ObservedPlacementError::EmptyCandidates)?
        .candidate;
    if let Some(executor) = available_bytes
        .keys()
        .copied()
        .filter(|&id| reference.inventory.get(id).is_none())
        .min()
    {
        return Err(ObservedPlacementError::UnknownBudgetExecutor { executor });
    }

    let mut best: Option<(u64, usize)> = None;
    let mut first_refusal = None;
    for (candidate_index, entry) in candidates.iter().enumerate() {
        let candidate = entry.candidate;
        if !ptr::eq(candidate.inventory, reference.inventory) {
            return Err(ObservedPlacementError::InventoryMismatch { candidate_index });
        }
        if !ptr::eq(candidate.workload, reference.workload)
            && candidate.workload != reference.workload
        {
            return Err(ObservedPlacementError::WorkloadMismatch { candidate_index });
        }
        if !ptr::eq(candidate.plan(), entry.observed_plan)
            && candidate.plan() != entry.observed_plan
        {
            return Err(ObservedPlacementError::ObservedPlanMismatch { candidate_index });
        }
        let measured_ns = observed_serial_ns(candidate_index, &candidate.score, entry.timings)?;
        let over_budget = candidate
            .score
            .executors
            .iter()
            .find_map(|(&executor, footprint)| {
                let limit = *available_bytes.get(&executor)?;
                (footprint.peak_live_bytes > limit).then_some(
                    ObservedPlacementError::NoPlacementFits {
                        candidate_index,
                        executor,
                        required_peak_bytes: footprint.peak_live_bytes,
                        available_bytes: limit,
                    },
                )
            });
        if let Some(refusal) = over_budget {
            first_refusal.get_or_insert(refusal);
        } else if best.is_none_or(|(shortest, _)| measured_ns < shortest) {
            best = Some((measured_ns, candidate_index));
        }
    }

    let (observed_serial_ns, candidate_index) =
        best.ok_or_else(|| first_refusal.unwrap_or(ObservedPlacementError::EmptyCandidates))?;
    Ok(ObservedPlacement {
        candidate_index,
        observed_serial_ns,
        score: candidates[candidate_index].candidate.score.clone(),
    })
}

fn observed_serial_ns(
    candidate_index: usize,
    score: &PlacementScore,
    timings: &[ObservedOp],
) -> Result<u64, ObservedPlacementError> {
    let mut received = vec![false; score.op_estimates_ns.len()];
    let mut total = 0u64;
    for &ObservedOp {
        op_index,
        measured_ns,
    } in timings
    {
        let timed = score
            .op_estimates_ns
            .get(op_index)
            .is_some_and(Option::is_some);
        if !timed {
            return Err(ObservedPlacementError::UnexpectedObservation {
                candidate_index,
                op_index,
            });
        }
        if received[op_index] {
            return Err(ObservedPlacementError::DuplicateObservation {
                candidate_index,
                op_index,
            });
        }
        let measured_ns = measured_ns.ok_or(ObservedPlacementError::UnmeasuredObservation {
            candidate_index,
            op_index,
        })?;
        total = total
            .checked_add(measured_ns)
            .ok_or(ObservedPlacementError::ObservationOverflow { candidate_index })?;
        received[op_index] = true;
    }
    if let Some(op_index) = score
        .op_estimates_ns
        .iter()
        .zip(received)
        .position(|(estimate, seen)| estimate.is_some() && !seen)
    {
        return Err(ObservedPlacementError::MissingObservation {
            candidate_index,
            op_index,
        });
    }
    Ok(total)
}
