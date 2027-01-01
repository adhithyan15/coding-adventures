//! Dense tensor descriptors for the IDs referenced by one placed packet.

use crate::{ComputeGraph, ComputeIrError, PlacedOp, PlacedTensor, WIRE_FORMAT_VERSION};
use matrix_ir::TensorId;

/// An ordered dense descriptor table and its original-to-dense ID mapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveDescriptorProjection {
    /// Referenced rows in original table order, with only their IDs replaced.
    pub tensors: Vec<PlacedTensor>,
    /// Dense IDs, indexed by original tensor ID. Unreferenced rows have `None`.
    pub old_to_new: Vec<Option<TensorId>>,
}

impl ComputeGraph {
    /// Project every descriptor referenced by an input, output, literal,
    /// Compute operand/result or Transfer. Alloc and Free carry residencies.
    ///
    /// Checks the existing version and indexed table invariants first, then
    /// checks that each reference has a row. The source graph remains intact.
    /// This projection does not check extents, operation shape contracts or
    /// buffer lifetimes. Call the ordinary validator for schedule validation.
    pub fn project_active_descriptors(&self) -> Result<ActiveDescriptorProjection, ComputeIrError> {
        self.check_indexed_descriptor_table()?;

        // Mark the referenced positions. The second pass replaces each marker
        // with its dense rank, independent of the first occurrence's order.
        let mut old_to_new = vec![None; self.tensors.len()];
        let mut mark = |id: TensorId| -> Option<()> {
            *old_to_new.get_mut(id.0 as usize)? = Some(id);
            Some(())
        };
        for tensor in self
            .inputs
            .iter()
            .chain(&self.outputs)
            .map(|port| port.id)
            .chain(self.constants.iter().map(|literal| literal.tensor))
        {
            mark(tensor).ok_or(ComputeIrError::InputOutOfRange { tensor })?;
        }
        for (position, op) in self.ops.iter().enumerate() {
            let mut mark_op = |tensor| {
                mark(tensor).ok_or(ComputeIrError::UndefinedTensor {
                    op_index: position as u32,
                    tensor,
                })
            };
            match op {
                PlacedOp::Compute { op, .. } => {
                    for tensor in op.inputs().into_iter().chain([op.output()]) {
                        mark_op(tensor)?;
                    }
                }
                PlacedOp::Transfer { tensor, .. } => mark_op(*tensor)?,
                PlacedOp::Alloc { .. } | PlacedOp::Free { .. } => {}
            }
        }

        let mut tensors = Vec::new();
        for (row, mapped) in self.tensors.iter().zip(&mut old_to_new) {
            if mapped.is_some() {
                // This new index is no larger than the original, which the
                // table check already proved is representable as a TensorId.
                let id = TensorId(tensors.len() as u32);
                *mapped = Some(id);
                let mut dense = row.clone();
                dense.id = id;
                tensors.push(dense);
            }
        }
        Ok(ActiveDescriptorProjection {
            tensors,
            old_to_new,
        })
    }

    pub(crate) fn check_indexed_descriptor_table(&self) -> Result<(), ComputeIrError> {
        if self.format_version != WIRE_FORMAT_VERSION {
            return Err(ComputeIrError::UnsupportedFormatVersion(
                self.format_version,
            ));
        }
        for (position, tensor) in self.tensors.iter().enumerate() {
            if tensor.id.0 as usize != position {
                return Err(ComputeIrError::TensorIdMismatch {
                    position: position as u32,
                    declared: tensor.id,
                });
            }
        }
        Ok(())
    }
}
