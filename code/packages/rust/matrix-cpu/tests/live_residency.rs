use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedConstant, PlacedOp, PlacedTensor, Residency,
    CPU_EXECUTOR, WIRE_FORMAT_VERSION,
};
use executor_protocol::{ErrorCode, ExecutorRequest, ExecutorResponse};
use matrix_cpu::CpuExecutor;
use matrix_ir::{DType, Op, Shape, TensorId};

const COLUMN_BYTES: u64 = 8;

fn residency(buffer: u64) -> Residency {
    Residency {
        executor: CPU_EXECUTOR,
        buffer: BufferId(buffer),
    }
}

fn tensor(id: u32, placement: Residency) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[2]),
        residency: placement,
    }
}

fn bytes(values: [f32; 2]) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn input(cpu: &CpuExecutor, values: [f32; 2]) -> Residency {
    let response = cpu.handle(ExecutorRequest::AllocBuffer {
        bytes: COLUMN_BYTES,
    });
    let ExecutorResponse::BufferAllocated { buffer } = response else {
        panic!("failed input allocation: {response:?}");
    };
    assert_eq!(
        cpu.handle(ExecutorRequest::UploadBuffer {
            buffer,
            offset: 0,
            data: bytes(values),
        }),
        ExecutorResponse::BufferUploaded { buffer },
    );
    Residency {
        executor: CPU_EXECUTOR,
        buffer,
    }
}

fn alloc(residency: Residency) -> PlacedOp {
    PlacedOp::Alloc {
        residency,
        bytes: COLUMN_BYTES,
    }
}

fn copy(tensor: u32, src: Residency, dst: Residency) -> PlacedOp {
    PlacedOp::Transfer {
        tensor: TensorId(tensor),
        src,
        dst,
        bytes: COLUMN_BYTES,
        timing: OpTiming { estimated_ns: 0 },
    }
}

fn compute(op: Op) -> PlacedOp {
    PlacedOp::Compute {
        op,
        executor: CPU_EXECUTOR,
        timing: OpTiming { estimated_ns: 0 },
    }
}

fn graph(
    inputs: Vec<PlacedTensor>,
    outputs: Vec<PlacedTensor>,
    constants: Vec<PlacedConstant>,
    ops: Vec<PlacedOp>,
    tensors: Vec<PlacedTensor>,
) -> ComputeGraph {
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs,
        outputs,
        constants,
        ops,
        tensors,
    }
}

fn dispatch(cpu: &CpuExecutor, graph: ComputeGraph) -> ExecutorResponse {
    cpu.handle(ExecutorRequest::Dispatch { job_id: 7, graph })
}

fn assert_output(cpu: &CpuExecutor, placement: Residency, expected: [f32; 2]) {
    let buffer = placement.buffer;
    assert_eq!(
        cpu.handle(ExecutorRequest::DownloadBuffer {
            buffer,
            offset: 0,
            len: COLUMN_BYTES,
        }),
        ExecutorResponse::BufferData {
            buffer,
            data: bytes(expected),
        },
    );
}

#[test]
fn moved_input_read_survives_birth_buffer_reuse() {
    let cpu = CpuExecutor::new();
    let a = input(&cpu, [2.0, -3.0]);
    let b = input(&cpu, [5.0, 8.0]);
    let moved = residency(1000);
    let output = residency(1001);
    let placed = graph(
        vec![tensor(0, a), tensor(1, b)],
        vec![tensor(3, output)],
        vec![],
        vec![
            alloc(moved),
            copy(0, a, moved),
            PlacedOp::Free { residency: a },
            alloc(a),
            compute(Op::Neg {
                input: TensorId(1),
                output: TensorId(2),
            }),
            alloc(output),
            compute(Op::Add {
                lhs: TensorId(0),
                rhs: TensorId(2),
                output: TensorId(3),
            }),
        ],
        vec![tensor(0, a), tensor(1, b), tensor(2, a), tensor(3, output)],
    );
    placed.validate().unwrap();
    let response = dispatch(&cpu, placed);
    let ExecutorResponse::DispatchDone { job_id: 7, timings } = response else {
        panic!("failed valid CPU dispatch: {response:?}");
    };
    assert_eq!(
        timings.iter().map(|t| t.op_index).collect::<Vec<_>>(),
        [4, 6]
    );
    assert_output(&cpu, a, [-5.0, -8.0]);
    assert_output(&cpu, moved, [2.0, -3.0]);
    assert_output(&cpu, output, [-3.0, -11.0]);
}

