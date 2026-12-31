//! Conditional latency floors for one placed schedule and observed timings.

use crate::{
    placement_score::{longer_path, weighted_node, TimingNode},
    ComputeGraph, ExecutorId, PlacedOp, PlacementScoreError, Residency,
};
use matrix_ir::TensorId;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ptr,
};

/// Directed source and destination executor IDs.
pub type TransferRoute = (ExecutorId, ExecutorId);

/// One caller-defined serialized copy stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransferGroupId(pub u32);

/// Measured payload rate and fixed launch duration for a copy stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferCalibration {
    pub bytes_per_second: u64,
    pub launch_ns: u64,
}

/// Complete compute observations and directed copy grouping for one plan.
#[derive(Clone, Copy)]
pub struct ContentionInputs<'a> {
    pub observed_plan: &'a ComputeGraph,
    /// None identifies an event the caller did not measure. Some(0) is measured.
    pub compute_ns: &'a BTreeMap<usize, Option<u64>>,
    pub transfer_routes: &'a BTreeMap<TransferRoute, TransferGroupId>,
    pub transfer_groups: &'a BTreeMap<TransferGroupId, TransferCalibration>,
}

/// One contributor to the conditional floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloorComponent {
    DependencyPath,
    ComputeLane(ExecutorId),
    TransferGroup(TransferGroupId),
}

/// Aggregate work of one serialized copy stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferGroupWork {
    pub copies: usize,
    pub payload_bytes: u64,
    pub estimated_ns: u64,
}

/// A latency floor under the supplied timing and serialization assumptions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentionForecast {
    pub critical_path_estimated_ns: Option<u64>,
    pub critical_path: Vec<usize>,
    pub compute_lanes_ns: BTreeMap<ExecutorId, u64>,
    pub transfer_groups: BTreeMap<TransferGroupId, TransferGroupWork>,
    pub floor_estimated_ns: Option<u64>,
    pub dominant: Vec<FloorComponent>,
}

/// An invalid plan, incomplete observation, or unrepresentable forecast.
#[derive(Clone, Debug)]
pub enum ContentionForecastError {
    Placement(PlacementScoreError),
    ObservedPlanMismatch,
    MissingCompute {
        op_index: usize,
    },
    UnmeasuredCompute {
        op_index: usize,
    },
    UnexpectedCompute {
        op_index: usize,
    },
    MissingRoute {
        route: TransferRoute,
    },
    UnexpectedRoute {
        route: TransferRoute,
    },
    MissingGroup {
        group: TransferGroupId,
    },
    UnexpectedGroup {
        group: TransferGroupId,
    },
    ZeroBandwidth {
        group: TransferGroupId,
    },
    Overflow {
        field: &'static str,
        op_index: usize,
    },
}

impl ComputeGraph {
    /// Forecast a conditional floor for the current ComputeIR placement.
    ///
    /// The model serializes Compute on each executor and copies in each
    /// declared group. It combines the corresponding work totals with the
    /// dependency path. It does not schedule or execute the graph.
    pub fn contention_forecast(
        &self,
        inputs: &ContentionInputs<'_>,
    ) -> Result<ContentionForecast, ContentionForecastError> {
        if !ptr::eq(self, inputs.observed_plan) && self != inputs.observed_plan {
            return Err(ContentionForecastError::ObservedPlanMismatch);
        }
        self.check_contention_inputs(inputs)?;
        self.forecast_with_inputs(inputs)
    }

    fn check_contention_inputs(
        &self,
        inputs: &ContentionInputs<'_>,
    ) -> Result<(), ContentionForecastError> {
        let placement = self
            .placement_score()
            .map_err(ContentionForecastError::Placement)?;
        for &op_index in inputs.compute_ns.keys() {
            if !self.ops.get(op_index).is_some_and(PlacedOp::is_compute) {
                return Err(ContentionForecastError::UnexpectedCompute { op_index });
            }
        }
        for &route in inputs.transfer_routes.keys() {
            if !placement.routes.contains_key(&route) {
                return Err(ContentionForecastError::UnexpectedRoute { route });
            }
        }
        let mut used_groups = BTreeSet::new();
        for &route in placement.routes.keys() {
            let &group = inputs
                .transfer_routes
                .get(&route)
                .ok_or(ContentionForecastError::MissingRoute { route })?;
            used_groups.insert(group);
        }
        for &group in &used_groups {
            let calibration = inputs
                .transfer_groups
                .get(&group)
                .ok_or(ContentionForecastError::MissingGroup { group })?;
            if calibration.bytes_per_second == 0 {
                return Err(ContentionForecastError::ZeroBandwidth { group });
            }
        }
        for &group in inputs.transfer_groups.keys() {
            if !used_groups.contains(&group) {
                return Err(ContentionForecastError::UnexpectedGroup { group });
            }
        }
        Ok(())
    }

