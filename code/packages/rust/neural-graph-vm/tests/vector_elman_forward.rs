use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Shape, TensorId};
use neural_graph_vm::vector_elman_forward::{
    build_vector_elman_forward_graph, VectorElmanForwardError, VectorElmanForwardParameters,
};

fn params<'a>(
    input_weights: &'a [f32],
    recurrent_weights: &'a [f32],
    biases: &'a [f32],
) -> VectorElmanForwardParameters<'a> {
    VectorElmanForwardParameters {
        input_weights,
        recurrent_weights,
        biases,
    }
}

fn execute(graph: &Graph, inputs: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let bytes: Vec<_> = inputs
        .iter()
        .map(|column| {
            column
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect()
        })
        .collect();
    run_graph_on_cpu(graph, &bytes)
        .unwrap()
        .into_iter()
        .map(|encoded| {
            let (words, remainder) = encoded.as_chunks();
            assert!(remainder.is_empty());
            words.iter().copied().map(f32::from_le_bytes).collect()
        })
        .collect()
}

fn reference(inputs: &[Vec<f32>], weights: VectorElmanForwardParameters<'_>) -> Vec<Vec<f64>> {
    let width = weights.biases.len();
    let batch = inputs[0].len() / width;
    let mut outputs = vec![vec![0.0; batch * width]; inputs.len() - 1];
    for (row, initial) in inputs[0].chunks_exact(width).enumerate() {
        let mut previous: Vec<f64> = initial.iter().copied().map(f64::from).collect();
        for (samples, output) in inputs[1..].iter().zip(&mut outputs) {
            let next: Vec<_> = (0..width)
                .map(|destination| {
                    let recurrent: f64 = previous
                        .iter()
                        .enumerate()
                        .map(|(source, state)| {
                            state
                                * f64::from(weights.recurrent_weights[source * width + destination])
                        })
                        .sum();
                    (recurrent
                        + f64::from(samples[row]) * f64::from(weights.input_weights[destination])
                        + f64::from(weights.biases[destination]))
                    .tanh()
                })
                .collect();
            output[row * width..(row + 1) * width].copy_from_slice(&next);
            previous = next;
        }
    }
    outputs
}

fn assert_states(actual: &[Vec<f32>], expected: &[Vec<f64>]) {
    assert_eq!(actual.len(), expected.len());
    for (step, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(actual.len(), expected.len());
        for (index, (&actual, &expected)) in actual.iter().zip(expected).enumerate() {
            assert!(
                (f64::from(actual) - expected).abs() <= 2e-6,
                "step {step}, value {index}: {actual} vs {expected}",
            );
        }
    }
}

#[test]
fn owns_parameters_and_binds_every_state_in_order() {
    let mut recurrent = [0.25, -0.5, 0.75, 0.125];
    let weights = params(&[0.75, -0.5], &recurrent, &[0.0625, -0.125]);
    let inputs = vec![
        vec![0.25, -0.5, -0.125, 0.75],
        vec![0.5, 1.0],
        vec![-0.5, 0.25],
        vec![0.0, 0.5],
    ];
    let expected = reference(&inputs, weights);
    let lowered = build_vector_elman_forward_graph(2, 3, weights).unwrap();
    recurrent.fill(0.0);

    assert_eq!(lowered.initial_state, TensorId(0));
    assert_eq!(lowered.samples, [TensorId(1), TensorId(2), TensorId(3)]);
    assert_eq!(lowered.states, lowered.graph.outputs);
    assert_eq!(lowered.states.len(), 3);
    assert_eq!(lowered.graph.ops.len(), 19);
    assert_eq!(lowered.graph.constants.len(), 3);
    for tensor in lowered.graph.inputs.iter().chain(
        lowered
            .states
            .iter()
            .map(|&id| lowered.graph.tensor(id).unwrap()),
    ) {
        assert_eq!(tensor.dtype, DType::F32);
        let width = if lowered.samples.contains(&tensor.id) {
            1
        } else {
            2
        };
        assert_eq!(tensor.shape, Shape::from(&[2, width]));
    }

    let actual = execute(&lowered.graph, &inputs);
    // Asymmetric recurrent weights make a source/destination transpose observable.
    assert_states(
        &[actual[0][..2].to_vec()],
        &[vec![0.125_f64.tanh(), (-0.5625_f64).tanh()]],
    );
    assert_states(&actual, &expected);
    let transposed = params(&[0.75, -0.5], &[0.25, 0.75, -0.5, 0.125], &[0.0625, -0.125]);
    let transposed_graph = build_vector_elman_forward_graph(2, 3, transposed)
        .unwrap()
        .graph;
    let wrong = execute(&transposed_graph, &inputs);
    assert!((wrong[0][0] - actual[0][0]).abs() > 0.2);
}

