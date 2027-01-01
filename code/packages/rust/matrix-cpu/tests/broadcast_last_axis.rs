use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::{ErrorCode, ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_cpu::CpuExecutor;
use matrix_ir::{DType, Op, Shape, TensorId};

fn advance(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn words(dtype: DType, count: usize, seed: &mut u64) -> Vec<u8> {
    let cases: &[u64] = match dtype {
        DType::F32 | DType::I32 => &[
            0,
            0x8000_0000,
            1,
            0x807f_ffff,
            0x7f80_0000,
            0xff80_0000,
            0x7f80_4321,
            0xffc0_1234,
        ],
        DType::F64 => &[
            0,
            0x8000_0000_0000_0000,
            1,
            0x800f_ffff_ffff_ffff,
            0x7ff0_0000_0000_0000,
            0xfff0_0000_0000_0000,
            0x7ff0_0000_0000_4321,
            0xfff8_0000_0000_1234,
        ],
        DType::U8 => &[0, 0x80, 1, 0xff, 0x7f],
    };
    let width = dtype.size_bytes();
    let mut raw = Vec::with_capacity(count * width);
    for index in 0..count {
        let word = cases.get(index).copied().unwrap_or_else(|| advance(seed));
        raw.extend_from_slice(&word.to_le_bytes()[..width]);
    }
    raw
}

fn count(shape: &[u32]) -> usize {
    shape.iter().map(|&extent| extent as usize).product()
}

// Decode target coordinates and form a source index independently of the
// executor's contiguous-block and row-repeat algorithms.
fn oracle(input: &[u8], source: &[u32], target: &[u32], width: usize) -> Vec<u8> {
    let mut result = Vec::with_capacity(count(target) * width);
    for mut element in 0..count(target) {
        let mut source_pos = 0;
        let mut source_stride = 1;
        for (&input_axis, &output_axis) in source.iter().zip(target).rev() {
            let coord = element % output_axis as usize;
            if input_axis != 1 {
                source_pos += coord * source_stride;
            }
            source_stride *= input_axis as usize;
            element /= output_axis as usize;
        }
        result.extend_from_slice(&input[source_pos * width..(source_pos + 1) * width]);
    }
    result
}

fn reserve(cpu: &CpuExecutor, bytes: &[u8]) -> BufferId {
    let Reply::BufferAllocated { buffer } = cpu.handle(Request::AllocBuffer {
        bytes: bytes.len() as u64,
    }) else {
        panic!("test buffer allocation failed");
    };
    assert_eq!(
        cpu.handle(Request::UploadBuffer {
            buffer,
            offset: 0,
            data: bytes.to_vec()
        }),
        Reply::BufferUploaded { buffer },
    );
    buffer
}

fn read(cpu: &CpuExecutor, buffer: BufferId, count: usize) -> Vec<u8> {
    match cpu.handle(Request::DownloadBuffer {
        buffer,
        offset: 0,
        len: count as u64,
    }) {
        Reply::BufferData {
            buffer: actual,
            data,
        } if actual == buffer => data,
        other => panic!("unexpected download response: {other:?}"),
    }
}

fn dispatch(
    cpu: &CpuExecutor,
    dtype: DType,
    source: &[u32],
    target: &[u32],
    input: BufferId,
    output: BufferId,
) -> Reply {
    let tensor = |id, dims, buffer| PlacedTensor {
        id: TensorId(id),
        dtype,
        shape: Shape::from(dims),
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer,
        },
    };
    let input = tensor(0, source, input);
    let output = tensor(1, target, output);
    let operation = Op::Broadcast {
        input: input.id,
        target_shape: output.shape.clone(),
        output: output.id,
    };
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![output.clone()],
        tensors: vec![input, output],
        constants: Vec::new(),
        ops: vec![PlacedOp::Compute {
            executor: CPU_EXECUTOR,
            op: operation,
            timing: OpTiming { estimated_ns: 0 },
        }],
    };
    cpu.handle(Request::Dispatch { job_id: 5, graph })
}

