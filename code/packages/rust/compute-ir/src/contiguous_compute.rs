//! Admission for a single ordered region inside an already prepared placement.

use crate::{ComputeGraph, ComputeIrError, ExecutorId, PlacedOp, Residency};
use matrix_ir::{Op, TensorId};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Bindings of an eligible contiguous region, in placement encounter order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContiguousComputeRegion {
    required_inputs: Vec<(TensorId, Residency)>,
    staged_outputs: Vec<(TensorId, Residency)>,
}

impl ContiguousComputeRegion {
    /// External values at their current placement addresses, in first read order.
    pub fn required_inputs(&self) -> &[(TensorId, Residency)] {
        &self.required_inputs
    }

    /// Every assigned write destination, including intermediates, in placed order.
    pub fn staged_outputs(&self) -> &[(TensorId, Residency)] {
        &self.staged_outputs
    }
}

/// The first refusal under the contiguous region admission rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContiguousComputeRegionError {
    /// The half-open range is empty, reversed, or outside the placed schedule.
    InvalidRange,
    /// The existing ComputeIR validator rejects the graph.
    InvalidGraph(ComputeIrError),
    /// The selected record performs allocation, transfer, or release.
    NonCompute { op_index: usize },
    /// The selected Compute is assigned to a different executor.
    WrongExecutor {
        op_index: usize,
        expected: ExecutorId,
        actual: ExecutorId,
    },
    /// The selected Compute materializes embedded literal data.
    Constant { op_index: usize },
    /// A required read lacks an unambiguous binding in this allocation.
    AmbiguousInput { op_index: usize, tensor: TensorId },
    /// A result redefines a logical ID previously assigned a value.
    ReboundOutput { op_index: usize, tensor: TensorId },
    /// The destination is not an unwritten reservation in this allocation.
    OccupiedOutput {
        op_index: usize,
        tensor: TensorId,
        residency: Residency,
    },
}

/// A batch rejects malformed intervals before validation or ownership work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DisjointRegionShapeError {
    /// The range is empty, reversed or extends past the placed records.
    InvalidRange { range_index: usize },
    /// The range starts before the preceding range ends.
    NotMonotoneDisjoint { range_index: usize },
}

/// The observed results borrow the immutable placed graph and request roster.
pub struct DisjointRegionChecks<'graph> {
    graph: &'graph ComputeGraph,
    requests: &'graph [(Range<usize>, ExecutorId)],
    results: Vec<Result<ContiguousComputeRegion, ContiguousComputeRegionError>>,
}

impl<'graph> DisjointRegionChecks<'graph> {
    /// The placed graph against which every request was checked.
    pub fn graph(&self) -> &'graph ComputeGraph {
        self.graph
    }

    /// The original ranges and requested executors in request order.
    pub fn requests(&self) -> &'graph [(Range<usize>, ExecutorId)] {
        self.requests
    }

    /// The admission outcome at each corresponding index in the request list.
    pub fn results(&self) -> &[Result<ContiguousComputeRegion, ContiguousComputeRegionError>] {
        &self.results
    }
}

impl ComputeGraph {
    /// Check a nonempty contiguous range of non-Const Compute records on one executor.
    ///
    /// Setup stays in the prefix. Every write needs a fresh logical ID and
    /// previously unwritten reservation. The result describes only this placed
    /// schedule and includes every write, even if unused later.
    ///
    /// The endpoint must separately establish native-path support, byte
    /// extents, completed prefix writes, distinct and retained allocations,
    /// no intervening outside writes, and checked completion before publication.
    /// The check does not infer any endpoint behavior from an opcode.
    ///
    /// Runs ordinary whole-graph validation once. The additional passes walk
    /// the prefix and the selected range, using maps for logical bindings and
    /// allocation ownership. They do not scan the suffix or rescan live
    /// bindings for each selected record.
    pub fn check_contiguous_compute_region(
        &self,
        range: Range<usize>,
        executor: ExecutorId,
    ) -> Result<ContiguousComputeRegion, ContiguousComputeRegionError> {
        use ContiguousComputeRegionError as Error;
        if range.is_empty() || range.end > self.ops.len() {
            return Err(Error::InvalidRange);
        }
        self.validate().map_err(Error::InvalidGraph)?;

        let mut state = Ownership::ingress(self);
        let mut region = RegionCheck::new(range.len(), executor);
        for step in &self.ops[..range.start] {
            state.apply(self, step);
        }
        let start = range.start;
        for (offset, step) in self.ops[range].iter().enumerate() {
            region.check(self, start + offset, step, &state)?;
            state.apply(self, step);
        }
        Ok(region.result)
    }

