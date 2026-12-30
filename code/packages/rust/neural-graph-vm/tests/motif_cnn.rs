use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Shape};
use neural_graph_vm::motif_cnn::{
    build_motif_cnn_graph, MotifCnnError, MotifFilter, RowPreprocessing,
};

fn filter(taps: &[f32], bias: f32, head_weight: f32) -> MotifFilter<'_> {
    MotifFilter {
        taps,
        bias,
        head_weight,
    }
}

fn execute(graph: &Graph, runtime_input: &[f32]) -> Vec<f32> {
    let bytes = runtime_input.iter().flat_map(|x| x.to_le_bytes()).collect();
    let outputs = run_graph_on_cpu(graph, &[bytes]).unwrap();
    let [encoded] = outputs.as_slice() else {
        panic!("expected one output");
    };
    let (data, trailing) = encoded.as_chunks();
    assert!(trailing.is_empty());
    data.iter().copied().map(f32::from_le_bytes).collect()
}

fn sigmoid(value: f64) -> f64 {
    1.0 / (1.0 + (-value).exp())
}

fn close(actual: f32, expected: f64, tolerance: f64) {
    assert!(
        (f64::from(actual) - expected).abs() <= tolerance,
        "actual {actual}, expected {expected}, tolerance {tolerance}",
    );
}

#[test]
fn asymmetric_windows_pool_per_filter_and_preserve_batches() {
    let shape = Shape::from(&[2, 3]);
    let filters = [
        filter(&[0.5, -0.25], 0.125, 0.75),
        filter(&[-0.25, 0.5], 0.0625, -0.5),
    ];
    let graph = build_motif_cnn_graph(&shape, &filters, 0.125, RowPreprocessing::None).unwrap();
    assert_eq!(graph.inputs[0].shape, shape);
    assert_eq!(graph.inputs[0].dtype, DType::F32);
    assert_eq!(graph.outputs.len(), 1);
    let output = graph.tensor(graph.outputs[0]).unwrap();
    assert_eq!(output.shape, Shape::from(&[2, 1]));
    assert_eq!(output.dtype, DType::F32);
    let actual = execute(&graph, &[2., 0., -2., 0., 2., 1.]);
    let independently_computed_peaks = [[1.125_f64, -0.4375_f64], [0.875, 1.0625]];
    for (&p, [left, right]) in actual.iter().zip(independently_computed_peaks) {
        close(
            p,
            sigmoid(0.75 * left.tanh() - 0.5 * right.tanh() + 0.125),
            2e-6,
        );
    }
    assert!((actual[0] - actual[1]).abs() > 0.1);
}

#[test]
fn exact_width_centering_cancels_row_offset() {
    let shape = Shape::from(&[2, 4]);
    let filters = [filter(&[0.25, -0.5, 0.75, 0.25], 0.0, 1.0)];
    let input = [0.25, 0.5, -0.5, -0.25, 4.25, 4.5, 3.5, 3.75];
    let centered = build_motif_cnn_graph(&shape, &filters, 0.0, RowPreprocessing::Center).unwrap();
    let plain = build_motif_cnn_graph(&shape, &filters, 0.0, RowPreprocessing::None).unwrap();
    let centered_output = execute(&centered, &input);
    let plain_output = execute(&plain, &input);
    assert_eq!(centered_output[0], centered_output[1]);
    assert!((plain_output[0] - plain_output[1]).abs() > 0.15);
    close(centered_output[0], sigmoid((-0.625_f64).tanh()), 2e-6);
    for graph in [&centered, &plain] {
        let bytes: u64 = graph
            .tensors
            .iter()
            .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
            .sum();
        let extras = if std::ptr::eq(graph, &centered) {
            2 * 8 + 2
        } else {
            0
        };
        assert_eq!(
            bytes,
            4 * (8 + 4 * 2 + 2 * 2 + 13 * 2 + 2 * (4 + 1 + 1 + 3) + extras)
        );
    }
}

#[test]
fn stable_probability_preserves_negative_tail_and_extreme_limits() {
    let shape = Shape::from(&[1, 1]);
    for (logit, expected, tolerance) in [
        (-30.0, sigmoid(-30.0), 1e-18),
        (-1000.0, 0.0, 0.0),
        (1000.0, 1.0, 0.0),
    ] {
        let graph = build_motif_cnn_graph(
            &shape,
            &[filter(&[1.0], 0.0, 0.0)],
            logit,
            RowPreprocessing::None,
        )
        .unwrap();
        close(execute(&graph, &[1.0])[0], expected, tolerance);
    }
}

