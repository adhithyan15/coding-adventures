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

        let mut ownership = Ownership::at_start(self, range.start);
        let mut external_seen = HashSet::new();
        let mut required_inputs = Vec::new();
        let mut staged_outputs = Vec::with_capacity(range.len());
        for op_index in range {
            let PlacedOp::Compute {
                op,
                executor: actual,
                ..
            } = &self.ops[op_index]
            else {
                return Err(Error::NonCompute { op_index });
            };
            if *actual != executor {
                return Err(Error::WrongExecutor {
                    op_index,
                    expected: executor,
                    actual: *actual,
                });
            }
            if matches!(op, Op::Const { .. }) {
                return Err(Error::Constant { op_index });
            }

            for tensor in op.inputs() {
                let residency = ownership.bindings[&tensor];
                match ownership.storage.get(&residency) {
                    Some(Slot::Owned(owner)) if *owner == tensor => {
                        if external_seen.insert(tensor) {
                            required_inputs.push((tensor, residency));
                        }
                    }
                    Some(Slot::Staged(owner)) if *owner == tensor => {}
                    _ => return Err(Error::AmbiguousInput { op_index, tensor }),
                }
            }
            let tensor = op.output();
            if ownership.bindings.contains_key(&tensor) {
                return Err(Error::ReboundOutput { op_index, tensor });
            }
            let residency = self.tensors[tensor.0 as usize].residency;
            if ownership.storage.get(&residency) != Some(&Slot::Reserved) {
                return Err(Error::OccupiedOutput {
                    op_index,
                    tensor,
                    residency,
                });
            }
            ownership.bindings.insert(tensor, residency);
            ownership.storage.insert(residency, Slot::Staged(tensor));
            staged_outputs.push((tensor, residency));
        }
        Ok(ContiguousComputeRegion {
            required_inputs,
            staged_outputs,
        })
    }
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum Slot {
    Reserved,
    Owned(TensorId),
    Ambiguous,
    Staged(TensorId),
}

/// Logical binding history and physical allocation ownership are separate.
/// Transfer changes the former, leaving the source occupied until Free.
#[derive(Default)]
struct Ownership {
    bindings: HashMap<TensorId, Residency>,
    storage: HashMap<Residency, Slot>,
}

impl Ownership {
    fn at_start(graph: &ComputeGraph, end: usize) -> Self {
        let mut state = Self::default();
        for (tensor, address) in graph
            .inputs
            .iter()
            .map(|t| (t.id, t.residency))
            .chain(graph.constants.iter().map(|c| (c.tensor, c.residency)))
        {
            let mut exclusive = true;
            if let Some(previous) = state.bindings.insert(tensor, address) {
                // Repeated logical ingress may have different bytes even if it
                // uses the same allocation. Neither binding proves ownership.
                state.storage.insert(previous, Slot::Ambiguous);
                exclusive = false;
            }
            state.claim(tensor, address, exclusive);
        }
        for step in &graph.ops[..end] {
            match step {
                PlacedOp::Alloc { residency, .. } => {
                    // Legacy validation can drop the earlier address of a
                    // repeated ingress ID. Keep that occupied address visible.
                    state.storage.entry(*residency).or_insert(Slot::Reserved);
                }
                PlacedOp::Free { residency } => {
                    state.storage.remove(residency);
                }
                PlacedOp::Compute { op, .. } => {
                    let tensor = op.output();
                    let address = graph.tensors[tensor.0 as usize].residency;
                    state.claim(tensor, address, true);
                    state.bindings.insert(tensor, address);
                }
                PlacedOp::Transfer {
                    tensor, src, dst, ..
                } => {
                    let exclusive = state.storage.get(src) == Some(&Slot::Owned(*tensor));
                    state.claim(*tensor, *dst, exclusive);
                    state.bindings.insert(*tensor, *dst);
                }
            }
        }
        state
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