#[test]
fn moved_constant_and_twice_moved_compute_result_feed_later_kernels() {
    let cpu = CpuExecutor::new();
    let a = input(&cpu, [3.0, -4.0]);
    let constant = residency(1000);
    let moved_constant = residency(1001);
    let intermediate = residency(1002);
    let moved_once = residency(1003);
    let moved_twice = residency(1004);
    let output = residency(1005);
    let placed = graph(
        vec![tensor(0, a)],
        vec![tensor(3, output)],
        vec![PlacedConstant {
            tensor: TensorId(1),
            bytes: bytes([1.0, 2.0]),
            residency: constant,
        }],
        vec![
            alloc(moved_constant),
            copy(1, constant, moved_constant),
            PlacedOp::Free {
                residency: constant,
            },
            alloc(intermediate),
            compute(Op::Add {
                lhs: TensorId(0),
                rhs: TensorId(1),
                output: TensorId(2),
            }),
            alloc(moved_once),
            copy(2, intermediate, moved_once),
            PlacedOp::Free {
                residency: intermediate,
            },
            alloc(moved_twice),
            copy(2, moved_once, moved_twice),
            PlacedOp::Free {
                residency: moved_once,
            },
            alloc(output),
            compute(Op::Neg {
                input: TensorId(2),
                output: TensorId(3),
            }),
        ],
        vec![
            tensor(0, a),
            tensor(1, constant),
            tensor(2, intermediate),
            tensor(3, output),
        ],
    );
    placed.validate().unwrap();
    assert!(matches!(
        dispatch(&cpu, placed),
        ExecutorResponse::DispatchDone { job_id: 7, .. }
    ));
    assert_output(&cpu, output, [-4.0, 2.0]);
    assert_output(&cpu, moved_twice, [4.0, -2.0]);
}

#[test]
fn stale_transfer_source_refuses_and_allows_clean_retry() {
    let cpu = CpuExecutor::new();
    let current = input(&cpu, [3.0, -4.0]);
    let unrelated = input(&cpu, [70.0, 82.0]);
    let moved = residency(1000);
    let run = |declared_src| {
        graph(
            vec![tensor(0, current), tensor(1, unrelated)],
            vec![tensor(0, moved)],
            vec![],
            vec![alloc(moved), copy(0, declared_src, moved)],
            vec![tensor(0, current), tensor(1, unrelated)],
        )
    };
    assert!(run(unrelated).validate().is_err());
    assert!(matches!(
        dispatch(&cpu, run(unrelated)),
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(7),
            ..
        }
    ));
    assert_output(&cpu, moved, [0.0, 0.0]);
    let retry = run(current);
    retry.validate().unwrap();
    assert!(matches!(
        dispatch(&cpu, retry),
        ExecutorResponse::DispatchDone { job_id: 7, .. }
    ));
    assert_output(&cpu, moved, [3.0, -4.0]);
    assert_output(&cpu, unrelated, [70.0, 82.0]);
}

#[test]
fn reallocation_without_a_binding_does_not_restore_freed_input() {
    let cpu = CpuExecutor::new();
    let source = input(&cpu, [3.0, -4.0]);
    let output = residency(1000);
    let placed = graph(
        vec![tensor(0, source)],
        vec![tensor(1, output)],
        vec![],
        vec![
            PlacedOp::Free { residency: source },
            alloc(source),
            alloc(output),
            compute(Op::Neg {
                input: TensorId(0),
                output: TensorId(1),
            }),
        ],
        vec![tensor(0, source), tensor(1, output)],
    );
    assert!(placed.validate().is_err());
    assert!(matches!(
        dispatch(&cpu, placed),
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(7),
            ..
        }
    ));
    assert_output(&cpu, output, [0.0, 0.0]);
}

#[test]
fn logical_operand_extent_ignores_padding_after_transfer() {
    let cpu = CpuExecutor::new();
    let source = input(&cpu, [2.0, -3.0]);
    let padded = residency(1000);
    let output = residency(1001);
    let placed = graph(
        vec![tensor(0, source)],
        vec![tensor(1, output)],
        vec![],
        vec![
            PlacedOp::Alloc {
                residency: padded,
                bytes: 2 * COLUMN_BYTES,
            },
            copy(0, source, padded),
            PlacedOp::Free { residency: source },
            alloc(output),
            compute(Op::Neg {
                input: TensorId(0),
                output: TensorId(1),
            }),
        ],
        vec![tensor(0, source), tensor(1, output)],
    );
    placed.validate().unwrap();
    assert!(matches!(
        dispatch(&cpu, placed),
        ExecutorResponse::DispatchDone { job_id: 7, .. }
    ));
    assert_output(&cpu, output, [-2.0, 3.0]);
}

#[test]
fn short_destination_refuses_a_full_transfer_then_allows_retry() {
    let cpu = CpuExecutor::new();
    let source = input(&cpu, [2.0, -3.0]);
    let moved = residency(1000);
    let run = |destination_bytes| {
        graph(
            vec![tensor(0, source)],
            vec![tensor(0, moved)],
            vec![],
            vec![
                PlacedOp::Alloc {
                    residency: moved,
                    bytes: destination_bytes,
                },
                copy(0, source, moved),
            ],
            vec![tensor(0, source)],
        )
    };
    assert!(matches!(
        dispatch(&cpu, run(4)),
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(7),
            ..
        }
    ));
    let buffer = moved.buffer;
    assert_eq!(
        cpu.handle(ExecutorRequest::DownloadBuffer {
            buffer,
            offset: 0,
            len: 4,
        }),
        ExecutorResponse::BufferData {
            buffer,
            data: vec![0; 4],
        },
    );
    assert_output(&cpu, source, [2.0, -3.0]);
    let retry = run(COLUMN_BYTES);
    retry.validate().unwrap();
    assert!(matches!(
        dispatch(&cpu, retry),
        ExecutorResponse::DispatchDone { job_id: 7, .. }
    ));
    assert_output(&cpu, moved, [2.0, -3.0]);
}
