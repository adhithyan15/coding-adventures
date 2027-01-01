//! Two ordinary native dispatches with one resident intermediate.
//!
//! An endpoint consumes the product directly as the addend stage's first
//! input. Only the final output crosses back to the caller.

use std::fmt;

use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedOp, PlacedTensor, Residency,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::{BackendProfile, ExecutorRequest, ExecutorResponse};
use matrix_ir::{DType, Op, Shape, TensorId};

const MAX_TENSOR_BYTES: u64 = 16 * 1024 * 1024;
const LEFT_INPUT: TensorId = TensorId(0);
const RIGHT_INPUT: TensorId = TensorId(1);
const STAGE_OUTPUT: TensorId = TensorId(2);

/// Row-major affine dimensions. The bias has the full output shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResidentF32AffineShape {
    pub rows: u32,
    pub inner: u32,
    pub columns: u32,
}

/// Five distinct IDs reserved on the same endpoint by the caller.
///
/// The three input buffers must hold the exact declared F32 extents.
/// Intermediate and output IDs are private staging reservations. Each stage
/// allocates its destination under the supplied ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResidentF32AffineBuffers {
    pub features: BufferId,
    pub weights: BufferId,
    pub bias: BufferId,
    pub intermediate: BufferId,
    pub output: BufferId,
}

/// Admission or execution refused before returning a candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidentF32AffineError {
    InvalidShape,
    UnsupportedProfile,
    AliasedBuffers,
    InvalidPlacement,
    ReusedJobId,
    MatMulAcknowledgment,
    AddAcknowledgment,
    OutputReadback,
}

impl fmt::Display for ResidentF32AffineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "resident F32 affine: {self:?}")
    }
}

impl std::error::Error for ResidentF32AffineError {}

/// An admitted F32 affine plan for caller-owned reservations.
#[derive(Debug)]
pub struct ResidentF32AffinePlan {
    matmul: ComputeGraph,
    add: ComputeGraph,
    output: BufferId,
    output_bytes: u64,
}

impl ResidentF32AffinePlan {
    /// Validate both stages before contacting the selected endpoint.
    pub fn new(
        executor: ExecutorId,
        profile: &BackendProfile,
        shape: ResidentF32AffineShape,
        buffers: ResidentF32AffineBuffers,
    ) -> Result<Self, ResidentF32AffineError> {
        use ResidentF32AffineError::{
            AliasedBuffers, InvalidPlacement, InvalidShape, UnsupportedProfile,
        };

        let feature_shape = Shape::from(&[shape.rows, shape.inner]);
        let weight_shape = Shape::from(&[shape.inner, shape.columns]);
        let result_shape = Shape::from(&[shape.rows, shape.columns]);
        let max_tensor_extent = |tensor_shape: &Shape| {
            tensor_shape
                .byte_size(DType::F32)
                .filter(|bytes| (1..=MAX_TENSOR_BYTES).contains(bytes))
                .ok_or(InvalidShape)
        };
        max_tensor_extent(&feature_shape)?;
        max_tensor_extent(&weight_shape)?;
        let output_bytes = max_tensor_extent(&result_shape)?;

        let matmul = Op::MatMul {
            a: LEFT_INPUT,
            b: RIGHT_INPUT,
            output: STAGE_OUTPUT,
        };
        let add = Op::Add {
            lhs: LEFT_INPUT,
            rhs: RIGHT_INPUT,
            output: STAGE_OUTPUT,
        };
        let required_operations = (1_u32 << matmul.wire_tag()) | (1_u32 << add.wire_tag());
        if profile.supported_ops & required_operations != required_operations
            || profile.supported_dtypes & (1 << DType::F32.wire_tag()) == 0
            || profile.max_tensor_rank < 2
            || [shape.rows, shape.inner, shape.columns]
                .into_iter()
                .any(|extent| extent > profile.max_dim)
        {
            return Err(UnsupportedProfile);
        }

        let ids = [
            buffers.features,
            buffers.weights,
            buffers.bias,
            buffers.intermediate,
            buffers.output,
        ];
        for (index, buffer) in ids.iter().enumerate() {
            if ids[..index].contains(buffer) {
                return Err(AliasedBuffers);
            }
        }

        let tensor = |id, shape, buffer| PlacedTensor {
            id,
            dtype: DType::F32,
            shape,
            residency: Residency { executor, buffer },
        };
        let matmul = stage(
            matmul,
            [
                tensor(LEFT_INPUT, feature_shape, buffers.features),
                tensor(RIGHT_INPUT, weight_shape, buffers.weights),
            ],
            tensor(STAGE_OUTPUT, result_shape.clone(), buffers.intermediate),
            output_bytes,
        );
        let add = stage(
            add,
            [
                tensor(LEFT_INPUT, result_shape.clone(), buffers.intermediate),
                tensor(RIGHT_INPUT, result_shape.clone(), buffers.bias),
            ],
            tensor(STAGE_OUTPUT, result_shape, buffers.output),
            output_bytes,
        );
        matmul.validate().map_err(|_| InvalidPlacement)?;
        add.validate().map_err(|_| InvalidPlacement)?;

        Ok(Self {
            matmul,
            add,
            output: buffers.output,
            output_bytes,
        })
    }

