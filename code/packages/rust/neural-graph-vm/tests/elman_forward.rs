use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Shape, TensorId};
use neural_graph_vm::elman_forward::{
    build_elman_forward_graph, ElmanForwardError, ElmanParameters,
};

fn parameters(input_weight: f32, recurrent_weight: f32, bias: f32) -> ElmanParameters {
    ElmanParameters {
        input_weight,
        recurrent_weight,
        bias,
    }
}

fn execute(graph: &Graph, inputs: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let bytes: Vec<_> = inputs
        .iter()
        .map(|column| {
            column
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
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

fn reference(inputs: &[Vec<f32>], params: ElmanParameters) -> Vec<Vec<f64>> {
    // Independent loop across each example. Promote inputs and weights
    // separately so the oracle need not emulate the MatrixIR primitives.
    let mut output = vec![vec![0.0; inputs[0].len()]; inputs.len() - 1];
    for (row, &initial) in inputs[0].iter().enumerate() {
        let mut state = f64::from(initial);
        for (sample, state_column) in inputs[1..].iter().zip(&mut output) {
            state = (f64::from(params.input_weight) * f64::from(sample[row])
                + f64::from(params.recurrent_weight) * state
                + f64::from(params.bias))
            .tanh();
            state_column[row] = state;
        }
    }
    output
}

fn assert_states(observed: &[Vec<f32>], expected: &[Vec<f64>]) {
    assert_eq!(observed.len(), expected.len());
    for (step, (actual, expected)) in observed.iter().zip(expected).enumerate() {
        assert_eq!(actual.len(), expected.len());
        for (row, (&actual, &expected)) in actual.iter().zip(expected).enumerate() {
            assert!(
                (f64::from(actual) - expected).abs() <= 2e-6,
                "state {step} row {row}: {actual} vs {expected}",
            );
        }
    }
}

#[test]
fn binds_initial_state_and_every_post_step_column() {
    let params = parameters(0.75, -0.5, 0.125);
    let lowered = build_elman_forward_graph(2, 3, params).unwrap();
    assert_eq!(lowered.initial_state, TensorId(0));
    assert_eq!(lowered.samples, [TensorId(1), TensorId(2), TensorId(3)]);
    assert_eq!(lowered.states, lowered.graph.outputs);
    assert_eq!(lowered.states.len(), 3);
    assert_eq!(lowered.graph.ops.len(), 21);
    assert_eq!(lowered.graph.constants.len(), 3);
    for tensor in lowered.graph.inputs.iter().chain(
        lowered
            .states
            .iter()
            .map(|&id| lowered.graph.tensor(id).unwrap()),
    ) {
        assert_eq!(tensor.dtype, DType::F32);
        assert_eq!(tensor.shape, Shape::from(&[2, 1]));
    }

    let columns = vec![
        vec![0.25, -0.125],
        vec![0.5, 1.0],
        vec![-0.5, 0.25],
        vec![0.0, 0.5],
    ];
    let actual = execute(&lowered.graph, &columns);
    // From the hand-expanded affine terms at time zero: 0.375 and
    // 0.9375 before the activation, respectively.
    assert_states(&actual[..1], &[vec![0.375_f64.tanh(), 0.9375_f64.tanh()]]);
    assert_states(&actual, &reference(&columns, params));
}

#[test]
fn history_perturbation_reaches_final_state_only_with_memory() {
    let baseline = vec![
        vec![0.25, -0.5],
        vec![0.25, 0.75],
        vec![0.0, 0.0],
        vec![0.25, 0.25],
    ];
    let mut altered = baseline.clone();
    altered[1] = vec![-0.5, -0.25];
    for recurrence in [0.0, 0.75] {
        let params = parameters(0.5, recurrence, 0.125);
        let graph = build_elman_forward_graph(2, 3, params).unwrap().graph;
        let baseline_states = execute(&graph, &baseline);
        let altered_states = execute(&graph, &altered);
        assert_ne!(baseline_states[0], altered_states[0]);
        assert_eq!(baseline_states[2] == altered_states[2], recurrence == 0.0);
        assert_states(&baseline_states, &reference(&baseline, params));
        assert_states(&altered_states, &reference(&altered, params));
    }
}

#[test]
fn generated_batches_all_states_match_independent_model() {
    let mut seed = 110_u32;
    let mut sample = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 12) as f32 / (1_u32 << 20) as f32 - 0.5
    };
    for case in 0..128 {
        let rows = 1 + case % 5;
        let steps = 1 + case % 13;
        let params = parameters(sample(), sample(), sample());
        let columns: Vec<_> = (0..=steps)
            .map(|_| (0..rows).map(|_| sample()).collect::<Vec<_>>())
            .collect();
        let graph = build_elman_forward_graph(rows, steps, params)
            .unwrap()
            .graph;
        assert_states(&execute(&graph, &columns), &reference(&columns, params));
    }
}

#[test]
fn dimension_and_total_storage_caps_cover_all_graph_tensors() {
    use ElmanForwardError::{InvalidShape, TensorStorageLimit};
    let params = parameters(0.25, 0.5, 0.0);
    for (rows, steps) in [(0, 1), (1, 0), (1, 65), (65_536, 1), (u32::MAX, u32::MAX)] {
        assert!(matches!(
            build_elman_forward_graph(rows, steps, params),
            Err(InvalidShape)
        ));
    }
    let columns = 6 * 64 + 4;
    let largest_batch = ((16 * 1024 * 1024) - 6) / columns;
    let max_graph = build_elman_forward_graph(largest_batch, 64, params)
        .unwrap()
        .graph;
    let bytes: u64 = max_graph
        .tensors
        .iter()
        .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
        .sum();
    assert_eq!(bytes, u64::from(4 * (largest_batch * columns + 6)));
    assert!(bytes <= 64 * 1024 * 1024);
    assert_eq!(max_graph.ops.len(), 326);
    assert!(matches!(
        build_elman_forward_graph(largest_batch + 1, 64, params),
        Err(TensorStorageLimit),
    ));
}

#[test]
fn bounded_f32_parameter_faults_and_bad_buffers_fail_cleanly() {
    let mut seed = 373_u32;
    for case in 0..384 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match case % 19 {
            0 => f32::NAN,
            1 => f32::NEG_INFINITY,
            2 => f32::INFINITY,
            _ => f32::from_bits(seed),
        };
        let params = match case % 3 {
            0 => parameters(value, 0.5, 0.0),
            1 => parameters(0.5, value, 0.0),
            _ => parameters(0.5, 0.5, value),
        };
        let result = build_elman_forward_graph(2, 4, params);
        if value.is_finite() {
            assert!(result.is_ok());
        } else {
            assert!(matches!(
                result,
                Err(ElmanForwardError::NonFiniteParameters)
            ));
        }
    }

    let graph = build_elman_forward_graph(2, 1, parameters(1.0, 0.25, 0.0))
        .unwrap()
        .graph;
    assert!(run_graph_on_cpu(&graph, &[vec![0; 8]]).is_err());
    assert!(run_graph_on_cpu(&graph, &[vec![0; 8], vec![0; 4]]).is_err());
    let valid = vec![vec![0.0, 0.5], vec![0.25, 0.75]];
    assert_states(
        &execute(&graph, &valid),
        &reference(&valid, parameters(1.0, 0.25, 0.0)),
    );
}
