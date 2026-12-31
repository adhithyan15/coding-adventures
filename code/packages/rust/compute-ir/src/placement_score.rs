//! Logical memory, transfer, and data dependency diagnostics for a placed graph.
//!
//! A transfer writes another residency without releasing its source. The
//! same walk can record both which buffers overlap in memory and which
//! timed operation made the bytes in each buffer ready.

use crate::{
    memory_domains::DomainLedger, ComputeGraph, ComputeIrError, ExecutorId, MemoryDomainError,
    MemoryDomainId, MemoryDomainScore, PlacedOp, Residency,
};
use matrix_ir::{Op, TensorId};
use std::collections::{BTreeMap, HashMap};

/// The logical buffer footprint of one executor in the serial schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutorFootprint {
    /// Bytes already live before the first operation.
    pub ingress_bytes: u64,
    /// Highest live total at ingress or after an explicit allocation.
    pub peak_live_bytes: u64,
    /// First operation to reach the peak, or None for an ingress peak.
    pub peak_at_op: Option<usize>,
    /// Bytes still live after all the operations.
    pub end_live_bytes: u64,
}

/// Explicit transfer operations, with each payload charged once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferScore {
    pub count: usize,
    pub bytes: u64,
    pub estimated_ns: u64,
}

/// Structured telemetry for one ComputeIR placement.
///
/// The critical path is a data-dependency bound using the supplied
/// estimates. It does not model device queues, links, or buffer reuse
/// hazards. Buffer peaks describe the actual serialized schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlacementScore {
    /// Existing annotations, indexed by ComputeIR op. Alloc and Free have none.
    pub op_estimates_ns: Vec<Option<u64>>,
    /// Sum of compute annotations.
    pub compute_estimated_ns: u64,
    /// Sum of all present annotations, absent if no operation had one.
    pub serial_estimated_ns: Option<u64>,
    /// Completion of the longest data path, absent if no timing was annotated.
    pub critical_path_estimated_ns: Option<u64>,
    /// ComputeIR indices of the timed operations on that path, in causal order.
    pub critical_path: Vec<usize>,
    pub executors: BTreeMap<ExecutorId, ExecutorFootprint>,
    pub transfers: TransferScore,
    /// Copies grouped by (source executor, destination executor).
    pub routes: BTreeMap<(ExecutorId, ExecutorId), TransferScore>,
}

/// The schedule or its accounting could not be represented consistently.
#[derive(Clone, Debug)]
pub enum PlacementScoreError {
    InvalidGraph(ComputeIrError),
    IngressMetadata {
        tensor: TensorId,
    },
    IngressAliasExtent {
        residency: Residency,
        first_bytes: u64,
        declared_bytes: u64,
    },
    TensorExtentOverflow {
        tensor: TensorId,
    },
    TransferExtent {
        op_index: usize,
        expected_bytes: u64,
        declared_bytes: u64,
    },
    BufferExtent {
        op_index: usize,
        residency: Residency,
        required_bytes: u64,
        allocated_bytes: u64,
    },
    MissingValue {
        op_index: usize,
        tensor: TensorId,
    },
    InvalidLiteral {
        op_index: usize,
        constant: u32,
    },
    AllocationState {
        op_index: usize,
        residency: Residency,
        expected_live: bool,
    },
    Overflow {
        field: &'static str,
        op_index: Option<usize>,
    },
}

impl ComputeGraph {
    /// Inspect the logical buffer schedule and the existing operation estimates.
    ///
    /// This passes through the ComputeIR validator, reads the placement
    /// without modifying it, and makes no calls to executors.
    pub fn placement_score(&self) -> Result<PlacementScore, PlacementScoreError> {
        Ok(self.analyze_placement(None)?.score)
    }

