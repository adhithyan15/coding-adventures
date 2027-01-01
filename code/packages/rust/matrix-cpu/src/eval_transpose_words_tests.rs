use super::{transpose_bytes, transpose_four_byte_plane};
use crate::CpuExecutor;
use compute_ir::{ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_ir::{DType, Op, Shape, TensorId};

fn words(count: usize, seed: u32) -> Vec<u8> {
    let edges = [0, 0x8000_0000, 1, 0x8000_0001, 0x7fc0_1234, 0xff80_5678];
    let mut state = seed;
    (0..count)
        .flat_map(|index| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            edges.get(index).copied().unwrap_or(state).to_le_bytes()
        })
        .collect()
}

fn output_order(input: &[u8], planes: usize, rows: usize, cols: usize, width: usize) -> Vec<u8> {
    let mut expected = Vec::with_capacity(planes * rows * cols * width);
    for p in 0..planes {
        for output_row in 0..cols {
            for output_col in 0..rows {
                let start = ((p * rows + output_col) * cols + output_row) * width;
                expected.extend_from_slice(&input[start..][..width]);
            }
        }
    }
    expected
}

#[test]
fn native_width_weight_planes_match_unaligned_raw_words() {
    for (rows, cols) in [(336, 1344), (1344, 336), (31, 65), (65, 31), (1, 33)] {
        let byte_len = rows * cols * 4;
        let mut input = vec![0xab];
        input.extend(words(rows * cols, 0x5def_0001));
        input.push(0xcd);
        let mut output = vec![0xa5; byte_len + 2];
        let expected = output_order(&input[1..], 1, rows, cols, 4);
        transpose_four_byte_plane(
            &input[1..byte_len + 1],
            &mut output[1..byte_len + 1],
            rows,
            cols,
        );
        assert_eq!(output[1..byte_len + 1], expected);
        assert_eq!((output[0], output[byte_len + 1]), (0xa5, 0xa5));
        // The existing public evaluator accepts a longer buffer prefix.
        assert_eq!(
            transpose_bytes(&input[1..], &[rows as u32, cols as u32], &[1, 0], 4),
            (expected, vec![cols as u32, rows as u32]),
        );
    }
}

#[test]
fn generated_trailing_swaps_keep_plane_and_width_boundaries() {
    let mut shape_seed = 0x5914_4a2fu32;
    for index in 0..384 {
        shape_seed ^= shape_seed << 13;
        shape_seed ^= shape_seed >> 17;
        shape_seed ^= shape_seed << 5;
        let (a, b) = ((index / 3 % 3) as u32, (index % 3) as u32);
        let rows = shape_seed % 68;
        let cols = (shape_seed >> 16) % 68;
        let planes = (a * b) as usize;
        let count = planes * rows as usize * cols as usize;
        for width in [1, 4, 8] {
            let input = words((count * width).div_ceil(4), shape_seed);
            assert_eq!(
                transpose_bytes(&input, &[a, b, rows, cols], &[0, 1, 3, 2], width),
                (
                    output_order(&input, planes, rows as usize, cols as usize, width),
                    vec![a, b, cols, rows],
                ),
            );
        }
    }
}

#[test]
fn nontrailing_and_duplicate_raw_permutations_retain_their_evaluators() {
    let input: Vec<_> = (1..=4u32).flat_map(u32::to_le_bytes).collect();
    let duplicate: Vec<_> = [2, 0, 0, 4u32]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(
        transpose_bytes(&input, &[2, 2], &[0, 0], 4),
        (duplicate, vec![2, 2])
    );
    let moved: Vec<_> = [1, 3, 2, 4u32]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(
        transpose_bytes(&input, &[2, 1, 2], &[2, 0, 1], 4),
        (moved, vec![2, 2, 1])
    );
}

#[test]
fn native_dispatch_validates_extents_and_keeps_same_buffer_staging() {
    let input = words(6, 1);
    let bytes = input.len() as u64;
    for dtype in [DType::F32, DType::I32] {
        let executor = CpuExecutor::new();
        let response = executor.handle(ExecutorRequest::AllocBuffer { bytes });
        let ExecutorResponse::BufferAllocated { buffer } = response else {
            panic!("allocation refused: {response:?}");
        };
        let residency = Residency {
            executor: CPU_EXECUTOR,
            buffer,
        };
        let response = executor.handle(ExecutorRequest::UploadBuffer {
            buffer,
            offset: 0,
            data: input.clone(),
        });
        assert!(!matches!(response, ExecutorResponse::Error { .. }));
        let graph = |dims: &[u32; 2]| {
            let inp = PlacedTensor {
                id: TensorId(0),
                dtype,
                shape: Shape::from(dims),
                residency,
            };
            let out = PlacedTensor {
                id: TensorId(1),
                dtype,
                shape: Shape::from(&[dims[1], dims[0]]),
                residency,
            };
            ComputeGraph {
                format_version: compute_ir::WIRE_FORMAT_VERSION,
                inputs: vec![inp.clone()],
                outputs: vec![out.clone()],
                constants: vec![],
                ops: vec![PlacedOp::Compute {
                    op: Op::Transpose {
                        input: inp.id,
                        perm: vec![1, 0],
                        output: out.id,
                    },
                    executor: CPU_EXECUTOR,
                    timing: OpTiming { estimated_ns: 0 },
                }],
                tensors: vec![inp, out],
            }
        };
        let download = || {
            let response = executor.handle(ExecutorRequest::DownloadBuffer {
                buffer,
                offset: 0,
                len: bytes,
            });
            let ExecutorResponse::BufferData { data, .. } = response else {
                panic!("download refused: {response:?}");
            };
            data
        };
        for (job_id, dims, detail) in [
            (1, [u32::MAX, u32::MAX], "byte_size overflows"),
            (2, [3, 4], "only 24 bytes"),
        ] {
            let response = executor.handle(ExecutorRequest::Dispatch {
                job_id,
                graph: graph(&dims),
            });
            assert!(
                matches!(response, ExecutorResponse::Error { message, .. } if message.contains(detail))
            );
            assert_eq!(download(), input);
        }
        let response = executor.handle(ExecutorRequest::Dispatch {
            job_id: 3,
            graph: graph(&[2, 3]),
        });
        assert!(matches!(response, ExecutorResponse::DispatchDone { .. }));
        assert_eq!(download(), output_order(&input, 1, 2, 3, 4));
    }
}
