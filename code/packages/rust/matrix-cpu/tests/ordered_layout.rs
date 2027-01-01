//! The CPU transport also accepts raw placed graphs without logical validation.

use compute_ir::{ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_cpu::CpuExecutor;
use matrix_ir::{DType, Op, Shape, TensorId};

fn run_one(
    dtype: DType,
    input_dims: &[u32],
    output_dims: &[u32],
    input_data: Vec<u8>,
    op: Op,
) -> Vec<u8> {
    let cpu = CpuExecutor::new();
    let reserve = |bytes| match cpu.handle(ExecutorRequest::AllocBuffer { bytes }) {
        ExecutorResponse::BufferAllocated { buffer } => buffer,
        other => panic!("unexpected allocation result {other:?}"),
    };
    let input_buffer = reserve(input_data.len() as u64);
    let input = PlacedTensor {
        id: TensorId(0),
        dtype,
        shape: Shape::from(input_dims),
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer: input_buffer,
        },
    };
    let output_shape = Shape::from(output_dims);
    let output_bytes = output_shape.byte_size(dtype).unwrap();
    let output_buffer = reserve(output_bytes);
    let output = PlacedTensor {
        id: TensorId(1),
        dtype,
        shape: output_shape,
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer: output_buffer,
        },
    };
    cpu.handle(ExecutorRequest::UploadBuffer {
        buffer: input_buffer,
        offset: 0,
        data: input_data,
    });
    let layout = ComputeGraph {
        format_version: compute_ir::WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![output.clone()],
        constants: vec![],
        ops: vec![PlacedOp::Compute {
            op,
            executor: CPU_EXECUTOR,
            timing: OpTiming { estimated_ns: 0 },
        }],
        tensors: vec![input, output],
    };
    assert!(matches!(
        cpu.handle(ExecutorRequest::Dispatch {
            job_id: 1,
            graph: layout
        }),
        ExecutorResponse::DispatchDone { .. },
    ));
    match cpu.handle(ExecutorRequest::DownloadBuffer {
        buffer: output_buffer,
        offset: 0,
        len: output_bytes,
    }) {
        ExecutorResponse::BufferData { data, .. } => data,
        other => panic!("unexpected result readback {other:?}"),
    }
}

#[test]
fn raw_duplicate_transpose_keeps_coordinate_semantics() {
    let actual = run_one(
        DType::U8,
        &[2, 2],
        &[2, 2],
        vec![1, 2, 3, 4],
        Op::Transpose {
            input: TensorId(0),
            perm: vec![0, 0],
            output: TensorId(1),
        },
    );
    assert_eq!(actual, [2, 0, 0, 4]);
}

#[test]
fn placed_reduction_retains_f32_order_for_one_axis_and_raw_duplicates() {
    let data: Vec<_> = [16_777_216.0f32, 5.0, 1.0, -2.0, -16_777_216.0, 7.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    for axes in [vec![0], vec![0, 0]] {
        let actual = run_one(
            DType::F32,
            &[3, 2],
            &[2],
            data.clone(),
            Op::ReduceSum {
                input: TensorId(0),
                axes,
                keep_dims: false,
                output: TensorId(1),
            },
        );
        assert_eq!(
            actual,
            [0.0f32.to_le_bytes(), 10.0f32.to_le_bytes()].concat()
        );
    }
}
