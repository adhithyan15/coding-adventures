//! The reduction shapes accepted by both Apple placement and direct dispatch.

use matrix_ir::{Graph, Op};
use std::fmt;

/// A rejected form, in dispatch validation order.
pub(crate) enum ReductionFormError {
    AxisCount(usize),
    InputRank(usize),
    AxisOutOfRange { axis: usize, rank: usize },
}

impl fmt::Display for ReductionFormError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AxisCount(count) => {
                write!(
                    output,
                    "V1 supports single-axis reduce only, got {count} axes"
                )
            }
            Self::InputRank(rank) => write!(output, "input rank {rank} out of range (1..=4)"),
            Self::AxisOutOfRange { axis, rank } => {
                write!(output, "axis {axis} out of range for rank-{rank} input")
            }
        }
    }
}

pub(crate) fn reduction_axis(axes: &[u32], rank: usize) -> Result<usize, ReductionFormError> {
    let &[axis] = axes else {
        return Err(ReductionFormError::AxisCount(axes.len()));
    };
    if !(1..=4).contains(&rank) {
        return Err(ReductionFormError::InputRank(rank));
    }
    let axis = axis as usize;
    if axis >= rank {
        return Err(ReductionFormError::AxisOutOfRange { axis, rank });
    }
    Ok(axis)
}

pub(crate) fn supports_operation(graph: &Graph, op: &Op) -> bool {
    let (input, axes) = match op {
        Op::ReduceSum { input, axes, .. }
        | Op::ReduceMax { input, axes, .. }
        | Op::ReduceMean { input, axes, .. } => (*input, axes),
        _ => return true,
    };
    graph
        .tensor(input)
        .is_some_and(|tensor| reduction_axis(axes, tensor.shape.rank()).is_ok())
}
