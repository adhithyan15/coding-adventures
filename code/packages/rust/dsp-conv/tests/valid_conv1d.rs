use dsp_conv::{build_valid_conv1d_graph, ValidConv1dError};
use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Shape, TensorId};

fn run(graph: &Graph, input: &[f32]) -> Vec<f32> {
    let byte_inputs = [input
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect()];
    let outputs = run_graph_on_cpu(graph, &byte_inputs).expect("MatrixIR CPU execution");
    assert_eq!(outputs.len(), 1);
    let (encoded, remainder) = outputs[0].as_chunks();
    assert!(remainder.is_empty());
    encoded.iter().copied().map(f32::from_le_bytes).collect()
}

#[test]
fn asymmetric_kernel_preserves_batch_and_tap_order() {
    let graph = build_valid_conv1d_graph(&Shape::from(&[2, 5]), &[2., -1., 0.5], 0.25).unwrap();
    assert_eq!(graph.inputs.len(), 1);
    assert_eq!(graph.inputs[0].id, TensorId(0));
    assert_eq!(graph.inputs[0].dtype, DType::F32);
    assert_eq!(graph.inputs[0].shape.dims, [2, 5]);
    let names = std::collections::BTreeMap::from([("motif_response", graph.outputs[0])]);
    let output = graph.tensor(names["motif_response"]).unwrap();
    assert_eq!(output.shape.dims, [2, 3]);
    assert_eq!(output.dtype, DType::F32);
    assert_eq!(
        run(&graph, &[1., 3., -2., 4., -1., -1., 0., 2., -3., 1.]),
        [-1.75, 10.25, -8.25, -0.75, -3.25, 7.75],
    );
    assert!(run_graph_on_cpu(&graph, &[vec![0; 36]]).is_err());
}

#[test]
fn exact_width_and_separate_f32_accumulation() {
    let graph = build_valid_conv1d_graph(&Shape::from(&[2, 3]), &[1.; 3], 0.5).unwrap();
    assert_eq!(graph.tensor(graph.outputs[0]).unwrap().shape.dims, [2, 1]);
    assert_eq!(
        run(&graph, &[16_777_216., 1., -16_777_216., 5., -2., 3.]),
        [0.5, 6.5],
    );
    let graph =
        build_valid_conv1d_graph(&Shape::from(&[1, 2]), &[1., 1. + f32::EPSILON], 0.).unwrap();
    assert_eq!(run(&graph, &[-1., 1. - f32::EPSILON]), [0.]);
}

#[test]
fn scalar_f32_oracle_matches_native_cpu_graphs() {
    for batch in [1, 2, 5] {
        for width in 1..=9 {
            let input: Vec<_> = (0..batch * width)
                .map(|index| ((index * 7 % 19) as f32 - 9.) / 11.)
                .collect();
            for taps in 1..=width {
                let kernel: Vec<_> = (0..taps)
                    .map(|index| ((index * 5 % 13) as f32 - 6.) / 7.)
                    .collect();
                let bias = 0.13;
                let expected: Vec<_> = input
                    .chunks_exact(width as usize)
                    .flat_map(|row| row.windows(taps as usize))
                    .map(|window| {
                        window
                            .iter()
                            .zip(&kernel)
                            .fold(0., |sum, (&sample, &tap)| sum + sample * tap)
                            + bias
                    })
                    .collect();
                let graph =
                    build_valid_conv1d_graph(&Shape::from(&[batch, width]), &kernel, bias).unwrap();
                let actual = run(&graph, &input);
                assert_eq!(
                    actual, expected,
                    "batch {batch}, width {width}, taps {taps}"
                );
            }
        }
    }
}

#[test]
fn shape_kernel_and_graph_storage_checks_fail_closed() {
    for dims in [&[][..], &[8], &[1, 2, 3], &[0, 8], &[8, 0]] {
        assert_eq!(
            build_valid_conv1d_graph(&Shape::from(dims), &[1.], 0.),
            Err(ValidConv1dError::InvalidInputShape)
        );
    }
    for (width, kernel) in [(1, vec![]), (1, vec![1.; 2]), (257, vec![1.; 257])] {
        assert_eq!(
            build_valid_conv1d_graph(&Shape::from(&[1, width]), &kernel, 0.),
            Err(ValidConv1dError::InvalidKernelLength)
        );
    }
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for (tap, bias) in [(value, 0.), (1., value)] {
            assert_eq!(
                build_valid_conv1d_graph(&Shape::from(&[1, 1]), &[tap], bias),
                Err(ValidConv1dError::NonFiniteParameter)
            );
        }
    }
    for dims in [[u32::MAX, u32::MAX], [1, 2_097_152]] {
        assert_eq!(
            build_valid_conv1d_graph(&Shape::from(&dims), &[1.], 0.),
            Err(ValidConv1dError::TensorStorageLimit)
        );
    }
    assert!(build_valid_conv1d_graph(&Shape::from(&[1, 2_097_151]), &[1.], 0.).is_ok());
    assert!(build_valid_conv1d_graph(&Shape::from(&[1, 256]), &[1.; 256], 0.).is_ok());
}

#[test]
fn tensor_storage_counts_constant_literal_and_materialized_output() {
    let at_limit = Shape::from(&[10, 139_810]);
    let exceeding = Shape::from(&[10, 139_811]);
    let taps = [0.75, 0.5];
    let graph = build_valid_conv1d_graph(&at_limit, &taps, 1.).unwrap();
    let logical_bytes: u64 = graph
        .tensors
        .iter()
        .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
        .sum();
    assert_eq!(logical_bytes, 67_108_392);

    assert_eq!(
        build_valid_conv1d_graph(&exceeding, &taps, 1.),
        Err(ValidConv1dError::TensorStorageLimit)
    );
}
