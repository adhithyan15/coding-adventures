use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Op, Shape, TensorId};
use neural_graph_vm::gru_forward::{
    build_gru_forward_graph, encode_gru_input_columns, GruForwardError, GruForwardParameters,
    GruGateParameters,
};

fn gate<'a>(
    input_weights: &'a [f32],
    recurrent_weights: &'a [f32],
    biases: &'a [f32],
) -> GruGateParameters<'a> {
    GruGateParameters {
        input_weights,
        recurrent_weights,
        biases,
    }
}

fn execute(graph: &Graph, batch: u32, steps: u32, samples: &[f32]) -> Vec<Vec<f32>> {
    let input = encode_gru_input_columns(batch, steps, samples).unwrap();
    run_graph_on_cpu(graph, &input)
        .unwrap()
        .into_iter()
        .map(|bytes| {
            let (words, tail) = bytes.as_chunks::<4>();
            assert!(tail.is_empty());
            words.iter().copied().map(f32::from_le_bytes).collect()
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Formula {
    ResetBefore,
    ResetAfter,
    UpdateRetains,
    CandidateTranspose,
}

fn pulse(value: f64) -> f64 {
    1.0 / (1.0 + (-value).exp())
}

fn reference(
    batch: usize,
    steps: usize,
    samples: &[f32],
    parameters: &GruForwardParameters<'_>,
    form: Formula,
) -> Vec<Vec<f64>> {
    let width = parameters.reset.input_weights.len();
    let mut outputs = vec![vec![0.0; batch * width]; steps];
    for row in 0..batch {
        let mut old = vec![0.0; width];
        for (step, states) in outputs.iter_mut().enumerate() {
            let sample = f64::from(samples[step * batch + row]);
            let gates = |gate: GruGateParameters<'_>| {
                (0..width)
                    .map(|dest| {
                        let feedback: f64 = old
                            .iter()
                            .enumerate()
                            .map(|(source, state)| {
                                state * f64::from(gate.recurrent_weights[source * width + dest])
                            })
                            .sum();
                        pulse(
                            sample * f64::from(gate.input_weights[dest])
                                + feedback
                                + f64::from(gate.biases[dest]),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let reset = gates(parameters.reset);
            let update = gates(parameters.update);
            let mut next = Vec::with_capacity(width);
            for dest in 0..width {
                let candidate = parameters.candidate;
                let feedback: f64 = old
                    .iter()
                    .enumerate()
                    .map(|(source, &state)| {
                        let index = if matches!(form, Formula::CandidateTranspose) {
                            dest * width + source
                        } else {
                            source * width + dest
                        };
                        let reset_index = if matches!(form, Formula::ResetAfter) {
                            dest
                        } else {
                            source
                        };
                        f64::from(candidate.recurrent_weights[index]) * state * reset[reset_index]
                    })
                    .sum();
                let fresh = (sample * f64::from(candidate.input_weights[dest])
                    + feedback
                    + f64::from(candidate.biases[dest]))
                .tanh();
                let write = if matches!(form, Formula::UpdateRetains) {
                    1.0 - update[dest]
                } else {
                    update[dest]
                };
                next.push((1.0 - write) * old[dest] + write * fresh);
            }
            states[row * width..(row + 1) * width].copy_from_slice(&next);
            old = next;
        }
    }
    outputs
}

fn assert_close(actual: &[Vec<f32>], expected: &[Vec<f64>]) {
    assert_eq!(actual.len(), expected.len());
    for (step, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(actual.len(), expected.len());
        for (value, (&a, &b)) in actual.iter().zip(expected).enumerate() {
            assert!(
                (f64::from(a) - b).abs() <= 3e-6,
                "step {step}, value {value}: {a} vs {b}"
            );
        }
    }
}

#[test]
fn scalar_zero_initial_and_time_major_bindings_match_hand_expansion() {
    let half = gate(&[0.0], &[0.0], &[0.0]);
    let parameters = GruForwardParameters {
        reset: half,
        update: half,
        candidate: gate(&[1.0], &[1.0], &[0.0]),
    };
    let lowered = build_gru_forward_graph(2, 2, &parameters).unwrap();
    let samples = [0.75, -0.5, 0.0, 0.25];
    assert_eq!(lowered.samples, [TensorId(0), TensorId(1)]);
    assert_eq!(lowered.states, lowered.graph.outputs);
    assert_eq!(lowered.states.len(), 2);
    for input in &lowered.graph.inputs {
        assert_eq!(
            (input.dtype, &input.shape),
            (DType::F32, &Shape::from(&[2, 1]))
        );
    }
    let actual = execute(&lowered.graph, 2, 2, &samples);
    let a = 0.5 * 0.75_f64.tanh();
    let b = 0.5 * (-0.5_f64).tanh();
    let expected = vec![
        vec![a, b],
        vec![
            0.5 * a + 0.5 * (0.5 * a).tanh(),
            0.5 * b + 0.5 * (0.25 + 0.5 * b).tanh(),
        ],
    ];
    assert_close(&actual, &expected);
    assert_close(
        &actual,
        &reference(2, 2, &samples, &parameters, Formula::ResetBefore),
    );
}

#[test]
fn asymmetric_reset_and_update_controls_distinguish_gate_equations() {
    let reset = gate(&[0.0, 0.0], &[0.0; 4], &[-1.5, 1.5]);
    let update = gate(&[0.0, 0.0], &[0.0; 4], &[-0.75, 0.75]);
    let candidate = gate(&[1.5, -0.75], &[0.2, 1.25, -1.5, 0.1], &[0.1, -0.3]);
    let parameters = GruForwardParameters {
        reset,
        update,
        candidate,
    };
    let graph = build_gru_forward_graph(2, 3, &parameters).unwrap().graph;
    let samples = [0.8, -0.6, -0.25, 0.5, 0.4, 0.25];
    let actual = execute(&graph, 2, 3, &samples);
    let correct = reference(2, 3, &samples, &parameters, Formula::ResetBefore);
    assert_close(&actual, &correct);
    for mutant in [
        Formula::ResetAfter,
        Formula::UpdateRetains,
        Formula::CandidateTranspose,
    ] {
        let wrong = reference(2, 3, &samples, &parameters, mutant);
        assert!(actual[1]
            .iter()
            .zip(&wrong[1])
            .any(|(&a, &b)| (f64::from(a) - b).abs() > 0.02));
    }

    let mut history = samples;
    history[0] = -samples[0];
    let changed = execute(&graph, 2, 3, &history);
    assert!(actual[2][..2]
        .iter()
        .zip(&changed[2][..2])
        .any(|(&a, &b)| (a - b).abs() > 0.01));
    assert_eq!(&actual[2][2..], &changed[2][2..]);
    let no_input = GruForwardParameters {
        candidate: gate(&[0.0, 0.0], candidate.recurrent_weights, candidate.biases),
        ..parameters
    };
    let graph = build_gru_forward_graph(2, 3, &no_input).unwrap().graph;
    assert_eq!(
        execute(&graph, 2, 3, &history),
        execute(&graph, 2, 3, &samples)
    );
}

#[test]
fn generated_trajectories_match_independent_f64_equations() {
    let mut seed = 726_u32;
    let mut vector = |length| {
        (0..length)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 32_768.0 - 1.0
            })
            .collect::<Vec<_>>()
    };
    for case in 0..96_u32 {
        let batch = 1 + case % 4;
        let steps = 1 + case % 9;
        let width = 1 + case % 8;
        let lengths = [width, width * width, width];
        let [r_input, r_state, r_bias] = lengths.map(&mut vector);
        let [z_input, z_state, z_bias] = lengths.map(&mut vector);
        let [n_input, n_state, n_bias] = lengths.map(&mut vector);
        let params = GruForwardParameters {
            reset: gate(&r_input, &r_state, &r_bias),
            update: gate(&z_input, &z_state, &z_bias),
            candidate: gate(&n_input, &n_state, &n_bias),
        };
        let inputs = vector(batch * steps);
        let graph = build_gru_forward_graph(batch, steps, &params)
            .unwrap()
            .graph;
        assert_close(
            &execute(&graph, batch, steps, &inputs),
            &reference(
                batch as usize,
                steps as usize,
                &inputs,
                &params,
                Formula::ResetBefore,
            ),
        );
    }
}

#[test]
fn maximum_dimensions_pin_tensor_and_work_accounting() {
    let width = 8;
    let gate = gate(&[2.0; 8], &[2.0; 64], &[-2.0; 8]);
    let parameters = GruForwardParameters {
        reset: gate,
        update: gate,
        candidate: gate,
    };
    let graph = build_gru_forward_graph(256, 16, &parameters).unwrap().graph;
    assert_eq!(graph.inputs.len(), 16);
    assert_eq!(graph.outputs.len(), 16);
    assert_eq!(graph.ops.len(), 528);
    assert_eq!(graph.tensors.len(), 555);
    assert_eq!(graph.constants.len(), 11);
    let sizes: Vec<_> = graph
        .tensors
        .iter()
        .map(|t| t.shape.byte_size(t.dtype).unwrap())
        .collect();
    assert_eq!(sizes.iter().copied().max(), Some(2_048 * 4));
    assert_eq!(sizes.iter().sum::<u64>(), 4_253_584);
    let terms: u64 = graph
        .ops
        .iter()
        .map(|op| {
            let Op::MatMul { a, b, .. } = op else {
                return 0;
            };
            let x = graph.tensor(*a).unwrap();
            let y = graph.tensor(*b).unwrap();
            u64::from(x.shape.dims[0]) * u64::from(x.shape.dims[1]) * u64::from(y.shape.dims[1])
        })
        .sum();
    assert_eq!(terms, 884_736);
    assert!(graph
        .outputs
        .iter()
        .all(|&id| { graph.tensor(id).unwrap().shape == Shape::from(&[256, width]) }));
    for (batch, steps) in [(256, 17), (257, 16), (0, 1), (1, 0), (u32::MAX, u32::MAX)] {
        let error = build_gru_forward_graph(batch, steps, &parameters).unwrap_err();
        assert_eq!(error, GruForwardError::InvalidShape);
        assert!(error.to_string().contains("steps"));
        assert_eq!(encode_gru_input_columns(batch, steps, &[]), Err(error));
    }
}

#[test]
fn shape_length_and_numeric_fuzz_fail_before_encoding() {
    let valid = gate(&[1.0, -1.0], &[0.0; 4], &[0.0; 2]);
    let parameters = GruForwardParameters {
        reset: valid,
        update: valid,
        candidate: valid,
    };
    for bad_width in [gate(&[], &[], &[]), gate(&[1.0; 9], &[0.0; 81], &[0.0; 9])] {
        let bad = GruForwardParameters {
            reset: bad_width,
            ..parameters
        };
        assert_eq!(
            build_gru_forward_graph(1, 1, &bad).unwrap_err(),
            GruForwardError::InvalidShape
        );
    }
    for malformed in [
        gate(&[1.0], &[0.0; 4], &[0.0; 2]),
        gate(&[1.0; 2], &[0.0; 3], &[0.0; 2]),
        gate(&[1.0; 2], &[0.0; 4], &[0.0; 3]),
    ] {
        let bad = GruForwardParameters {
            candidate: malformed,
            ..parameters
        };
        let error = build_gru_forward_graph(1, 1, &bad).unwrap_err();
        assert_eq!(error, GruForwardError::ParameterLength);
        assert!(error.to_string().contains("length"));
    }
    let good = [-0.0, 2.0, -2.0, 0.0];
    let encoded = encode_gru_input_columns(2, 2, &good).unwrap();
    assert_eq!(encoded[0][..4], (-0.0_f32).to_le_bytes());
    assert_eq!(encoded[1][..4], (-2.0_f32).to_le_bytes());
    let error = encode_gru_input_columns(2, 2, &good[..3]).unwrap_err();
    assert_eq!(error, GruForwardError::InputLength);
    assert!(error.to_string().contains("length"));
    let mut seed = 745_u32;
    for case in 0..480 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match case % 11 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -f32::from_bits(2.0_f32.to_bits() + 1),
            _ => f32::from_bits(seed),
        };
        let mut altered = [[0.0; 2], [0.0; 2]];
        let mut recurrent = [0.0; 4];
        match case % 3 {
            0 => altered[0][case % 2] = value,
            1 => recurrent[case % 4] = value,
            _ => altered[1][case % 2] = value,
        }
        let tested = gate(&altered[0], &recurrent, &altered[1]);
        let candidate = match (case / 3) % 3 {
            0 => GruForwardParameters {
                reset: tested,
                ..parameters
            },
            1 => GruForwardParameters {
                update: tested,
                ..parameters
            },
            _ => GruForwardParameters {
                candidate: tested,
                ..parameters
            },
        };
        let mut samples = good;
        samples[case % 4] = value;
        let model = build_gru_forward_graph(2, 2, &candidate);
        let inputs = encode_gru_input_columns(2, 2, &samples);
        if value.abs() <= 2.0 {
            assert!(model.is_ok() && inputs.is_ok());
        } else {
            let model = model.unwrap_err();
            let inputs = inputs.unwrap_err();
            assert_eq!(model, GruForwardError::ParameterValue);
            assert_eq!(inputs, GruForwardError::InputValue);
            assert!(model.to_string().contains("finite"));
            assert!(inputs.to_string().contains("finite"));
        }
    }
}