    /// Score a serial buffer schedule with optional shared executor groups.
    ///
    /// Each executor belongs to at most one selected domain. Unmapped
    /// executors remain in the ordinary placement score. A shared domain
    /// counts distinct live residencies even during transfers within it.
    pub fn placement_score_with_domains(
        &self,
        membership: &BTreeMap<ExecutorId, MemoryDomainId>,
    ) -> Result<MemoryDomainScore, MemoryDomainError> {
        let analysis = self
            .analyze_placement(Some(membership))
            .map_err(MemoryDomainError::Placement)?;
        Ok(MemoryDomainScore {
            placement: analysis.score,
            domains: analysis.domains.finish()?,
        })
    }

    fn analyze_placement<'a>(
        &'a self,
        membership: Option<&'a BTreeMap<ExecutorId, MemoryDomainId>>,
    ) -> Result<Analysis<'a>, PlacementScoreError> {
        self.validate().map_err(PlacementScoreError::InvalidGraph)?;
        Analysis::new(self, membership)?.run()
    }
}

#[derive(Clone, Copy)]
enum Ready {
    Uninitialized,
    Ingress,
    Operation(usize),
}

struct Buffer {
    bytes: u64,
    ready: Ready,
}

#[derive(Clone, Copy)]
struct TimingNode {
    complete_ns: u64,
    predecessor: Option<usize>,
}

struct Analysis<'a> {
    graph: &'a ComputeGraph,
    tensor_bytes: Vec<u64>,
    bindings: Vec<Option<Residency>>,
    live: HashMap<Residency, Buffer>,
    timing_nodes: Vec<Option<TimingNode>>,
    last_on_critical_path: Option<usize>,
    score: PlacementScore,
    domains: DomainLedger<'a>,
}

