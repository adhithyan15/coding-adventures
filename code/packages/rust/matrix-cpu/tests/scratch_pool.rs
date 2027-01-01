use compute_ir::CPU_EXECUTOR;
use executor_protocol::buffer_pool::BufferPoolLimits;
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_cpu::{profile, CpuExecutor};
use matrix_ir::{DType, GraphBuilder, Shape};
use matrix_runtime::run_local_graph;

fn limits(bytes: usize) -> BufferPoolLimits {
    BufferPoolLimits {
        max_allocated_bytes: bytes,
        max_retained_bytes: bytes,
        max_live_buffers: 4,
        max_retained_buffers: 4,
    }
}

#[test]
fn pooled_cpu_recycles_buffers_and_cleans_up_late_readback() {
    let direct = CpuExecutor::new();
    let pooled = CpuExecutor::new_with_buffer_pool(limits(17)).unwrap();
    assert!(direct.buffer_pool_stats().is_none());
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, Shape::from(&[2]));
    let y = builder.neg(&x);
    builder.output(&y);
    let graph = builder.build().unwrap();
    let input = [0.0_f32.to_le_bytes(), (-0.0_f32).to_le_bytes()].concat();
    let expected = [(-0.0_f32).to_le_bytes(), 0.0_f32.to_le_bytes()].concat();

    for executor in [&direct, &pooled, &pooled] {
        let result = run_local_graph(&graph, &[&input], CPU_EXECUTOR, &profile(), 3, |request| {
            executor.handle(request)
        })
        .unwrap();
        assert_eq!(result.outputs, [expected.clone()]);
    }
    let stats = pooled.buffer_pool_stats().unwrap();
    assert_eq!(stats.peak_allocated_bytes, 17);
    assert_eq!(stats.physical_allocations, 3);
    assert_eq!(stats.reuses, 3);
    let error =
        run_local_graph(
            &graph,
            &[&input],
            CPU_EXECUTOR,
            &profile(),
            4,
            |request| match pooled.handle(request) {
                Reply::BufferData { buffer, mut data } => {
                    data.pop();
                    Reply::BufferData { buffer, data }
                }
                other => other,
            },
        )
        .unwrap_err();
    assert!(error.unreleased.is_empty());
    assert_eq!(pooled.buffer_pool_stats().unwrap().live_bytes, 0);
    let replay = run_local_graph(&graph, &[&input], CPU_EXECUTOR, &profile(), 4, |request| {
        pooled.handle(request)
    })
    .unwrap();
    assert_eq!(replay.outputs, [expected]);

    let Reply::BufferAllocated { buffer } = pooled.handle(Request::AllocBuffer { bytes: 8 }) else {
        panic!("the prior graph released an exact-size backing");
    };
    assert!(
        matches!(pooled.handle(Request::DownloadBuffer { buffer, offset: 0, len: 8 }),
                      Reply::BufferData { data, .. } if data == [0; 8])
    );
    assert!(matches!(
        pooled.handle(Request::FreeBuffer { buffer }),
        Reply::BufferFreed
    ));
    pooled.clear_retained_buffers();
    assert_eq!(pooled.buffer_pool_stats().unwrap().allocated_bytes, 0);

    let tight = CpuExecutor::new_with_buffer_pool(limits(16)).unwrap();
    let error = run_local_graph(&graph, &[&input], CPU_EXECUTOR, &profile(), 5, |request| {
        tight.handle(request)
    })
    .unwrap_err();
    assert!(error.unreleased.is_empty());
    assert_eq!(tight.buffer_pool_stats().unwrap().live_buffers, 0);
    assert_eq!(tight.buffer_pool_stats().unwrap().refusals, 1);
}
