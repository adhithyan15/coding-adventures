use compute_ir::{ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_cpu::{run_graph_on_cpu, CpuExecutor};
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape, TensorId};

fn mean_graph(dims: &[u32], axes: &[u32], keep_dims: bool) -> Graph {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::U8, Shape::from(dims));
    let mean = builder.reduce_mean(&input, axes.to_vec(), keep_dims);
    builder.output(&mean);
    builder.build().unwrap()
}

fn execute_mean(dims: &[u32], axes: &[u32], keep_dims: bool, bytes: Vec<u8>) -> Vec<u8> {
    let graph = mean_graph(dims, axes, keep_dims);
    let [mean] = run_graph_on_cpu(&graph, &[bytes])
        .unwrap()
        .try_into()
        .unwrap();
    mean
}

#[test]
fn high_values_are_summed_before_truncating() {
    assert_eq!(execute_mean(&[2], &[], false, vec![254, 255]), [254]);
}

#[test]
fn exactly_256_bytes_have_a_nonzero_divisor() {
    assert_eq!(execute_mean(&[256], &[0], false, vec![250; 256]), [250]);
}

#[test]
fn preserves_full_count_across_byte_width_boundary() {
    let mut over = vec![255; 256];
    over.push(0);
    assert_eq!(execute_mean(&[255], &[], false, vec![250; 255]), [250]);
    assert_eq!(execute_mean(&[257], &[], false, over), [254]);
    assert_eq!(execute_mean(&[258], &[], false, vec![255; 258]), [255]);
    assert_eq!(execute_mean(&[257], &[0; 64], false, vec![250; 257]), [250]);
}

// Walk the Cartesian product of retained coordinates first. For each output
// group, visit only its selected input coordinates and use an independent
// 64-bit total and cardinality. No stride/output routing from the evaluator.
fn reference_mean(dims: &[u32], axes: &[u32], input: &[u8]) -> Vec<u8> {
    fn collect(dims: &[u32], selected: &[Option<u32>], prefix: usize, input: &[u8]) -> (u64, u64) {
        let Some((&width, remaining)) = dims.split_first() else {
            return (u64::from(input[prefix]), 1);
        };
        let prefix = prefix * width as usize;
        if let Some(at) = selected[0] {
            return collect(remaining, &selected[1..], prefix + at as usize, input);
        }
        let mut sum = 0;
        let mut count = 0;
        for at in 0..width {
            let (part, items) = collect(remaining, &selected[1..], prefix + at as usize, input);
            sum += part;
            count += items;
        }
        (sum, count)
    }

    fn visit(
        dims: &[u32],
        axes: &[u32],
        coordinates: &mut Vec<Option<u32>>,
        input: &[u8],
        means: &mut Vec<u8>,
    ) {
        let axis = coordinates.len();
        if axis == dims.len() {
            let (sum, count) = collect(dims, coordinates, 0, input);
            means.push(sum.checked_div(count).unwrap_or(0) as u8);
        } else if axes.is_empty() || axes.contains(&(axis as u32)) {
            coordinates.push(None);
            visit(dims, axes, coordinates, input, means);
            coordinates.pop();
        } else {
            for coord in 0..dims[axis] {
                coordinates.push(Some(coord));
                visit(dims, axes, coordinates, input, means);
                coordinates.pop();
            }
        }
    }

    let mut means = Vec::new();
    visit(dims, axes, &mut Vec::new(), input, &mut means);
    means
}

#[test]
fn routes_noncontiguous_groups_and_preserves_keep_dims() {
    let dims = [2, 3, 257];
    let bytes: Vec<u8> = (0..2 * 3 * 257)
        .map(|i| (219 + (i / 257) * 5 + i % 9) as u8)
        .collect();
    let want = reference_mean(&dims, &[0, 2], &bytes);
    assert_eq!(want, [230, 235, 240]);

    for (axes, keep, shape) in [
        (&[0, 2][..], false, &[3][..]),
        (&[2, 0][..], true, &[1, 3, 1][..]),
        (&[2, 0, 2][..], true, &[1, 3, 1][..]),
    ] {
        let g = mean_graph(&dims, axes, keep);
        assert_eq!(g.tensor(g.outputs[0]).unwrap().shape.dims, shape);
        assert_eq!(
            run_graph_on_cpu(&g, std::slice::from_ref(&bytes)).unwrap(),
            std::slice::from_ref(&want)
        );
    }
}