    /// Run both stages and read back the candidate only after matching replies.
    ///
    /// Bind the callback to the same trusted, synchronous endpoint used for
    /// the reservations. It may return `None` after a completed request whose
    /// reply was lost. Every returned request must have settled its native
    /// effects. The caller owns cleanup and publication.
    pub fn run(
        &self,
        [matmul_job, add_job]: [u64; 2],
        mut exchange: impl FnMut(ExecutorRequest) -> Option<ExecutorResponse>,
    ) -> Result<Vec<u8>, ResidentF32AffineError> {
        use ResidentF32AffineError::{
            AddAcknowledgment, MatMulAcknowledgment, OutputReadback, ReusedJobId,
        };

        if matmul_job == add_job {
            return Err(ReusedJobId);
        }
        let stages = [
            (&self.matmul, matmul_job, MatMulAcknowledgment),
            (&self.add, add_job, AddAcknowledgment),
        ];
        for (graph, job_id, failure) in stages {
            let reply = exchange(ExecutorRequest::Dispatch {
                job_id,
                graph: graph.clone(),
            });
            if !matches!(reply, Some(ExecutorResponse::DispatchDone { job_id: observed, .. }) if observed == job_id)
            {
                return Err(failure);
            }
        }

        match exchange(ExecutorRequest::DownloadBuffer {
            buffer: self.output,
            offset: 0,
            len: self.output_bytes,
        }) {
            Some(ExecutorResponse::BufferData { buffer, data })
                if buffer == self.output && data.len() as u64 == self.output_bytes =>
            {
                Ok(data)
            }
            _ => Err(OutputReadback),
        }
    }
}