#[test]
fn early_sample_changes_final_state_only_with_recurrence() {
    let inputs = vec![vec![0.25, -0.5], vec![0.25], vec![0.0], vec![0.25]];
    let mut altered = inputs.clone();
    altered[1][0] = -0.5;
    for memory in [0.0, 0.75] {
        let recurrent = [memory, -0.25 * memory, 0.5 * memory, memory];
        let weights = params(&[0.5, -0.25], &recurrent, &[0.125, -0.0625]);
        let graph = build_vector_elman_forward_graph(1, 3, weights)
            .unwrap()
            .graph;
        let before = execute(&graph, &inputs);
        let after = execute(&graph, &altered);
        assert_ne!(before[0], after[0]);
        assert_eq!(before[2] == after[2], memory == 0.0);
        assert_states(&before, &reference(&inputs, weights));
        assert_states(&after, &reference(&altered, weights));
    }
}

#[test]
fn generated_batches_match_every_state_of_an_independent_model() {
    let mut seed = 110_u32;
    let mut vector = |length| {
        (0..length)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 12) as f32 / (1_u32 << 20) as f32 - 0.5
            })
            .collect::<Vec<_>>()
    };
    for case in 0..128 {
        let batch = 1 + case % 5;
        let steps = 1 + case % 13;
        let width = 1 + case % 16;
        let weights = vector(width);
        let recurrent = vector(width * width);
        let biases = vector(width);
        let parameters = params(&weights, &recurrent, &biases);
        let mut inputs = vec![vector(batch * width)];
        inputs.extend((0..steps).map(|_| vector(batch)));
        let graph = build_vector_elman_forward_graph(batch as u32, steps as u32, parameters)
            .unwrap()
            .graph;
        assert_states(&execute(&graph, &inputs), &reference(&inputs, parameters));
    }
}

#[test]
fn resource_boundaries_accept_last_batch_and_reject_next() {
    use VectorElmanForwardError::{TensorStorageLimit, WorkLimit};

    let wide = params(&[0.0; 16], &[0.0; 256], &[0.0; 16]);
    let graph = build_vector_elman_forward_graph(7_710, 16, wide)
        .unwrap()
        .graph;
    let work = 7_710_u64 * 16 * (16 * 16 + 16);
    assert_eq!(work, 33_553_920);
    assert!(matches!(
        build_vector_elman_forward_graph(7_711, 16, wide),
        Err(WorkLimit)
    ));
    assert_eq!(graph.ops.len(), 84);

    let narrow = params(&[0.25], &[0.5], &[0.0]);
    let columns = 6 * 64 + 2;
    let batch = (16 * 1024 * 1024 - 6) / columns;
    let graph = build_vector_elman_forward_graph(batch, 64, narrow)
        .unwrap()
        .graph;
    let bytes: u64 = graph
        .tensors
        .iter()
        .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
        .sum();
    assert_eq!(bytes, 4 * (u64::from(columns) * u64::from(batch) + 6));
    assert!(bytes <= 64 * 1024 * 1024 && bytes + 4 * u64::from(columns) > 64 * 1024 * 1024);
    assert!(matches!(
        build_vector_elman_forward_graph(batch + 1, 64, narrow),
        Err(TensorStorageLimit),
    ));
}

#[test]
fn malformed_shapes_and_f32_parameters_fail_cleanly() {
    use VectorElmanForwardError::{InvalidShape, NonFiniteParameters};

    let valid = params(&[0.25], &[0.5], &[0.0]);
    assert!(build_vector_elman_forward_graph(65_535, 1, valid).is_ok());
    for (batch, steps) in [(0, 1), (1, 0), (1, 65), (65_536, 1), (u32::MAX, u32::MAX)] {
        assert!(matches!(
            build_vector_elman_forward_graph(batch, steps, valid),
            Err(InvalidShape),
        ));
    }

    let mut seed = 373_u32;
    for case in 0..384 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match case % 19 {
            0 => f32::NAN,
            1 => f32::NEG_INFINITY,
            2 => f32::INFINITY,
            _ => f32::from_bits(seed),
        };
        let mut input = [0.5; 17];
        let mut recurrence = [0.5; 17 * 17];
        let mut bias = [0.0; 17];
        let width = 1 + (seed as usize >> 16) % 17;
        let fault = case % 6;
        let mut sizes = [width, width * width, width];
        match fault {
            0 => input[..width][case % width] = value,
            1 => recurrence[..width * width][case % (width * width)] = value,
            2 => bias[..width][case % width] = value,
            _ => sizes[fault - 3] -= 1,
        }
        let parameters = params(
            &input[..sizes[0]],
            &recurrence[..sizes[1]],
            &bias[..sizes[2]],
        );
        let result = build_vector_elman_forward_graph(2, 4, parameters);
        if width > 16 || fault >= 3 {
            assert!(matches!(result, Err(InvalidShape)));
        } else if value.is_finite() {
            assert!(result.is_ok());
        } else {
            assert!(matches!(result, Err(NonFiniteParameters)));
        }
    }

    let graph = build_vector_elman_forward_graph(2, 1, valid).unwrap().graph;
    assert!(run_graph_on_cpu(&graph, &[vec![0; 8]]).is_err());
    assert!(run_graph_on_cpu(&graph, &[vec![0; 8], vec![0; 4]]).is_err());
    let good = vec![vec![0.0, 0.5], vec![0.25, 0.75]];
    assert_states(&execute(&graph, &good), &reference(&good, valid));
}
