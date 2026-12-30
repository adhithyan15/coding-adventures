#![cfg(target_vendor = "apple")]

use compute_ir::{BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedOp, PlacedTensor, Residency};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_ir::{DType, Op, Shape, TensorId};
use matrix_metal::{profile, MetalExecutor};

const METAL_ID: ExecutorId = ExecutorId(7);
const ORIGINAL: u32 = 0xdead_beef;

fn device() -> Option<MetalExecutor> {
    if metal_compute::MetalDevice::new().is_err() {
        eprintln!("no Metal device");
        return None;
    }
    let exec = MetalExecutor::new().expect("build Metal pipelines on the available device");
    exec.set_our_id(METAL_ID);
    Some(exec)
}

fn buffer(exec: &MetalExecutor, words: &[u32]) -> BufferId {
    let data: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let ExecutorResponse::BufferAllocated { buffer } = exec.handle(ExecutorRequest::AllocBuffer {
        bytes: data.len() as u64,
    }) else {
        panic!("buffer allocation failed")
    };
    assert!(matches!(
        exec.handle(ExecutorRequest::UploadBuffer {
            buffer,
            offset: 0,
            data
        }),
        ExecutorResponse::BufferUploaded { .. }
    ));
    buffer
}

fn download(exec: &MetalExecutor, buffer: BufferId, count: usize) -> Vec<u32> {
    let ExecutorResponse::BufferData { data, .. } = exec.handle(ExecutorRequest::DownloadBuffer {
        buffer,
        offset: 0,
        len: count as u64 * 4,
    }) else {
        panic!("buffer readback failed")
    };
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect()
}

fn free(exec: &MetalExecutor, buffer: BufferId) {
    assert!(matches!(
        exec.handle(ExecutorRequest::FreeBuffer { buffer }),
        ExecutorResponse::BufferFreed
    ));
}

fn slice_graph(
    input: (&[u32], BufferId),
    output: (&[u32], BufferId),
    range: [u32; 4],
) -> ComputeGraph {
    let tensor = |id, shape: &[u32], buffer| PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(shape),
        residency: Residency {
            executor: METAL_ID,
            buffer,
        },
    };
    let first = tensor(0, input.0, input.1);
    let second = tensor(1, output.0, output.1);
    let [axis, start, end, step] = range;
    ComputeGraph {
        format_version: compute_ir::WIRE_FORMAT_VERSION,
        inputs: vec![first.clone()],
        outputs: vec![second.clone()],
        constants: vec![],
        tensors: vec![first, second],
        ops: vec![PlacedOp::Compute {
            op: Op::Slice {
                input: TensorId(0),
                axis,
                start,
                end,
                step,
                output: TensorId(1),
            },
            executor: METAL_ID,
            timing: OpTiming { estimated_ns: 0 },
        }],
    }
}

fn execute(exec: &MetalExecutor, graph: ComputeGraph) -> ExecutorResponse {
    exec.handle(ExecutorRequest::Dispatch { job_id: 601, graph })
}

fn assert_done(response: ExecutorResponse) {
    let ExecutorResponse::DispatchDone {
        job_id: 601,
        timings,
    } = response
    else {
        panic!("Slice dispatch failed: {response:?}")
    };
    assert_eq!(timings.len(), 1);
    assert_eq!(timings[0].op_index, 0);
}

#[test]
fn slice_is_advertised() {
    assert_ne!(profile().supported_ops & (1 << 0x1c), 0);
}

#[test]
fn slice_copies_words_and_accepts_maximum_step() {
    let Some(exec) = device() else { return };
    let input_words = [1, 0x8000_0000, 0x7fc0_1234, 91, 0x0000_0001, 0x7fa0_9876];
    let input = buffer(&exec, &input_words);
    let output = buffer(&exec, &[ORIGINAL; 2]);
    let graph = slice_graph((&[2, 3], input), (&[2, 1], output), [1, 1, 3, u32::MAX]);
    assert_done(execute(&exec, graph));
    assert_eq!(download(&exec, output, 2), [0x8000_0000, 0x0000_0001]);
    let graph = slice_graph((&[2, 3], input), (&[2, 1], output), [1, 2, 3, 1]);
    assert_done(execute(&exec, graph));
    assert_eq!(download(&exec, output, 2), [0x7fc0_1234, 0x7fa0_9876]);
    assert_eq!(download(&exec, input, 6), input_words);
}

#[test]
fn slice_faults_preserve_the_destination_and_allow_retry() {
    let Some(exec) = device() else { return };
    let input = buffer(&exec, &[10, 11, 12, 13, 14, 15]);
    let output = buffer(&exec, &[ORIGINAL; 2]);
    let short = buffer(&exec, &[ORIGINAL]);
    let unavailable = buffer(&exec, &[ORIGINAL; 6]);
    free(&exec, unavailable);
    let valid = slice_graph((&[2, 3], input), (&[2, 1], output), [1, 1, 3, 2]);
    let wrong_bounds = slice_graph((&[2, 3], input), (&[2, 1], output), [1, 3, 4, 1]);
    let reversed = slice_graph((&[2, 3], input), (&[2, 1], output), [1, 2, 1, 1]);
    let wrong_axis = slice_graph((&[2, 3], input), (&[2, 1], output), [2, 0, 1, 1]);
    let zero_step = slice_graph((&[2, 3], input), (&[2, 1], output), [1, 1, 3, 0]);
    let wrong_shape = slice_graph((&[2, 3], input), (&[1, 2], output), [1, 1, 3, 2]);
    let too_deep = slice_graph(
        (&[2, 3, 1, 1, 1], input),
        (&[2, 1, 1, 1, 1], output),
        [1, 1, 3, 2],
    );
    let no_input = slice_graph((&[2, 3], unavailable), (&[2, 1], output), [1, 1, 3, 2]);
    let no_output = slice_graph((&[2, 3], input), (&[2, 1], unavailable), [1, 1, 3, 2]);
    let short_input = slice_graph((&[2, 3], short), (&[2, 1], output), [1, 1, 3, 2]);
    let short_output = slice_graph((&[2, 3], input), (&[2, 1], short), [1, 1, 3, 2]);
    let alias = slice_graph((&[2, 3], input), (&[2, 1], input), [1, 1, 3, 2]);
    let mut wrong_dtype = valid.clone();
    wrong_dtype.tensors[1].dtype = DType::I32;

    for graph in [
        wrong_bounds,
        reversed,
        wrong_axis,
        zero_step,
        wrong_shape,
        too_deep,
        no_input,
        no_output,
        short_input,
        short_output,
        alias,
        wrong_dtype,
    ] {
        assert!(matches!(
            execute(&exec, graph),
            ExecutorResponse::Error {
                job_id: Some(601),
                ..
            }
        ));
        assert_eq!(download(&exec, output, 2), [ORIGINAL; 2]);
        assert_eq!(download(&exec, short, 1), [ORIGINAL]);
        assert_eq!(download(&exec, input, 6), [10, 11, 12, 13, 14, 15]);
    }
    assert_done(execute(&exec, valid));
    assert_eq!(download(&exec, output, 2), [11, 14]);
}

#[test]
fn empty_slice_needs_no_buffers() {
    let Some(exec) = device() else { return };
    let graph = slice_graph(
        (&[3, 2], BufferId(9999)),
        (&[3, 0], BufferId(9998)),
        [1, 2, 2, 1],
    );
    assert_done(execute(&exec, graph));
    let graph = slice_graph(
        (&[0, 2], BufferId(9999)),
        (&[0, 1], BufferId(9998)),
        [1, 0, 1, 1],
    );
    assert_done(execute(&exec, graph));
}
