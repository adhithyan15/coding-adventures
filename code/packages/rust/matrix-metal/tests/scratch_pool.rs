#![cfg(target_vendor = "apple")]

use compute_ir::ExecutorId;
use executor_protocol::buffer_pool::BufferPoolLimits;
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_ir::{DType, GraphBuilder, Shape};
use matrix_metal::{profile, MetalExecutor};
use matrix_runtime::run_local_graph;

#[test]
fn eager_metal_reuses_completed_storage_and_reports_native_bytes() {
    const N: usize = 4096;
    const DEVICE: ExecutorId = ExecutorId(5);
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
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, Shape::from(&[(N / 4) as u32]));
    let y = builder.neg(&x);
    builder.output(&y);
    let graph = builder.build().unwrap();
    let input = 0_u32.to_le_bytes().repeat(N / 4);
    let signed_zero = 0x8000_0000_u32.to_le_bytes().repeat(N / 4);

    for executor in [&direct, &pooled, &pooled] {
        let result = run_local_graph(&graph, &[&input], DEVICE, &profile(), 4, |request| {
            executor.handle(request)
        })
        .unwrap();
        assert_eq!(result.outputs, [signed_zero.clone()]);
    }
    let current = pooled.buffer_pool_stats().unwrap();
    assert_eq!(current.physical_allocations, 3);
    assert_eq!(current.reuses, 3);
    assert_eq!(current.peak_allocated_bytes, 2 * N + 1);
    assert!(current.allocated_backing_bytes >= current.retained_bytes);
    assert!(pooled.metal_current_allocated_bytes().unwrap() >= before);

    let Reply::BufferAllocated { buffer } = pooled.handle(Request::AllocBuffer { bytes: N as u64 })
    else {
        panic!("completed graph output should be reusable");
    };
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
