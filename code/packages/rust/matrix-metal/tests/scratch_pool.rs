#![cfg(target_vendor = "apple")]

use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedOp, PlacedTensor, Residency,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::buffer_pool::BufferPoolLimits;
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_ir::{DType, Op, Shape, TensorId};
use matrix_metal::MetalExecutor;

const N: usize = 4096;
const DEVICE: ExecutorId = ExecutorId(5);

fn allocate(executor: &MetalExecutor, bytes: u64) -> BufferId {
    let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer { bytes }) else {
        panic!("graph reservation failed");
    };
    buffer
}

fn dispatch_neg(executor: &MetalExecutor, expected: &[u8]) {
    let input = allocate(executor, N as u64);
    let output = allocate(executor, 1);
    let tensor = |index, buffer| PlacedTensor {
        id: TensorId(index),
        dtype: DType::F32,
        shape: Shape::from(&[(N / 4) as u32]),
        residency: Residency {
            executor: DEVICE,
            buffer,
        },
    };
    let x = tensor(0, input);
    let y = tensor(1, output);
    assert!(matches!(
        executor.handle(Request::UploadBuffer {
            buffer: input,
            offset: 0,
            data: vec![0; N],
        }),
        Reply::BufferUploaded { .. }
    ));
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![x.clone()],
        outputs: vec![y.clone()],
        constants: vec![],
        tensors: vec![x, y.clone()],
        ops: vec![
            PlacedOp::Alloc {
                residency: y.residency,
                bytes: N as u64,
            },
            PlacedOp::Compute {
                op: Op::Neg {
                    input: TensorId(0),
                    output: TensorId(1),
                },
                executor: DEVICE,
                timing: OpTiming { estimated_ns: 0 },
            },
        ],
    };
    graph.validate().unwrap();
    assert!(matches!(
        executor.handle(Request::Dispatch { job_id: 7, graph }),
        Reply::DispatchDone { job_id: 7, .. }
    ));
    assert!(
        matches!(executor.handle(Request::DownloadBuffer { buffer: output, offset: 0, len: N as u64 }),
        Reply::BufferData { data, .. } if data == expected)
    );
    for buffer in [output, input] {
        assert!(matches!(
            executor.handle(Request::FreeBuffer { buffer }),
            Reply::BufferFreed
        ));
    }
}

#[test]
fn eager_metal_reuses_completed_storage_and_reports_native_bytes() {
    const LIMITS: BufferPoolLimits = BufferPoolLimits {
        max_allocated_bytes: 2 * N + 1,
        max_retained_bytes: 2 * N + 1,
        max_live_buffers: 4,
        max_retained_buffers: 4,
    };
    let Ok(direct) = MetalExecutor::new() else {
        return;
    };
    let Some(before) = direct.metal_current_allocated_bytes() else {
        return;
    };
    let pooled = MetalExecutor::new_with_buffer_pool(LIMITS).unwrap();
    assert!(direct.buffer_pool_stats().is_none());
    direct.set_our_id(DEVICE);
    pooled.set_our_id(DEVICE);
    let signed_zero = 0x8000_0000_u32.to_le_bytes().repeat(N / 4);

    for executor in [&direct, &pooled, &pooled] {
        dispatch_neg(executor, &signed_zero);
    }
    let current = pooled.buffer_pool_stats().unwrap();
    assert_eq!(current.physical_allocations, 3);
    assert_eq!(current.reuses, 3);
    assert_eq!(current.peak_allocated_bytes, 2 * N + 1);
    assert!(current.allocated_backing_bytes >= current.retained_bytes);
    assert!(pooled.metal_current_allocated_bytes().unwrap() >= before);

    let buffer = allocate(&pooled, N as u64);
    assert!(
        matches!(pooled.handle(Request::DownloadBuffer { buffer, offset: 0, len: N as u64 }),
        Reply::BufferData { data, .. } if data == vec![0; N])
    );
    assert!(matches!(
        pooled.handle(Request::FreeBuffer { buffer }),
        Reply::BufferFreed
    ));
    pooled.clear_retained_buffers();
    assert_eq!(
        pooled.buffer_pool_stats().unwrap().allocated_backing_bytes,
        0
    );
}
