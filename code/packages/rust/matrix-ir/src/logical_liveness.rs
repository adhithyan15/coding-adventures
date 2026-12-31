//! Logical value extents for a literal-free graph in its declared order.

use crate::{Graph, IrError, Op, Tensor, TensorId};

/// A cut where graph values must coexist in the logical serial model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicalCut {
    /// All declared host-neutral ingress values have arrived.
    Ingress,
    /// All live operands coexist with the fresh operation result.
    DuringOp { op_index: usize },
}

/// The first cut attaining the peak logical value extent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogicalPeak {
    pub bytes: u64,
    pub cut: LogicalCut,
}

/// Logical value storage for a literal-free graph in its declared order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalLiveness {
    /// Total bytes of declared inputs, including inputs unused by the graph.
    pub ingress_bytes: u64,
    pub peak: LogicalPeak,
    /// Total bytes of distinct values named in the output port list.
    pub retained_output_bytes: u64,
    /// Distinct operand bytes plus result bytes for each declared operation.
    pub operation_bytes: Vec<u64>,
}

/// A graph outside the logical liveness profile or its numeric range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogicalLivenessError {
    EmbeddedLiterals,
    InvalidGraph(IrError),
    InputMetadataMismatch { tensor: TensorId },
    DuplicateInput { tensor: TensorId },
    ReusedDefinition { op_index: usize, tensor: TensorId },
    TensorExtentOverflow { tensor: TensorId },
    ByteTotalOverflow { cut: LogicalCut },
}

#[derive(Clone, Copy, Default)]
struct Value {
    bytes: Option<u64>,
    last_use: Option<usize>,
    counted_at: Option<usize>,
}

fn extent(tensor: &Tensor) -> Result<u64, LogicalLivenessError> {
    tensor
        .shape
        .byte_size(tensor.dtype)
        .ok_or(LogicalLivenessError::TensorExtentOverflow { tensor: tensor.id })
}

fn sum(total: u64, bytes: u64, cut: LogicalCut) -> Result<u64, LogicalLivenessError> {
    total
        .checked_add(bytes)
        .ok_or(LogicalLivenessError::ByteTotalOverflow { cut })
}

impl Graph {
    /// Compute logical value liveness for a literal-free graph.
    ///
    /// Inputs enter together. Each operation uses one copy of each
    /// distinct operand and produces a fresh result before final uses
    /// retire. Output values are retained through exit. This measures
    /// typed values independently of execution and physical allocation.
    pub fn logical_liveness(&self) -> Result<LogicalLiveness, LogicalLivenessError> {
        if !self.constants.is_empty() || self.ops.iter().any(|op| matches!(op, Op::Const { .. })) {
            return Err(LogicalLivenessError::EmbeddedLiterals);
        }

        let mut values = vec![Value::default(); self.tensors.len()];
        let mut ingress_bytes = 0;
        for input in &self.inputs {
            let canonical = self
                .tensor(input.id)
                .ok_or(LogicalLivenessError::InvalidGraph(
                    IrError::InputOutOfRange { tensor: input.id },
                ))?;
            if canonical != input {
                return Err(LogicalLivenessError::InputMetadataMismatch { tensor: input.id });
            }
            let value = &mut values[input.id.0 as usize];
            if value.bytes.is_some() {
                return Err(LogicalLivenessError::DuplicateInput { tensor: input.id });
            }
            let bytes = extent(input)?;
            ingress_bytes = sum(ingress_bytes, bytes, LogicalCut::Ingress)?;
            value.bytes = Some(bytes);
        }
        self.validate()
            .map_err(LogicalLivenessError::InvalidGraph)?;

        // A definition is keyed by identity. Neither port order nor the
        // numeric order of fresh results affects admission. The graph
        // validator above supplies bounds and topology for all references.
        for (op_index, op) in self.ops.iter().enumerate() {
            let tensor = op.output();
            let output = tensor.0 as usize;
            if values[output].bytes.is_some() {
                return Err(LogicalLivenessError::ReusedDefinition { op_index, tensor });
            }
            values[output].bytes = Some(extent(&self.tensors[output])?);
            for input in op.inputs() {
                values[input.0 as usize].last_use = Some(op_index);
            }
        }
        // The exit sentinel also makes repeated output slots idempotent.
        for tensor in &self.outputs {
            values[tensor.0 as usize].last_use = Some(self.ops.len());
        }

        let mut live = ingress_bytes;
        for input in &self.inputs {
            let value = values[input.id.0 as usize];
            if value.last_use.is_none() {
                live -= value.bytes.expect("input extent recorded");
            }
        }
        let mut peak = LogicalPeak {
            bytes: ingress_bytes,
            cut: LogicalCut::Ingress,
        };
        let mut operation_bytes = Vec::with_capacity(self.ops.len());

        for (op_index, op) in self.ops.iter().enumerate() {
            let cut = LogicalCut::DuringOp { op_index };
            let result = values[op.output().0 as usize];
            let result_bytes = result.bytes.expect("result extent recorded");
            live = sum(live, result_bytes, cut)?;
            if live > peak.bytes {
                peak = LogicalPeak { bytes: live, cut };
            }

            let mut working = result_bytes;
            for input in op.inputs() {
                let value = &mut values[input.0 as usize];
                // This stamp deduplicates any number of ports in one
                // scan, including variable-length Concat operands.
                if value.counted_at == Some(op_index) {
                    continue;
                }
                value.counted_at = Some(op_index);
                let bytes = value.bytes.expect("operand extent recorded");
                working = sum(working, bytes, cut)?;
                if value.last_use == Some(op_index) {
                    live -= bytes;
                }
            }
            if result.last_use.is_none() {
                live -= result_bytes;
            }
            operation_bytes.push(working);
        }

        // After final-use retirement, only distinct retained outputs
        // remain. No second traversal or independent sum is needed.
        Ok(LogicalLiveness {
            ingress_bytes,
            peak,
            retained_output_bytes: live,
            operation_bytes,
        })
    }
}