fn stage(op: Op, inputs: [PlacedTensor; 2], output: PlacedTensor, bytes: u64) -> ComputeGraph {
    let residency = output.residency;
    let tensors = [inputs[0].clone(), inputs[1].clone(), output.clone()];
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: inputs.into(),
        outputs: vec![output],
        constants: Vec::new(),
        ops: vec![
            PlacedOp::Alloc { residency, bytes },
            PlacedOp::Compute {
                op,
                executor: residency.executor,
                timing: OpTiming { estimated_ns: 0 },
            },
        ],
        tensors: tensors.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: ResidentF32AffineShape = ResidentF32AffineShape {
        rows: 2,
        inner: 3,
        columns: 2,
    };
    const BUFFERS: ResidentF32AffineBuffers = ResidentF32AffineBuffers {
        features: BufferId(1),
        weights: BufferId(2),
        bias: BufferId(3),
        intermediate: BufferId(4),
        output: BufferId(5),
    };

    fn build(
        profile: &BackendProfile,
        shape: ResidentF32AffineShape,
        buffers: ResidentF32AffineBuffers,
    ) -> Result<ResidentF32AffinePlan, ResidentF32AffineError> {
        ResidentF32AffinePlan::new(compute_ir::CPU_EXECUTOR, profile, shape, buffers)
    }

    #[test]
    fn rejects_missing_capabilities_invalid_sizes_and_aliases() {
        use ResidentF32AffineError::{AliasedBuffers, InvalidShape, UnsupportedProfile};
        let profile = matrix_cpu::profile();
        for shape in [
            ResidentF32AffineShape { rows: 0, ..SHAPE },
            ResidentF32AffineShape {
                rows: u32::MAX,
                inner: u32::MAX,
                ..SHAPE
            },
            ResidentF32AffineShape {
                columns: 2_097_153,
                ..SHAPE
            },
        ] {
            assert_eq!(build(&profile, shape, BUFFERS).unwrap_err(), InvalidShape);
        }
        assert_eq!(
            build(
                &profile,
                SHAPE,
                ResidentF32AffineBuffers {
                    output: BUFFERS.features,
                    ..BUFFERS
                }
            )
            .unwrap_err(),
            AliasedBuffers,
        );

        let matmul = Op::MatMul {
            a: LEFT_INPUT,
            b: RIGHT_INPUT,
            output: STAGE_OUTPUT,
        };
        for denied in [
            BackendProfile {
                supported_dtypes: 0,
                ..profile.clone()
            },
            BackendProfile {
                supported_ops: profile.supported_ops & !(1 << matmul.wire_tag()),
                ..profile.clone()
            },
            BackendProfile {
                max_tensor_rank: 1,
                ..profile.clone()
            },
            BackendProfile {
                max_dim: 2,
                ..profile.clone()
            },
        ] {
            assert_eq!(
                build(&denied, SHAPE, BUFFERS).unwrap_err(),
                UnsupportedProfile
            );
        }
    }

    #[test]
    fn generated_shapes_match_an_independent_wide_extent_check() {
        let mut state = 0x817c_9d2f_42b7_1aa5_u64;
        let mut dimension = |mask| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 32) as u32 & mask
        };
        let profile = BackendProfile {
            max_dim: u32::MAX,
            ..matrix_cpu::profile()
        };
        for sample in 0..4_096 {
            let mask = [0xff, 0xfff, u32::MAX][sample % 3];
            let shape = ResidentF32AffineShape {
                rows: dimension(mask),
                inner: dimension(mask),
                columns: dimension(mask),
            };
            let rows = u128::from(shape.rows);
            let inner = u128::from(shape.inner);
            let columns = u128::from(shape.columns);
            let valid = [rows * inner, inner * columns, rows * columns]
                .into_iter()
                .all(|elements| (1..=4_194_304).contains(&elements));
            assert_eq!(build(&profile, shape, BUFFERS).is_ok(), valid, "{shape:?}");
        }
    }

    #[test]
    fn validates_each_reply_and_stops_at_the_first_failure() {
        use ResidentF32AffineError::{
            AddAcknowledgment, MatMulAcknowledgment, OutputReadback, ReusedJobId,
        };
        let plan = build(&matrix_cpu::profile(), SHAPE, BUFFERS).unwrap();
        assert_eq!(
            plan.run([7, 7], |_| panic!("reused IDs cannot dispatch")),
            Err(ReusedJobId)
        );

        let done = |job_id| {
            Some(ExecutorResponse::DispatchDone {
                job_id,
                timings: Vec::new(),
            })
        };
        let bytes = |buffer, length| {
            Some(ExecutorResponse::BufferData {
                buffer,
                data: vec![0; length],
            })
        };
        let cases = [
            (vec![done(9)], MatMulAcknowledgment),
            (vec![done(7), done(7)], AddAcknowledgment),
            (
                vec![done(7), done(8), bytes(BUFFERS.intermediate, 16)],
                OutputReadback,
            ),
            (
                vec![done(7), done(8), bytes(BUFFERS.output, 15)],
                OutputReadback,
            ),
        ];
        for (replies, failure) in cases {
            let mut replies = replies.into_iter();
            assert_eq!(
                plan.run([7, 8], |_| replies
                    .next()
                    .expect("no request after failure")),
                Err(failure)
            );
            assert!(replies.next().is_none());
        }
    }
}