    fn forecast_with_inputs(
        &self,
        inputs: &ContentionInputs<'_>,
    ) -> Result<ContentionForecast, ContentionForecastError> {
        let mut forecast = ContentionForecast::default();
        let mut path = DependencyTrace::new(self);
        for (index, op) in self.ops.iter().enumerate() {
            match op {
                PlacedOp::Compute { op, executor, .. } => {
                    let duration = inputs
                        .compute_ns
                        .get(&index)
                        .ok_or(ContentionForecastError::MissingCompute { op_index: index })?
                        .ok_or(ContentionForecastError::UnmeasuredCompute { op_index: index })?;
                    let work = forecast.compute_lanes_ns.entry(*executor).or_default();
                    *work = total(*work, duration, "compute lane time", index)?;

                    let mut predecessor = None;
                    for input in op.inputs() {
                        // Const has no inputs. Its embedded literal starts ready.
                        let residency = path.bindings[input.0 as usize];
                        let writer = path.writers.get(&residency).copied();
                        predecessor = longer_path(&path.nodes, predecessor, writer);
                    }
                    let output = op.output();
                    let residency = self.tensors[output.0 as usize].residency;
                    path.write(index, output, residency, duration, predecessor)?;
                }
                PlacedOp::Transfer {
                    tensor,
                    src,
                    dst,
                    bytes,
                    ..
                } => {
                    let group = inputs.transfer_routes[&(src.executor, dst.executor)];
                    let duration =
                        transfer_duration(*bytes, inputs.transfer_groups[&group], index)?;
                    let work = forecast.transfer_groups.entry(group).or_default();
                    work.copies += 1;
                    work.payload_bytes =
                        total(work.payload_bytes, *bytes, "transfer group bytes", index)?;
                    work.estimated_ns =
                        total(work.estimated_ns, duration, "transfer group time", index)?;
                    let predecessor = path.writers.get(src).copied();
                    path.write(index, *tensor, *dst, duration, predecessor)?;
                }
                PlacedOp::Free { residency } => {
                    path.writers.remove(residency);
                }
                PlacedOp::Alloc { .. } => {}
            }
        }
        (forecast.critical_path_estimated_ns, forecast.critical_path) = path.finish();
        forecast.choose_floor();
        Ok(forecast)
    }
}

impl ContentionForecast {
    fn choose_floor(&mut self) {
        let bounds = self
            .critical_path_estimated_ns
            .into_iter()
            .map(|ns| (FloorComponent::DependencyPath, ns))
            .chain(
                self.compute_lanes_ns
                    .iter()
                    .map(|(&id, &ns)| (FloorComponent::ComputeLane(id), ns)),
            )
            .chain(
                self.transfer_groups
                    .iter()
                    .map(|(&id, group)| (FloorComponent::TransferGroup(id), group.estimated_ns)),
            );
        for (component, ns) in bounds {
            if self.floor_estimated_ns.is_none_or(|highest| ns > highest) {
                self.floor_estimated_ns = Some(ns);
                self.dominant.clear();
            }
            if self.floor_estimated_ns == Some(ns) {
                self.dominant.push(component);
            }
        }
    }
}

struct DependencyTrace {
    bindings: Vec<Residency>,
    writers: HashMap<Residency, usize>,
    nodes: Vec<Option<TimingNode>>,
    longest: Option<usize>,
}

impl DependencyTrace {
    fn new(graph: &ComputeGraph) -> Self {
        // The preceding placement validation proves every indexed read
        // refers to an ingress or a written, still-live physical residency.
        let mut bindings: Vec<Residency> = graph.tensors.iter().map(|t| t.residency).collect();
        for input in &graph.inputs {
            bindings[input.id.0 as usize] = input.residency;
        }
        for literal in &graph.constants {
            bindings[literal.tensor.0 as usize] = literal.residency;
        }
        Self {
            bindings,
            writers: HashMap::new(),
            nodes: vec![None; graph.ops.len()],
            longest: None,
        }
    }

    fn write(
        &mut self,
        index: usize,
        tensor: TensorId,
        residency: Residency,
        duration: u64,
        predecessor: Option<usize>,
    ) -> Result<(), ContentionForecastError> {
        self.nodes[index] = Some(
            weighted_node(&self.nodes, index, duration, predecessor).map_err(|_| {
                ContentionForecastError::Overflow {
                    field: "dependency path time",
                    op_index: index,
                }
            })?,
        );
        self.longest = longer_path(&self.nodes, self.longest, Some(index));
        self.writers.insert(residency, index);
        self.bindings[tensor.0 as usize] = residency;
        Ok(())
    }

    fn finish(self) -> (Option<u64>, Vec<usize>) {
        let estimate = self
            .longest
            .map(|last| self.nodes[last].unwrap().complete_ns);
        let mut path = Vec::new();
        let mut step = self.longest;
        while let Some(index) = step {
            path.push(index);
            step = self.nodes[index].unwrap().predecessor;
        }
        path.reverse();
        (estimate, path)
    }
}

fn transfer_duration(
    bytes: u64,
    calibration: TransferCalibration,
    op_index: usize,
) -> Result<u64, ContentionForecastError> {
    // A u64 payload times 10^9 plus a u64 launch cannot overflow u128.
    let payload_ns =
        (u128::from(bytes) * 1_000_000_000).div_ceil(u128::from(calibration.bytes_per_second));
    u64::try_from(payload_ns + u128::from(calibration.launch_ns)).map_err(|_| {
        ContentionForecastError::Overflow {
            field: "transfer duration",
            op_index,
        }
    })
}

fn total(
    left: u64,
    right: u64,
    field: &'static str,
    op_index: usize,
) -> Result<u64, ContentionForecastError> {
    left.checked_add(right)
        .ok_or(ContentionForecastError::Overflow { field, op_index })
}
