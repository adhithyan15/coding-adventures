use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR,
};
use executor_protocol::{ErrorCode, ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_cpu::CpuExecutor;
use matrix_ir::{DType, Op, Shape, TensorId};

fn words(xs: &[f32]) -> Vec<u8> {
    xs.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn allocate(exec: &CpuExecutor, bytes: &[u8]) -> BufferId {
    let Reply::BufferAllocated { buffer } = exec.handle(Request::AllocBuffer {
        bytes: bytes.len() as u64,
    }) else {
        panic!("could not allocate fixture buffer");
    };
    assert!(matches!(
        exec.handle(Request::UploadBuffer { buffer, offset: 0, data: bytes.to_vec() }),
        Reply::BufferUploaded { buffer: acknowledged } if acknowledged == buffer
    ));
    buffer
}

fn read(exec: &CpuExecutor, buffer: BufferId, len: usize) -> Vec<u8> {
    let reply = exec.handle(Request::DownloadBuffer {
        buffer,
        offset: 0,
        len: len as u64,
    });
    match reply {
        Reply::BufferData {
            buffer: acknowledged,
            data,
        } if acknowledged == buffer => data,
        other => panic!("expected buffer data, got {other:?}"),
    }
}

fn dispatch(exec: &CpuExecutor, ids: [BufferId; 3], [m, k, n]: [u32; 3]) -> Reply {
    let tensors: Vec<_> = ids
        .into_iter()
        .zip([[m, k], [k, n], [m, n]])
        .enumerate()
        .map(|(id, (buffer, shape))| PlacedTensor {
            id: TensorId(id as u32),
            dtype: DType::F32,
            shape: Shape::from(&shape),
            residency: Residency {
                executor: CPU_EXECUTOR,
                buffer,
            },
        })
        .collect();
    exec.handle(Request::Dispatch {
        job_id: 7,
        graph: ComputeGraph {
            format_version: compute_ir::WIRE_FORMAT_VERSION,
            inputs: tensors[..2].to_vec(),
            outputs: vec![tensors[2].clone()],
            constants: vec![],
            ops: vec![PlacedOp::Compute {
                op: Op::MatMul {
                    a: TensorId(0),
                    b: TensorId(1),
                    output: TensorId(2),
                },
                executor: CPU_EXECUTOR,
                timing: OpTiming { estimated_ns: 0 },
            }],
            tensors,
        },
    })
}

fn assert_success(reply: Reply) {
    assert!(
        matches!(reply, Reply::DispatchDone { job_id: 7, .. }),
        "{reply:?}"
    );
}

#[test]
fn matmul_reads_original_bytes_for_operand_and_destination_aliases() {
    let lhs = words(&[1.0, 2.0, 3.0, 4.0]);
    let rhs = words(&[5.0, 6.0, 7.0, 8.0]);
    for (shared_operands, destination_alias) in [
        (true, None),
        (false, Some(0)),
        (false, Some(1)),
        (true, Some(0)),
    ] {
        let exec = CpuExecutor::new();
        let a = allocate(&exec, &lhs);
        let b = if shared_operands {
            a
        } else {
            allocate(&exec, &rhs)
        };
        let c = match destination_alias {
            Some(0) => a,
            Some(1) => b,
            _ => allocate(&exec, &[0; 16]),
        };
        assert_success(dispatch(&exec, [a, b, c], [2, 2, 2]));
        let expected = if shared_operands {
            [7.0, 10.0, 15.0, 22.0]
        } else {
            [19.0, 22.0, 43.0, 50.0]
        };
        assert_eq!(read(&exec, c, 16), words(&expected));
        if a != c {
            assert_eq!(read(&exec, a, 16), lhs);
        }
        if b != c && b != a {
            assert_eq!(read(&exec, b, 16), rhs);
        }
    }
}

#[test]
fn matmul_checks_extents_and_overwrites_only_the_result_on_retry() {
    let exec = CpuExecutor::new();
    let a = allocate(&exec, &words(&[1.0, 2.0, 3.0, 4.0]));
    let b = allocate(&exec, &words(&[5.0, 6.0, 7.0, 8.0]));
    let short = allocate(&exec, &[0xa5; 15]);
    let target = allocate(&exec, &[0x53; 21]);

    let input_error = dispatch(&exec, [short, b, target], [2, 2, 2]);
    assert!(
        matches!(
            input_error,
            Reply::Error { code: ErrorCode::RUNTIME_ERROR, job_id: Some(7), ref message }
                if message.contains("input tensor 0 declares 16 bytes")
        ),
        "{input_error:?}"
    );
    assert_eq!(read(&exec, target, 21), [0x53; 21]);

    let output_error = dispatch(&exec, [a, b, short], [2, 2, 2]);
    assert!(
        matches!(
            output_error,
            Reply::Error { code: ErrorCode::RUNTIME_ERROR, job_id: Some(7), ref message }
                if message.contains("write past end")
        ),
        "{output_error:?}"
    );
    assert_eq!(read(&exec, short, 15), [0xa5; 15]);

    assert_success(dispatch(&exec, [a, b, target], [2, 2, 2]));
    let expected = [words(&[19.0, 22.0, 43.0, 50.0]), vec![0x53; 5]].concat();
    assert_eq!(read(&exec, target, 21), expected);
}

#[test]
fn matmul_keeps_zero_inner_and_ordered_cancellation_bits() {
    let exec = CpuExecutor::new();
    let empty = allocate(&exec, &[]);
    let zero_result = allocate(&exec, &[0xa5; 16]);
    assert_success(dispatch(&exec, [empty, empty, zero_result], [2, 0, 2]));
    assert_eq!(read(&exec, zero_result, 16), [0; 16]);

    let lhs = allocate(&exec, &words(&[16_777_216.0, 1.0, -16_777_216.0]));
    let rhs = allocate(&exec, &words(&[1.0; 3]));
    let target = allocate(&exec, &[0xa5; 4]);
    assert_success(dispatch(&exec, [lhs, rhs, target], [1, 3, 1]));
    assert_eq!(read(&exec, target, 4), [0; 4]);
}
