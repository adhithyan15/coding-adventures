use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::buffer_pool::BufferPoolLimits;
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_cpu::CpuExecutor;
use matrix_ir::{DType, Op, Shape, TensorId};

fn limits(bytes: usize) -> BufferPoolLimits {
    BufferPoolLimits {
        max_allocated_bytes: bytes,
        max_retained_bytes: bytes,
        max_live_buffers: 4,
        max_retained_buffers: 4,
    }
}

fn allocate(executor: &CpuExecutor, bytes: u64) -> BufferId {
    let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer { bytes }) else {
        panic!("graph reservation failed");
    };
    buffer
}

fn dispatch_neg(executor: &CpuExecutor, damaged_readback: bool) -> Option<Vec<u8>> {
    let input = allocate(executor, 8);
    let output = allocate(executor, 1);
    let tensor = |index, buffer| PlacedTensor {
        id: TensorId(index),
        dtype: DType::F32,
        shape: Shape::from(&[2]),
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer,
        },
    };
    let x = tensor(0, input);
    let y = tensor(1, output);
    assert!(matches!(
        executor.handle(Request::UploadBuffer {
            buffer: input,
            offset: 0,
            data: [0.0_f32.to_le_bytes(), (-0.0_f32).to_le_bytes()].concat(),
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
                bytes: 8,
            },
            PlacedOp::Compute {
                op: Op::Neg {
                    input: TensorId(0),
                    output: TensorId(1),
                },
                executor: CPU_EXECUTOR,
                timing: OpTiming { estimated_ns: 0 },
            },
        ],
    };
    graph.validate().unwrap();
    let result = match executor.handle(Request::Dispatch { job_id: 3, graph }) {
        Reply::DispatchDone { job_id: 3, .. } => {
            let Reply::BufferData { mut data, .. } = executor.handle(Request::DownloadBuffer {
                buffer: output,
                offset: 0,
                len: 8,
            }) else {
                panic!("native readback failed");
            };
            if damaged_readback {
                data.pop();
            }
            (data.len() == 8).then_some(data)
        }
        Reply::Error {
            job_id: Some(3), ..
        } => None,
        reply => panic!("unexpected native reply: {reply:?}"),
    };
    for buffer in [output, input] {
        assert!(matches!(
            executor.handle(Request::FreeBuffer { buffer }),
            Reply::BufferFreed
        ));
    }
    result
}

#[test]
fn pooled_cpu_recycles_buffers_and_cleans_up_late_readback() {
    let direct = CpuExecutor::new();
    let pooled = CpuExecutor::new_with_buffer_pool(limits(17)).unwrap();
    assert!(direct.buffer_pool_stats().is_none());
    let expected = [(-0.0_f32).to_le_bytes(), 0.0_f32.to_le_bytes()].concat();
    for executor in [&direct, &pooled, &pooled] {
        assert_eq!(dispatch_neg(executor, false), Some(expected.clone()));
    }
    let stats = pooled.buffer_pool_stats().unwrap();
    assert_eq!(stats.peak_allocated_bytes, 17);
    assert_eq!(stats.physical_allocations, 3);
    assert_eq!(stats.reuses, 3);
    assert_eq!(dispatch_neg(&pooled, true), None);
    assert_eq!(pooled.buffer_pool_stats().unwrap().live_bytes, 0);
    assert_eq!(dispatch_neg(&pooled, false), Some(expected));

    let buffer = allocate(&pooled, 8);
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
    assert_eq!(dispatch_neg(&tight, false), None);
    assert_eq!(tight.buffer_pool_stats().unwrap().live_buffers, 0);
    assert_eq!(tight.buffer_pool_stats().unwrap().refusals, 1);
}