    /// Validate a batch of nonempty, increasing, nonoverlapping regions.
    /// Malformed intervals reject the whole request before graph validation.
    /// Each well-formed range receives its exact stateless result. A rejected
    /// range does not change how the canonical prefix is replayed for later
    /// ranges. An empty batch does no graph work.
    ///
    /// For a well-formed nonempty request, the ordinary validator runs once.
    /// One canonical replay through the last selected record then provides
    /// the history for every range. The validator retains its own costs,
    /// including scanning the current binding map during a release.
    ///
    /// The report borrows both the graph and the request list. Physical
    /// resource ownership and completion are the endpoint's responsibility.
    pub fn check_disjoint_compute_regions<'graph>(
        &'graph self,
        ranges: &'graph [(Range<usize>, ExecutorId)],
    ) -> Result<DisjointRegionChecks<'graph>, DisjointRegionShapeError> {
        let mut end = 0;
        for (range_index, (range, _)) in ranges.iter().enumerate() {
            if range.is_empty() || range.end > self.ops.len() {
                return Err(DisjointRegionShapeError::InvalidRange { range_index });
            }
            if range.start < end {
                return Err(DisjointRegionShapeError::NotMonotoneDisjoint { range_index });
            }
            end = range.end;
        }
        if ranges.is_empty() {
            return Ok(DisjointRegionChecks {
                graph: self,
                requests: ranges,
                results: Vec::new(),
            });
        }
        if let Err(error) = self.validate() {
            return Ok(DisjointRegionChecks {
                graph: self,
                requests: ranges,
                results: vec![Err(ContiguousComputeRegionError::InvalidGraph(error)); ranges.len()],
            });
        }
        let mut state = Ownership::ingress(self);
        let mut results = Vec::with_capacity(ranges.len());
        let mut cursor = 0;
        for (range, executor) in ranges {
            for step in &self.ops[cursor..range.start] {
                state.apply(self, step);
            }
            let mut region = RegionCheck::new(range.len(), *executor);
            let mut refused = None;
            for (offset, step) in self.ops[range.clone()].iter().enumerate() {
                if refused.is_none() {
                    refused = region.check(self, range.start + offset, step, &state).err();
                }
                // This is the real placed history regardless of admission.
                state.apply(self, step);
            }
            results.push(refused.map_or(Ok(region.result), Err));
            cursor = range.end;
        }
        Ok(DisjointRegionChecks {
            graph: self,
            requests: ranges,
            results,
        })
    }
}

struct RegionCheck {
    executor: ExecutorId,
    // Both admitted writes and external reads already listed for this range.
    seen: HashSet<TensorId>,
    result: ContiguousComputeRegion,
}

impl RegionCheck {
    fn new(len: usize, executor: ExecutorId) -> Self {
        Self {
            executor,
            seen: HashSet::new(),
            result: ContiguousComputeRegion {
                required_inputs: Vec::new(),
                staged_outputs: Vec::with_capacity(len),
            },
        }
    }

    fn check(
        &mut self,
        graph: &ComputeGraph,
        op_index: usize,
        step: &PlacedOp,
        ownership: &Ownership,
    ) -> Result<(), ContiguousComputeRegionError> {
        use ContiguousComputeRegionError as Error;
        let PlacedOp::Compute {
            op,
            executor: actual,
            ..
        } = step
        else {
            return Err(Error::NonCompute { op_index });
        };
        if *actual != self.executor {
            return Err(Error::WrongExecutor {
                op_index,
                expected: self.executor,
                actual: *actual,
            });
        }
        if matches!(op, Op::Const { .. }) {
            return Err(Error::Constant { op_index });
        }
        for tensor in op.inputs() {
            let residency = ownership.bindings[&tensor];
            if ownership.storage.get(&residency) != Some(&Slot::Owned(tensor)) {
                return Err(Error::AmbiguousInput { op_index, tensor });
            }
            if self.seen.insert(tensor) {
                self.result.required_inputs.push((tensor, residency));
            }
        }
        let tensor = op.output();
        if ownership.bindings.contains_key(&tensor) {
            return Err(Error::ReboundOutput { op_index, tensor });
        }
        let residency = graph.tensors[tensor.0 as usize].residency;
        if ownership.storage.get(&residency) != Some(&Slot::Reserved) {
            return Err(Error::OccupiedOutput {
                op_index,
                tensor,
                residency,
            });
        }
        // Fresh writes to reservations supply later reads inside this range.
        // A later range starts with an empty set and can list them as external.
        self.seen.insert(tensor);
        self.result.staged_outputs.push((tensor, residency));
        Ok(())
    }
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum Slot {
    Reserved,
    Owned(TensorId),
    Ambiguous,
}

/// Logical binding history and allocation ownership are separate.
/// Transfer changes the former and leaves the source occupied until Free.
#[derive(Default)]
struct Ownership {
    bindings: HashMap<TensorId, Residency>,
    storage: HashMap<Residency, Slot>,
}

impl Ownership {
    fn ingress(graph: &ComputeGraph) -> Self {
        let mut state = Self::default();
        for (tensor, address) in graph
            .inputs
            .iter()
            .map(|t| (t.id, t.residency))
            .chain(graph.constants.iter().map(|c| (c.tensor, c.residency)))
        {
            let exclusive = if let Some(previous) = state.bindings.insert(tensor, address) {
                // Repeated ingress of one logical ID may have different
                // bytes even when its addresses agree.
                state.storage.insert(previous, Slot::Ambiguous);
                false
            } else {
                true
            };
            state.claim(tensor, address, exclusive);
        }
        state
    }

    fn apply(&mut self, graph: &ComputeGraph, step: &PlacedOp) {
        match step {
            PlacedOp::Alloc { residency, .. } => {
                // Preserve a prior ingress address even if legacy validation
                // tracks only the most recent binding of a repeated ID.
                self.storage.entry(*residency).or_insert(Slot::Reserved);
            }
            PlacedOp::Free { residency } => {
                self.storage.remove(residency);
            }
            PlacedOp::Compute { op, .. } => {
                let tensor = op.output();
                let address = graph.tensors[tensor.0 as usize].residency;
                self.claim(tensor, address, true);
                self.bindings.insert(tensor, address);
            }
            PlacedOp::Transfer {
                tensor, src, dst, ..
            } => {
                let exclusive = self.storage.get(src) == Some(&Slot::Owned(*tensor));
                self.claim(*tensor, *dst, exclusive);
                self.bindings.insert(*tensor, *dst);
            }
        }
    }

    fn claim(&mut self, tensor: TensorId, address: Residency, exclusive: bool) {
        let slot = self.storage.entry(address).or_insert(Slot::Reserved);
        if exclusive && (*slot == Slot::Reserved || *slot == Slot::Owned(tensor)) {
            *slot = Slot::Owned(tensor);
        } else {
            *slot = Slot::Ambiguous;
        }
    }
}