#[test]
fn all_axes_scalar_and_zero_sized_groups_are_distinct() {
    let bytes = vec![240, 250, 244, 255];
    let g = mean_graph(&[2, 2], &[], true);
    assert_eq!(g.tensor(g.outputs[0]).unwrap().shape.dims, [1, 1]);
    assert_eq!(
        run_graph_on_cpu(&g, std::slice::from_ref(&bytes)).unwrap(),
        [[247]]
    );
    assert_eq!(execute_mean(&[2, 2], &[1, 0], false, bytes), [247]);
    assert_eq!(execute_mean(&[], &[], false, vec![251]), [251]);
    assert_eq!(execute_mean(&[2, 0, 3], &[1], false, vec![]), [0; 6]);
    assert_eq!(execute_mean(&[2, 0, 3], &[], true, vec![]), [0]);
    assert!(execute_mean(&[2, 0, 3], &[0], false, vec![]).is_empty());
}

#[test]
fn u8_sum_still_wraps_and_u8_max_keeps_its_identity() {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::U8, Shape::from(&[2, 2]));
    let sum = builder.reduce_sum(&input, vec![1], false);
    let max = builder.reduce_max(&input, vec![1], false);
    let mean = builder.reduce_mean(&input, vec![1], false);
    for output in [&sum, &max, &mean] {
        builder.output(output);
    }
    let graph = builder.build().unwrap();
    let err = run_graph_on_cpu(&graph, &[vec![240, 250, 244]]).unwrap_err();
    assert!(err.contains("byte length mismatch"), "{err}");
    let result = run_graph_on_cpu(&graph, &[vec![240, 250, 244, 255]]).unwrap();
    assert_eq!(result, [[234, 243], [250, 255], [245, 249]]);
}

#[test]
fn mean_matches_independent_groups_for_seeded_shapes() {
    let mut seed = 20_853_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let mut checked_groups = 0;
    for setting in 0..512 {
        let rank = (next() % 5) as usize;
        let mut dims: Vec<_> = (0..rank).map(|_| next() % 5).collect();
        if rank != 0 && setting % 4 == 0 {
            dims[0] = 255 + next() % 4;
        }
        let mut axes: Vec<_> = (0..rank as u32).filter(|_| next() % 3 == 0).collect();
        if axes.len() > 1 && setting % 3 == 0 {
            axes.reverse();
            axes.push(axes[0]);
        }
        let keep_dims = next() % 2 == 0;
        let size = dims.iter().map(|&dim| dim as usize).product();
        let bytes: Vec<_> = (0..size).map(|_| next() as u8).collect();
        let want = reference_mean(&dims, &axes, &bytes);
        let actual = execute_mean(&dims, &axes, keep_dims, bytes);
        assert_eq!(
            actual, want,
            "setting {setting}: {dims:?}, {axes:?}, {keep_dims}"
        );
        checked_groups += want.len();
    }
    assert!(checked_groups > 2_000);
    eprintln!("512 graph settings, {checked_groups} exact reference group means");
}

fn dispatch_u8_mean(
    executor: &CpuExecutor,
    input: &PlacedTensor,
    output: &PlacedTensor,
    axes: Vec<u32>,
) -> ExecutorResponse {
    let graph = ComputeGraph {
        format_version: compute_ir::WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![output.clone()],
        constants: vec![],
        ops: vec![PlacedOp::Compute {
            op: Op::ReduceMean {
                input: input.id,
                axes,
                keep_dims: false,
                output: output.id,
            },
            executor: CPU_EXECUTOR,
            timing: OpTiming { estimated_ns: 0 },
        }],
        tensors: vec![input.clone(), output.clone()],
    };
    executor.handle(ExecutorRequest::Dispatch { job_id: 1, graph })
}