impl<'a> Analysis<'a> {
    fn new(
        graph: &'a ComputeGraph,
        membership: Option<&'a BTreeMap<ExecutorId, MemoryDomainId>>,
    ) -> Result<Self, PlacementScoreError> {
        let tensor_bytes = graph
            .tensors
            .iter()
            .map(|tensor| {
                tensor
                    .shape
                    .byte_size(tensor.dtype)
                    .ok_or(PlacementScoreError::TensorExtentOverflow { tensor: tensor.id })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut analysis = Self {
            graph,
            tensor_bytes,
            bindings: vec![None; graph.tensors.len()],
            live: HashMap::new(),
            timing_nodes: vec![None; graph.ops.len()],
            last_on_critical_path: None,
            domains: DomainLedger::new(membership),
            score: PlacementScore {
                op_estimates_ns: vec![None; graph.ops.len()],
                ..PlacementScore::default()
            },
        };
        for input in &graph.inputs {
            let metadata = &graph.tensors[input.id.0 as usize];
            if input.dtype != metadata.dtype || input.shape != metadata.shape {
                return Err(PlacementScoreError::IngressMetadata { tensor: input.id });
            }
            analysis.ingress(input.id, input.residency)?;
        }
        for constant in &graph.constants {
            if constant.bytes.len() as u64 != analysis.bytes(constant.tensor) {
                return Err(PlacementScoreError::IngressMetadata {
                    tensor: constant.tensor,
                });
            }
            analysis.ingress(constant.tensor, constant.residency)?;
        }
        Ok(analysis)
    }

    fn run(mut self) -> Result<Self, PlacementScoreError> {
        for (index, op) in self.graph.ops.iter().enumerate() {
            match op {
                PlacedOp::Alloc { residency, bytes } => {
                    self.allocate(*residency, *bytes, Ready::Uninitialized, Some(index))?;
                }
                PlacedOp::Free { residency } => {
                    let buffer = self.live.remove(residency).ok_or(
                        PlacementScoreError::AllocationState {
                            op_index: index,
                            residency: *residency,
                            expected_live: true,
                        },
                    )?;
                    self.score
                        .executors
                        .get_mut(&residency.executor)
                        .unwrap()
                        .end_live_bytes -= buffer.bytes;
                    self.domains.free(residency.executor, buffer.bytes);
                }
                PlacedOp::Compute { op, timing, .. } => {
                    self.compute(index, op, timing.estimated_ns)?;
                }
                PlacedOp::Transfer {
                    tensor,
                    src,
                    dst,
                    bytes,
                    timing,
                } => {
                    let expected_bytes = self.bytes(*tensor);
                    if *bytes != expected_bytes {
                        return Err(PlacementScoreError::TransferExtent {
                            op_index: index,
                            expected_bytes,
                            declared_bytes: *bytes,
                        });
                    }
                    let predecessor = self.predecessor(*tensor, *src, index)?;
                    self.produce(*tensor, *dst, index)?;
                    self.annotate(index, timing.estimated_ns, predecessor)?;
                    record_transfer(
                        &mut self.score.transfers,
                        *bytes,
                        timing.estimated_ns,
                        index,
                    )?;
                    let route = self
                        .score
                        .routes
                        .entry((src.executor, dst.executor))
                        .or_default();
                    record_transfer(route, *bytes, timing.estimated_ns, index)?;
                }
            }
        }

        if let Some(last) = self.last_on_critical_path {
            self.score.critical_path_estimated_ns =
                Some(self.timing_nodes[last].unwrap().complete_ns);
            let mut step = Some(last);
            while let Some(index) = step {
                self.score.critical_path.push(index);
                step = self.timing_nodes[index].unwrap().predecessor;
            }
            self.score.critical_path.reverse();
        }
        Ok(self)
    }

    fn bytes(&self, tensor: TensorId) -> u64 {
        self.tensor_bytes[tensor.0 as usize]
    }

    fn ingress(
        &mut self,
        tensor: TensorId,
        residency: Residency,
    ) -> Result<(), PlacementScoreError> {
        let declared_bytes = self.bytes(tensor);
        if let Some(first) = self.live.get(&residency) {
            if first.bytes != declared_bytes {
                return Err(PlacementScoreError::IngressAliasExtent {
                    residency,
                    first_bytes: first.bytes,
                    declared_bytes,
                });
            }
        } else {
            self.allocate(residency, declared_bytes, Ready::Ingress, None)?;
        }
        self.bindings[tensor.0 as usize] = Some(residency);
        Ok(())
    }

    fn allocate(
        &mut self,
        residency: Residency,
        bytes: u64,
        ready: Ready,
        op_index: Option<usize>,
    ) -> Result<(), PlacementScoreError> {
        if let Some(op_index) = op_index {
            if self.live.contains_key(&residency) {
                return Err(PlacementScoreError::AllocationState {
                    op_index,
                    residency,
                    expected_live: false,
                });
            }
        }
        let footprint = self.score.executors.entry(residency.executor).or_default();
        footprint.end_live_bytes = sum(footprint.end_live_bytes, bytes, "live bytes", op_index)?;
        if op_index.is_none() {
            footprint.ingress_bytes = footprint.end_live_bytes;
        }
        if footprint.end_live_bytes > footprint.peak_live_bytes {
            footprint.peak_live_bytes = footprint.end_live_bytes;
            footprint.peak_at_op = op_index;
        }
        self.live.insert(residency, Buffer { bytes, ready });
        self.domains.allocate(residency.executor, bytes, op_index);
        Ok(())
    }

    fn compute(&mut self, index: usize, op: &Op, estimate: u64) -> Result<(), PlacementScoreError> {
        let output = op.output();
        let mut predecessor = None;
        for tensor in op.inputs() {
            let residency =
                self.bindings[tensor.0 as usize].ok_or(PlacementScoreError::MissingValue {
                    op_index: index,
                    tensor,
                })?;
            predecessor = self.longer(predecessor, self.predecessor(tensor, residency, index)?);
        }
        if let Op::Const { constant, .. } = op {
            // Const materializes the declared literal. Embedded literal data
            // has no timed producer, even when the Const op itself is timed.
            let valid = self
                .graph
                .constants
                .get(*constant as usize)
                .is_some_and(|c| c.bytes.len() as u64 == self.bytes(output));
            if !valid {
                return Err(PlacementScoreError::InvalidLiteral {
                    op_index: index,
                    constant: *constant,
                });
            }
        }
        self.produce(
            output,
            self.graph.tensors[output.0 as usize].residency,
            index,
        )?;
        self.annotate(index, estimate, predecessor)?;
        self.score.compute_estimated_ns = sum(
            self.score.compute_estimated_ns,
            estimate,
            "compute time",
            Some(index),
        )?;
        Ok(())
    }

    fn buffer(
        &self,
        tensor: TensorId,
        residency: Residency,
        op_index: usize,
    ) -> Result<&Buffer, PlacementScoreError> {
        let required_bytes = self.bytes(tensor);
        let buffer = self
            .live
            .get(&residency)
            .ok_or(PlacementScoreError::MissingValue { op_index, tensor })?;
        if buffer.bytes < required_bytes {
            return Err(PlacementScoreError::BufferExtent {
                op_index,
                residency,
                required_bytes,
                allocated_bytes: buffer.bytes,
            });
        }
        Ok(buffer)
    }

    fn predecessor(
        &self,
        tensor: TensorId,
        residency: Residency,
        op_index: usize,
    ) -> Result<Option<usize>, PlacementScoreError> {
        match self.buffer(tensor, residency, op_index)?.ready {
            Ready::Ingress => Ok(None),
            Ready::Operation(index) => Ok(Some(index)),
            Ready::Uninitialized => Err(PlacementScoreError::MissingValue { op_index, tensor }),
        }
    }

    fn produce(
        &mut self,
        tensor: TensorId,
        residency: Residency,
        op_index: usize,
    ) -> Result<(), PlacementScoreError> {
        self.buffer(tensor, residency, op_index)?;
        self.live.get_mut(&residency).expect("checked buffer").ready = Ready::Operation(op_index);
        self.bindings[tensor.0 as usize] = Some(residency);
        Ok(())
    }

    fn annotate(
        &mut self,
        index: usize,
        estimate: u64,
        predecessor: Option<usize>,
    ) -> Result<(), PlacementScoreError> {
        let ready_ns = predecessor.map_or(0, |p| self.timing_nodes[p].unwrap().complete_ns);
        let complete_ns = sum(estimate, ready_ns, "critical path time", Some(index))?;
        self.timing_nodes[index] = Some(TimingNode {
            complete_ns,
            predecessor,
        });
        self.last_on_critical_path = self.longer(self.last_on_critical_path, Some(index));
        self.score.op_estimates_ns[index] = Some(estimate);
        let serial = self.score.serial_estimated_ns.unwrap_or_default();
        self.score.serial_estimated_ns = Some(sum(serial, estimate, "serial time", Some(index))?);
        Ok(())
    }

    fn longer(&self, first: Option<usize>, second: Option<usize>) -> Option<usize> {
        first.into_iter().chain(second).max_by_key(|&index| {
            (
                self.timing_nodes[index].unwrap().complete_ns,
                std::cmp::Reverse(index),
            )
        })
    }
}

fn sum(
    total: u64,
    amount: u64,
    field: &'static str,
    op_index: Option<usize>,
) -> Result<u64, PlacementScoreError> {
    total
        .checked_add(amount)
        .ok_or(PlacementScoreError::Overflow { field, op_index })
}

fn record_transfer(
    score: &mut TransferScore,
    bytes: u64,
    estimate: u64,
    op_index: usize,
) -> Result<(), PlacementScoreError> {
    score.count += 1;
    score.bytes = sum(score.bytes, bytes, "transfer bytes", Some(op_index))?;
    score.estimated_ns = sum(
        score.estimated_ns,
        estimate,
        "transfer time",
        Some(op_index),
    )?;
    Ok(())
}
