#![cfg(target_vendor = "apple")]

use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedConstant, PlacedOp, PlacedTensor, Residency,
};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape, TensorId};
use matrix_metal::MetalExecutor;

const METAL: ExecutorId = ExecutorId(7);

fn residency(id: TensorId) -> Residency {
    Residency {
        executor: METAL,
        buffer: BufferId(u64::from(id.0) + 1),
    }
}

fn pack(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn placed(graph: &Graph) -> ComputeGraph {
    let tensors: Vec<_> = graph
        .tensors
        .iter()
        .map(|tensor| PlacedTensor {
            id: tensor.id,
            dtype: tensor.dtype,
            shape: tensor.shape.clone(),
            residency: residency(tensor.id),
        })
        .collect();
    let constants = graph
        .constants
        .iter()
        .map(|constant| PlacedConstant {
            tensor: constant.tensor.id,
            residency: residency(constant.tensor.id),
            bytes: constant.bytes.clone(),
        })
        .collect();
    let mut ops = Vec::new();
    for operation in &graph.ops {
        let tensor = graph.tensor(operation.output()).unwrap();
        if !matches!(operation, Op::Const { .. }) {
            ops.push(PlacedOp::Alloc {
                residency: residency(tensor.id),
                bytes: tensor.shape.byte_size(tensor.dtype).unwrap(),
            });
        }
        ops.push(PlacedOp::Compute {
            op: operation.clone(),
            executor: METAL,
            timing: OpTiming { estimated_ns: 0 },
        });
    }
    ComputeGraph {
        format_version: compute_ir::WIRE_FORMAT_VERSION,
        ops,
        constants,
        outputs: graph
            .outputs
            .iter()
            .map(|id| tensors[id.0 as usize].clone())
            .collect(),
        inputs: graph
            .inputs
            .iter()
            .map(|input| tensors[input.id.0 as usize].clone())
            .collect(),
        tensors,
    }
}

fn native_device() -> MetalExecutor {
    let device = MetalExecutor::new().expect("Metal must be available on this test host");
    device.set_our_id(METAL);
    device
}

fn verify_layout(device: &MetalExecutor, graph: Graph, expected: &[u32]) {
    let placed = placed(&graph);
    let output = placed.outputs[0].residency.buffer;
    let allocations: Vec<_> = placed
        .tensors
        .iter()
        .map(|tensor| tensor.residency.buffer)
        .collect();
    let response = device.handle(ExecutorRequest::Dispatch {
        job_id: 10,
        graph: placed,
    });
    assert!(
        matches!(response, ExecutorResponse::DispatchDone { .. }),
        "{response:?}"
    );
    assert_eq!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: output,
            offset: 0,
            len: expected.len() as u64 * 4
        }),
        ExecutorResponse::BufferData {
            buffer: output,
            data: pack(expected)
        },
    );
    for buffer in allocations {
        assert_eq!(
            device.handle(ExecutorRequest::FreeBuffer { buffer }),
            ExecutorResponse::BufferFreed
        );
    }
}

#[test]
fn strided_middle_axis_slice_preserves_raw_f32_words() {
    let mut builder = GraphBuilder::new();
    let mut words: Vec<_> = (0..30).map(|word| word * 0x1100).collect();
    words[3..6].copy_from_slice(&[0x80000000, 0x7fa12345, 0x00000001]);
    let input = builder.constant(DType::F32, Shape::from(&[2, 5, 3]), pack(&words));
    let sliced = builder.slice(&input, 1, 1, 5, 2);
    builder.output(&sliced);
    let expected: Vec<_> = [3, 9, 18, 24]
        .into_iter()
        .flat_map(|start| words[start..start + 3].iter().copied())
        .collect();
    verify_layout(&native_device(), builder.build().unwrap(), &expected);
}