#[test]
fn directly_dispatched_mean_keeps_valid_bytes_after_axis_refusal() {
    let executor = CpuExecutor::new();
    let allocate = |bytes| match executor.handle(ExecutorRequest::AllocBuffer { bytes }) {
        ExecutorResponse::BufferAllocated { buffer } => buffer,
        other => panic!("allocate: {other:?}"),
    };
    let shape = Shape::from(&[2, 256]);
    let input = PlacedTensor {
        id: TensorId(0),
        dtype: DType::U8,
        shape,
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer: allocate(512),
        },
    };
    let output = PlacedTensor {
        id: TensorId(1),
        dtype: DType::U8,
        shape: Shape::from(&[2]),
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer: allocate(2),
        },
    };
    let data = [vec![255; 256], vec![193; 256]].concat();
    assert!(matches!(
        executor.handle(ExecutorRequest::UploadBuffer {
            buffer: input.residency.buffer,
            offset: 0,
            data,
        }),
        ExecutorResponse::BufferUploaded { .. }
    ));
    let dispatch = |axes| dispatch_u8_mean(&executor, &input, &output, axes);
    let read = || match executor.handle(ExecutorRequest::DownloadBuffer {
        buffer: output.residency.buffer,
        offset: 0,
        len: 2,
    }) {
        ExecutorResponse::BufferData { data, .. } => data,
        other => panic!("download: {other:?}"),
    };
    assert!(matches!(
        dispatch(vec![1]),
        ExecutorResponse::DispatchDone { .. }
    ));
    assert_eq!(read(), [255, 193]);
    assert!(matches!(
        dispatch(vec![2]),
        ExecutorResponse::Error { message, .. } if message.contains("axis out of range")
    ));
    assert_eq!(read(), [255, 193]);
    assert!(matches!(
        dispatch(vec![1, 1]),
        ExecutorResponse::DispatchDone { .. }
    ));
    assert_eq!(read(), [255, 193]);
}

#[test]
fn directly_dispatched_empty_mean_rejects_wrong_output_metadata() {
    let executor = CpuExecutor::new();
    let allocate = |bytes| match executor.handle(ExecutorRequest::AllocBuffer { bytes }) {
        ExecutorResponse::BufferAllocated { buffer } => Residency {
            executor: CPU_EXECUTOR,
            buffer,
        },
        other => panic!("allocate: {other:?}"),
    };
    let input = PlacedTensor {
        id: TensorId(0),
        dtype: DType::U8,
        shape: Shape::from(&[2, 0]),
        residency: allocate(0),
    };
    let mut output = PlacedTensor {
        id: TensorId(1),
        dtype: DType::U8,
        shape: Shape::from(&[1, 2]),
        residency: allocate(8),
    };
    assert!(matches!(
        executor.handle(ExecutorRequest::UploadBuffer {
            buffer: output.residency.buffer,
            offset: 0,
            data: vec![31, 47],
        }),
        ExecutorResponse::BufferUploaded { .. }
    ));
    let read = || match executor.handle(ExecutorRequest::DownloadBuffer {
        buffer: output.residency.buffer,
        offset: 0,
        len: 2,
    }) {
        ExecutorResponse::BufferData { data, .. } => data,
        other => panic!("download: {other:?}"),
    };
    assert!(matches!(
        dispatch_u8_mean(&executor, &input, &output, vec![1]),
        ExecutorResponse::Error { message, .. } if message.contains("output dtype or shape")
    ));
    assert_eq!(read(), [31, 47]);
    output.shape = Shape::from(&[2]);
    output.dtype = DType::I32;
    assert!(matches!(
        dispatch_u8_mean(&executor, &input, &output, vec![1]),
        ExecutorResponse::Error { message, .. } if message.contains("output dtype or shape")
    ));
    assert_eq!(read(), [31, 47]);
    output.dtype = DType::U8;
    assert!(matches!(
        dispatch_u8_mean(&executor, &input, &output, vec![1]),
        ExecutorResponse::DispatchDone { .. }
    ));
    assert_eq!(read(), [0, 0]);
}