fn check(dtype: DType, source: &[u32], target: &[u32], seed: &mut u64) {
    let cpu = CpuExecutor::new();
    let raw = words(dtype, count(source), seed);
    let expected = oracle(&raw, source, target, dtype.size_bytes());
    let mut padded_source = raw;
    padded_source.extend([0x57; 5]);
    let input = reserve(&cpu, &padded_source);
    let output = reserve(&cpu, &vec![0xa5; expected.len() + 5]);
    let reply = dispatch(&cpu, dtype, source, target, input, output);
    assert!(
        matches!(reply, Reply::DispatchDone { job_id: 5, .. }),
        "{reply:?}"
    );
    let actual = read(&cpu, output, expected.len() + 5);
    assert_eq!(&actual[..expected.len()], expected);
    assert_eq!(actual[expected.len()..], [0xa5; 5]);
    assert_eq!(read(&cpu, input, padded_source.len()), padded_source);
}

#[test]
fn seeded_last_axis_shapes_and_legacy_layouts_match_raw_word_oracle() {
    let mut seed = 0x8121_455e_c4a2_6336;
    for dtype in [DType::U8, DType::F32, DType::I32, DType::F64] {
        for rank in 1..=4 {
            for width in [1, 2, 3, 5, 7, 16, 33, 65] {
                let mut source: Vec<_> = (1..rank)
                    .map(|_| 1 + (advance(&mut seed) % 7) as u32)
                    .collect();
                source.push(1);
                let mut target = source.clone();
                target[rank - 1] = width;
                check(dtype, &source, &target, &mut seed);
            }
        }
        for (source, target) in [
            (&[][..], &[][..]),
            (&[1, 1, 1][..], &[3, 5, 9][..]),
            (&[1, 4][..], &[8, 4][..]),
            (&[2, 1, 3, 1][..], &[2, 3, 3, 5][..]),
            (&[2, 0, 1][..], &[2, 0, 13][..]),
            (&[2, 3, 1][..], &[2, 3, 0][..]),
        ] {
            check(dtype, source, target, &mut seed);
        }
    }
}

#[test]
fn profiled_decoder_grids_repeat_all_f32_words_bit_for_bit() {
    let mut seed = 0xad47_b5ca_511e_abb7;
    for batch in [8, 32] {
        check(
            DType::F32,
            &[batch, 5, 5, 1],
            &[batch, 5, 5, 336],
            &mut seed,
        );
        check(
            DType::F32,
            &[batch, 5, 336, 1],
            &[batch, 5, 336, 5],
            &mut seed,
        );
    }
}

#[test]
fn alias_reads_original_rows_and_short_destination_refuses_before_writing() {
    let cpu = CpuExecutor::new();
    let dtype = DType::F32;
    let source = [2, 5, 1];
    let target = [2, 5, 3];
    let raw = words(dtype, count(&source), &mut 0x8269_44fd);
    let expected = oracle(&raw, &source, &target, dtype.size_bytes());
    let mut shared = raw.clone();
    shared.resize(expected.len() + 7, 0xa5);
    let alias = reserve(&cpu, &shared);
    let reply = dispatch(&cpu, dtype, &source, &target, alias, alias);
    assert!(
        matches!(reply, Reply::DispatchDone { job_id: 5, .. }),
        "{reply:?}"
    );
    assert_eq!(
        read(&cpu, alias, shared.len()),
        [expected.as_slice(), &[0xa5; 7]].concat()
    );

    let original = reserve(&cpu, &raw);
    let short_bytes = vec![0x73; expected.len() - 1];
    let short = reserve(&cpu, &short_bytes);
    let refused = dispatch(&cpu, dtype, &source, &target, original, short);
    assert!(
        matches!(
            refused,
            Reply::Error {
                code: ErrorCode::RUNTIME_ERROR,
                job_id: Some(5),
                ..
            }
        ),
        "{refused:?}"
    );
    assert_eq!(read(&cpu, short, short_bytes.len()), short_bytes);
    assert_eq!(read(&cpu, original, raw.len()), raw);
}

#[test]
fn raw_dispatch_refuses_mismatched_rank_without_writing() {
    let cpu = CpuExecutor::new();
    let source = reserve(&cpu, &[0x17, 0x83]);
    let original = [0xa5; 12];
    let destination = reserve(&cpu, &original);
    let result = dispatch(&cpu, DType::U8, &[2, 1], &[2, 3, 2], source, destination);
    assert!(
        matches!(result, Reply::Error {
            code: ErrorCode::RUNTIME_ERROR, job_id: Some(5), ref message,
        } if message == "incompatible broadcast shape"),
        "{result:?}",
    );
    assert_eq!(read(&cpu, destination, original.len()), original);
}