#[test]
fn concat_middle_axis_skips_empty_operand_and_accepts_a_repeated_source() {
    let mut builder = GraphBuilder::new();
    let first_words = [1, 0x80000000, 0x7fc01234, 4, 5, 6, 7, 8];
    let second_words = [128, 0x80000001, 0x7f800000, 259];
    let first = builder.constant(DType::F32, Shape::from(&[2, 2, 2]), pack(&first_words));
    let second = builder.constant(DType::F32, Shape::from(&[2, 1, 2]), pack(&second_words));
    let empty = builder.constant(DType::F32, Shape::from(&[2, 0, 2]), Vec::new());
    let output = builder.concat(&[&first, &empty, &second, &first], 1);
    builder.output(&output);
    let expected: Vec<_> = (0..2)
        .flat_map(|row| {
            [
                &first_words[row * 4..row * 4 + 4],
                &second_words[row * 2..row * 2 + 2],
                &first_words[row * 4..row * 4 + 4],
            ]
            .into_iter()
            .flatten()
            .copied()
        })
        .collect();
    verify_layout(&native_device(), builder.build().unwrap(), &expected);
}

#[test]
fn generated_slice_and_concat_match_row_major_coordinate_oracle() {
    let device = native_device();
    for rank in 1..=4 {
        for axis in 0..rank {
            for step in [1u32, 2, 3, 7] {
                let mut dims: Vec<u32> = (0..rank).map(|i| (i % 3 + 2) as u32).collect();
                dims[axis] = 6;
                let input_len: u32 = dims.iter().product();
                let data: Vec<_> = (0..input_len)
                    .map(|index| index.wrapping_mul(0x9e3779b1) ^ 0x7fc000aa)
                    .collect();
                let mut graph = GraphBuilder::new();
                let input = graph.constant(DType::F32, Shape::from(&dims), pack(&data));
                let head = graph.slice(&input, axis as u32, 1, 6, step);
                let tail = graph.slice(&input, axis as u32, 0, 4, 3);
                let empty = graph.slice(&input, axis as u32, 2, 2, 1);
                let joined = graph.concat(&[&tail, &empty, &head], axis as u32);
                graph.output(&joined);

                let destinations: Vec<_> = (0..4)
                    .step_by(3)
                    .chain((1..6).step_by(step as usize))
                    .collect();
                let mut output_dims = dims.clone();
                output_dims[axis] = destinations.len() as u32;
                let output_len: u32 = output_dims.iter().product();
                let expected: Vec<_> = (0..output_len)
                    .map(|mut next| {
                        let mut coords = vec![0; rank];
                        for index in (0..rank).rev() {
                            coords[index] = next % output_dims[index];
                            next /= output_dims[index];
                        }
                        coords[axis] = destinations[coords[axis] as usize];
                        let target = coords
                            .iter()
                            .zip(&dims)
                            .fold(0, |position, (&coord, &extent)| position * extent + coord);
                        data[target as usize]
                    })
                    .collect();
                verify_layout(&device, graph.build().unwrap(), &expected);
            }
        }
    }
}