fn independent_score(
    row: &[f32],
    filters: &[MotifFilter<'_>],
    head_bias: f32,
    preprocessing: RowPreprocessing,
) -> f64 {
    let mean = match preprocessing {
        RowPreprocessing::None => 0.0,
        RowPreprocessing::Center => {
            row.iter().map(|&x| f64::from(x)).sum::<f64>() / row.len() as f64
        }
    };
    let logit = filters
        .iter()
        .map(|filter| {
            let peak = row
                .windows(filter.taps.len())
                .map(|window| {
                    let convolution: f64 = window
                        .iter()
                        .zip(filter.taps)
                        .map(|(&x, &weight)| (f64::from(x) - mean) * f64::from(weight))
                        .sum();
                    convolution + f64::from(filter.bias)
                })
                .fold(f64::NEG_INFINITY, f64::max);
            peak.tanh() * f64::from(filter.head_weight)
        })
        .sum::<f64>()
        + f64::from(head_bias);
    sigmoid(logit)
}

#[test]
fn generated_shapes_match_independent_sliding_window_oracle() {
    let mut seed = 37_u32;
    let mut sample = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 12) as f32 / (1u32 << 20) as f32) - 0.5
    };
    for side in 1..=4 {
        for case in 0..32 {
            let width = 1 + case % 11;
            let taps = 1 + case % width;
            let batch = 1 + case % 3;
            let values: Vec<_> = (0..side)
                .map(|_| (0..taps).map(|_| sample()).collect::<Vec<_>>())
                .collect();
            let filters: Vec<_> = values
                .iter()
                .map(|xs| filter(xs, sample(), sample()))
                .collect();
            let inputs: Vec<_> = (0..batch * width).map(|_| sample()).collect();
            let bias = sample();
            let preprocessing = if case % 2 == 0 {
                RowPreprocessing::None
            } else {
                RowPreprocessing::Center
            };
            let graph = build_motif_cnn_graph(
                &Shape::from(&[batch as u32, width as u32]),
                &filters,
                bias,
                preprocessing,
            )
            .unwrap();
            let actual = execute(&graph, &inputs);
            assert_eq!(actual.len(), batch);
            for (&result, row) in actual.iter().zip(inputs.chunks_exact(width)) {
                close(
                    result,
                    independent_score(row, &filters, bias, preprocessing),
                    2e-6,
                );
            }
        }
    }
}

#[test]
fn invalid_dimensions_kernel_counts_and_resource_caps_fail_early() {
    use MotifCnnError::{InvalidInputShape, InvalidKernels, TensorStorageLimit, WorkLimit};
    let ordinary = [filter(&[1.0], 0.0, 0.0)];
    let build = |dims: &[u32], filters: &[MotifFilter<'_>]| {
        build_motif_cnn_graph(&Shape::from(dims), filters, 0.0, RowPreprocessing::None)
    };
    for shape in [
        &[][..],
        &[2],
        &[1, 2, 3],
        &[0, 2],
        &[2, 0],
        &[1, u32::MAX],
        &[u32::MAX, u32::MAX],
    ] {
        assert_eq!(build(shape, &ordinary), Err(InvalidInputShape));
    }
    for filters in [
        vec![],
        vec![ordinary[0]; 5],
        vec![filter(&[], 0.0, 0.0)],
        vec![filter(&[0.0; 65], 0.0, 0.0)],
        vec![ordinary[0], filter(&[0.0, 0.0], 0.0, 0.0)],
    ] {
        assert_eq!(build(&[1, 65], &filters), Err(InvalidKernels));
    }
    assert_eq!(
        build(&[1, 1], &[filter(&[0.0, 0.0], 0.0, 0.0)]),
        Err(InvalidKernels)
    );
    let filters = [ordinary[0]; 4];
    assert_eq!(build(&[1, 1025], &filters), Err(TensorStorageLimit));
    assert_eq!(build(&[65535, 16], &filters), Err(TensorStorageLimit));
    assert_eq!(build(&[64, 1024], &filters), Err(WorkLimit));
}

#[test]
fn bounded_f32_parameter_faults_are_rejected_without_a_graph() {
    let mut seed = 199_u32;
    for case in 0..384 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match case % 17 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            _ => f32::from_bits(seed),
        };
        let mut taps = [0.25, -0.5];
        let mut bias = 0.01;
        let mut weight = -0.1;
        let mut head_bias = 0.02;
        match case % 4 {
            0 => taps[1] = value,
            1 => bias = value,
            2 => weight = value,
            _ => head_bias = value,
        }
        let result = build_motif_cnn_graph(
            &Shape::from(&[1, 4]),
            &[filter(&taps, bias, weight)],
            head_bias,
            RowPreprocessing::None,
        );
        if value.is_finite() {
            assert!(result.is_ok());
        } else {
            assert_eq!(result, Err(MotifCnnError::NonFiniteParameters));
        }
    }
}
