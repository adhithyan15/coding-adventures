use compute_ir::{BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedOp, PlacedTensor, Residency};
use executor_protocol::{ErrorCode, ExecutorRequest as Request, ExecutorResponse as Response};
use matrix_cuda::CudaExecutor;
use matrix_ir::{DType, Op, Shape, TensorId};

const CUDA: ExecutorId = ExecutorId(2);
const TRANSIT: BufferId = BufferId(20_000);
const CURRENT: BufferId = BufferId(20_001);
const OUTPUT: BufferId = BufferId(20_002);

fn residency(buffer: BufferId) -> Residency {
    Residency {
        executor: CUDA,
        buffer,
    }
}

fn tensor(id: u32, buffer: BufferId) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[2, 2]),
        residency: residency(buffer),
    }
}

fn allocate(buffer: BufferId) -> PlacedOp {
    PlacedOp::Alloc {
        residency: residency(buffer),
        bytes: 16,
    }
}

fn release(buffer: BufferId) -> PlacedOp {
    PlacedOp::Free {
        residency: residency(buffer),
    }
}

fn transfer(id: u32, src: BufferId, dst: BufferId) -> PlacedOp {
    PlacedOp::Transfer {
        tensor: TensorId(id),
        src: residency(src),
        dst: residency(dst),
        bytes: 16,
        timing: OpTiming { estimated_ns: 0 },
    }
}

fn compute(op: Op) -> PlacedOp {
    PlacedOp::Compute {
        op,
        executor: CUDA,
        timing: OpTiming { estimated_ns: 0 },
    }
}

fn relocated_unary(source: BufferId, independent: BufferId, reuse: bool) -> ComputeGraph {
    let a = tensor(0, source);
    let b = tensor(1, independent);
    let out = tensor(2, OUTPUT);
    let mut graph = ComputeGraph {
        format_version: compute_ir::WIRE_FORMAT_VERSION,
        inputs: vec![a.clone(), b.clone()],
        outputs: vec![out.clone()],
        constants: vec![],
        tensors: vec![a, b, out],
        ops: vec![
            allocate(CURRENT),
            transfer(0, source, CURRENT),
            release(source),
        ],
    };
    if reuse {
        // A distinct result may use the previous physical id. Tensor 0
        // keeps its identity and lives at CURRENT after the transfer.
        graph.tensors.push(tensor(3, source));
        graph.ops.push(allocate(source));
        graph.ops.push(compute(Op::Neg {
            input: TensorId(1),
            output: TensorId(3),
        }));
    }
    graph.ops.push(allocate(OUTPUT));
    graph.ops.push(compute(Op::Neg {
        input: TensorId(0),
        output: TensorId(2),
    }));
    graph
}

#[test]
fn relocation_and_birth_buffer_reuse_are_valid_placed_ssa() {
    for reuse in [false, true] {
        relocated_unary(BufferId(1), BufferId(2), reuse)
            .validate()
            .unwrap();
    }
}

fn executor() -> Option<CudaExecutor> {
    match CudaExecutor::new() {
        Ok(e) => {
            e.set_our_id(CUDA);
            Some(e)
        }
        Err(error) if std::env::var("MATRIX_CUDA_TESTS").as_deref() == Ok("1") => {
            panic!("MATRIX_CUDA_TESTS=1 requires a usable CUDA driver: {error}")
        }
        Err(_) => None,
    }
}

fn input(device: &CudaExecutor, words: [f32; 4]) -> BufferId {
    let allocated = device.handle(Request::AllocBuffer { bytes: 16 });
    let Response::BufferAllocated { buffer } = allocated else {
        panic!("{allocated:?}")
    };
    let response = device.handle(Request::UploadBuffer {
        buffer,
        offset: 0,
        data: words.into_iter().flat_map(f32::to_le_bytes).collect(),
    });
    assert!(
        matches!(response, Response::BufferUploaded { buffer: id } if id == buffer),
        "{response:?}"
    );
    buffer
}

fn download(device: &CudaExecutor, buffer: BufferId) -> [f32; 4] {
    let response = device.handle(Request::DownloadBuffer {
        buffer,
        offset: 0,
        len: 16,
    });
    let Response::BufferData { buffer: id, data } = response else {
        panic!("{response:?}")
    };
    assert_eq!(id, buffer);
    let (words, tail) = data.as_chunks::<4>();
    assert!(tail.is_empty());
    let words: [[u8; 4]; 4] = words.try_into().unwrap();
    words.map(f32::from_le_bytes)
}

fn free_buffers(device: &CudaExecutor, ids: &[BufferId]) {
    for &buffer in ids {
        assert!(matches!(
            device.handle(Request::FreeBuffer { buffer }),
            Response::BufferFreed
        ));
    }
}

#[test]
fn unary_reads_relocated_value_after_birth_buffer_release_or_reuse() {
    let Some(device) = executor() else { return };
    for reuse in [true, false] {
        let source = input(&device, [1.0, -2.0, 3.0, -4.0]);
        let unrelated = input(&device, [5.0, 6.0, 7.0, 8.0]);
        let graph = relocated_unary(source, unrelated, reuse);
        graph.validate().unwrap();
        let response = device.handle(Request::Dispatch { job_id: 1, graph });
        assert!(
            matches!(response, Response::DispatchDone { job_id: 1, .. }),
            "{response:?}"
        );
        assert_eq!(download(&device, OUTPUT), [-1.0, 2.0, -3.0, 4.0]);
        free_buffers(&device, &[source, unrelated, CURRENT, OUTPUT]);
    }
}