#[test]
fn late_concat_input_failure_leaves_the_reserved_output_bit_exact() {
    let device = native_device();
    let first_words = [1, 0x80000000];
    let second_words = [43, 0x7fc12345];
    let unchanged = [0x9efd0, 0xff800000, 0x0e4ff, 0x80000001];

    let allocate = |bytes: &[u8]| {
        let ExecutorResponse::BufferAllocated { buffer } =
            device.handle(ExecutorRequest::AllocBuffer {
                bytes: bytes.len() as u64,
            })
        else {
            panic!("Metal allocation refused");
        };
        assert_eq!(
            device.handle(ExecutorRequest::UploadBuffer {
                buffer,
                offset: 0,
                data: bytes.to_vec()
            }),
            ExecutorResponse::BufferUploaded { buffer },
        );
        buffer
    };

    let left_buffer = allocate(&pack(&first_words));
    let undersized = allocate(&[0, 0, 0, 0]);
    let output_buffer = allocate(&pack(&unchanged));
    let mut builder = GraphBuilder::new();
    let left = builder.input(DType::F32, Shape::from(&[2]));
    let right = builder.input(DType::F32, Shape::from(&[2]));
    let result = builder.concat(&[&left, &right], 0);
    builder.output(&result);
    let graph = builder.build().unwrap();
    let assemble = |second| {
        let mut job = placed(&graph);
        for (descriptor, buffer) in job
            .tensors
            .iter_mut()
            .zip([left_buffer, second, output_buffer])
        {
            descriptor.residency.buffer = buffer;
        }
        job.inputs = job.tensors[..2].to_vec();
        job.outputs = job.tensors[2..].to_vec();
        job.ops
            .retain(|operation| !matches!(operation, PlacedOp::Alloc { .. }));
        job
    };
    let download = || {
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: output_buffer,
            offset: 0,
            len: 16,
        })
    };
    for buffer in [undersized, BufferId(9000)] {
        let error = device.handle(ExecutorRequest::Dispatch {
            job_id: 44,
            graph: assemble(buffer),
        });
        assert!(matches!(
            error,
            ExecutorResponse::Error {
                job_id: Some(44),
                ..
            }
        ));
        assert_eq!(
            download(),
            ExecutorResponse::BufferData {
                buffer: output_buffer,
                data: pack(&unchanged)
            }
        );
    }
    let second = allocate(&pack(&second_words));
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 45,
            graph: assemble(second)
        }),
        ExecutorResponse::DispatchDone { job_id: 45, .. },
    ));
    assert_eq!(
        download(),
        ExecutorResponse::BufferData {
            buffer: output_buffer,
            data: pack(&[first_words, second_words].concat()),
        }
    );
}

#[test]
fn empty_slice_checks_logical_input_and_output_allocations() {
    let device = native_device();
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[4]));
    let empty = builder.slice(&input, 0, 2, 2, 1);
    builder.output(&empty);
    let graph = builder.build().unwrap();
    let allocate = |bytes| {
        let ExecutorResponse::BufferAllocated { buffer } =
            device.handle(ExecutorRequest::AllocBuffer { bytes })
        else {
            panic!("Metal allocation refused");
        };
        buffer
    };
    let input_buffer = allocate(16);
    let output_buffer = allocate(0);
    let missing = BufferId(64);
    let run = |input, output| {
        let mut compute = placed(&graph);
        compute.tensors[0].residency.buffer = input;
        compute.tensors[1].residency.buffer = output;
        compute.inputs = compute.tensors[..1].to_vec();
        compute.outputs = compute.tensors[1..].to_vec();
        compute
            .ops
            .retain(|op| !matches!(op, PlacedOp::Alloc { .. }));
        device.handle(ExecutorRequest::Dispatch {
            job_id: 71,
            graph: compute,
        })
    };
    assert!(matches!(
        run(missing, output_buffer),
        ExecutorResponse::Error {
            job_id: Some(71),
            ..
        },
    ));
    assert!(matches!(
        run(input_buffer, missing),
        ExecutorResponse::Error {
            job_id: Some(71),
            ..
        },
    ));
    assert!(matches!(
        run(input_buffer, output_buffer),
        ExecutorResponse::DispatchDone { job_id: 71, .. },
    ));
    assert_eq!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: output_buffer,
            offset: 0,
            len: 0
        }),
        ExecutorResponse::BufferData {
            buffer: output_buffer,
            data: Vec::new()
        },
    );
}

#[test]
fn repeated_concat_spans_the_retained_command_limit() {
    let mut graph = GraphBuilder::new();
    let word = 0x7fc02111;
    let piece = graph.constant(DType::F32, Shape::from(&[1]), pack(&[word]));
    let inputs = vec![&piece; 130];
    let output = graph.concat(&inputs, 0);
    graph.output(&output);
    verify_layout(&native_device(), graph.build().unwrap(), &[word; 130]);
}