#[test]
fn chained_moves_feed_both_binary_and_matmul_inputs() {
    let Some(device) = executor() else { return };
    let a_id = input(&device, [1.0, 2.0, 3.0, 4.0]);
    let b_id = input(&device, [2.0, 0.0, 0.0, 3.0]);
    let (weights, sum, moved_sum) = (BufferId(20_003), BufferId(20_004), BufferId(20_005));
    let a = tensor(0, a_id);
    let b = tensor(1, b_id);
    let temp = tensor(2, sum);
    let out = tensor(3, OUTPUT);
    let graph = ComputeGraph {
        format_version: compute_ir::WIRE_FORMAT_VERSION,
        inputs: vec![a.clone(), b.clone()],
        outputs: vec![out.clone()],
        tensors: vec![a, b, temp, out],
        constants: vec![],
        ops: vec![
            allocate(TRANSIT),
            transfer(0, a_id, TRANSIT),
            release(a_id),
            allocate(CURRENT),
            transfer(0, TRANSIT, CURRENT),
            release(TRANSIT),
            allocate(weights),
            transfer(1, b_id, weights),
            release(b_id),
            allocate(sum),
            compute(Op::Add {
                lhs: TensorId(0),
                rhs: TensorId(1),
                output: TensorId(2),
            }),
            allocate(moved_sum),
            transfer(2, sum, moved_sum),
            release(sum),
            allocate(OUTPUT),
            compute(Op::MatMul {
                a: TensorId(2),
                b: TensorId(1),
                output: TensorId(3),
            }),
        ],
    };
    graph.validate().unwrap();
    let response = device.handle(Request::Dispatch { job_id: 2, graph });
    assert!(
        matches!(response, Response::DispatchDone { job_id: 2, .. }),
        "{response:?}"
    );
    assert_eq!(download(&device, OUTPUT), [6.0, 6.0, 6.0, 21.0]);
    free_buffers(
        &device,
        &[
            a_id, b_id, TRANSIT, CURRENT, weights, sum, moved_sum, OUTPUT,
        ],
    );
}

#[test]
fn wrong_transfer_source_is_rejected_and_dispatch_can_retry() {
    let Some(device) = executor() else { return };
    let source = input(&device, [1.0, -2.0, 3.0, -4.0]);
    let other = input(&device, [5.0, 6.0, 7.0, 8.0]);
    let graph = relocated_unary(source, other, false);
    let mut mismatch = graph.clone();
    let PlacedOp::Transfer { src, .. } = &mut mismatch.ops[1] else {
        panic!("wrong test placement")
    };
    *src = residency(other);
    assert!(mismatch.validate().is_err());
    let response = device.handle(Request::Dispatch {
        job_id: 3,
        graph: mismatch,
    });
    assert!(
        matches!(response,
            Response::Error { code: ErrorCode::COMPILATION_FAILED, job_id: Some(3), ref message }
            if message.contains("transfer source")
        ),
        "{response:?}"
    );
    // The undisturbed source remains usable by the corrected request.
    let response = device.handle(Request::Dispatch { job_id: 4, graph });
    assert!(
        matches!(response, Response::DispatchDone { job_id: 4, .. }),
        "{response:?}"
    );
    assert_eq!(download(&device, OUTPUT), [-1.0, 2.0, -3.0, 4.0]);
    free_buffers(&device, &[source, other, CURRENT, OUTPUT]);
}

#[test]
fn incomplete_transfer_cannot_publish_unrelated_destination_lanes() {
    let Some(device) = executor() else { return };
    let original = [1.0, -2.0, 3.0, -4.0];
    let sentinel = [91.0, 92.0, 93.0, 94.0];
    let source = input(&device, original);
    let destination = input(&device, sentinel);
    let mut graph = relocated_unary(source, destination, false);
    graph.ops.remove(0);
    let PlacedOp::Transfer { dst, .. } = &mut graph.ops[0] else {
        panic!("wrong test placement")
    };
    *dst = residency(destination);
    graph.validate().unwrap();
    for incorrect_bytes in [4, 20] {
        let mut partial = graph.clone();
        let PlacedOp::Transfer { bytes, .. } = &mut partial.ops[0] else {
            panic!("wrong test placement")
        };
        *bytes = incorrect_bytes;
        let response = device.handle(Request::Dispatch {
            job_id: 5,
            graph: partial,
        });
        assert!(
            matches!(response, Response::Error {
                code: ErrorCode::COMPILATION_FAILED,
                job_id: Some(5),
                ref message,
            } if message.contains("transfer byte count")),
            "{response:?}"
        );
        assert_eq!(download(&device, destination), sentinel);
        assert_eq!(download(&device, source), original);
    }
    let response = device.handle(Request::Dispatch { job_id: 6, graph });
    assert!(
        matches!(response, Response::DispatchDone { job_id: 6, .. }),
        "{response:?}"
    );
    assert_eq!(download(&device, OUTPUT), [-1.0, 2.0, -3.0, 4.0]);
    free_buffers(&device, &[source, destination, OUTPUT]);
}
