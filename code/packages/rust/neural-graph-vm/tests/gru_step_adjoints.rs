use matrix_cpu::run_graph_on_cpu;
use neural_graph_vm::gru_step_adjoints::{
    build_gru_step_adjoints, GruStepAdjointsError, GruStepGateInputs, GruStepInputs,
};

fn apply(
    batch: u32,
    input_width: u32,
    hidden_width: u32,
    values: &GruStepInputs<'_>,
) -> Vec<Vec<f32>> {
    let lowered = build_gru_step_adjoints(batch, input_width, hidden_width).unwrap();
    let encoded = lowered.encode_inputs(values).unwrap();
    run_graph_on_cpu(lowered.graph(), encoded.as_slice())
        .unwrap()
        .iter()
        .map(|output| {
            output
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&word| f32::from_le_bytes(word))
                .collect()
        })
        .collect()
}

#[test]
fn zero_logits_produce_exact_gate_and_carry_adjoints() {
    let gate = GruStepGateInputs {
        input_weights: &[0.0],
        recurrent_weights: &[0.0],
        biases: &[0.0],
    };
    let inputs = GruStepInputs {
        samples: &[1.0],
        previous_state: &[1.0],
        upstream_hidden: &[1.0],
        reset: gate,
        update: gate,
        candidate: gate,
    };
    let expected = [
        0.5, 0.0, 0.5, 0.0, 0.0, 0.0, -0.25, -0.25, -0.25, 0.5, 0.25, 0.5,
    ];
    assert_eq!(apply(1, 1, 1, &inputs), expected.map(|word| vec![word]));
}

#[test]
fn invalid_extent_and_nonfinite_value_are_refused_before_encoding() {
    let gate = GruStepGateInputs {
        input_weights: &[0.0],
        recurrent_weights: &[0.0],
        biases: &[0.0],
    };
    let mut inputs = GruStepInputs {
        samples: &[2.0],
        previous_state: &[-2.0],
        upstream_hidden: &[0.5],
        reset: gate,
        update: gate,
        candidate: gate,
    };
    assert!(matches!(
        build_gru_step_adjoints(0, 1, 1),
        Err(GruStepAdjointsError::InvalidShape)
    ));
    assert!(matches!(
        build_gru_step_adjoints(1, 5, 1),
        Err(GruStepAdjointsError::InvalidShape)
    ));
    let lowered = build_gru_step_adjoints(1, 1, 1).unwrap();
    let encoded = lowered.encode_inputs(&inputs).unwrap();
    assert_eq!(encoded[0], 2.0f32.to_le_bytes());
    assert_eq!(encoded[1], (-2.0f32).to_le_bytes());

    inputs.candidate.biases = &[];
    assert_eq!(
        lowered.encode_inputs(&inputs).unwrap_err(),
        GruStepAdjointsError::InputLength {
            binding: "candidate_bias",
            expected: 1,
            actual: 0
        }
    );
    inputs.candidate.biases = &[0.0];
    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        2.0f32.next_up(),
        (-2.0f32).next_down(),
    ] {
        let rejected = GruStepInputs {
            upstream_hidden: std::slice::from_ref(&bad),
            ..inputs
        };
        assert_eq!(
            lowered.encode_inputs(&rejected).unwrap_err(),
            GruStepAdjointsError::InputValue {
                binding: "upstream_hidden",
                index: 0
            }
        );
    }
}

#[test]
fn named_bindings_match_order_shape_and_resource_limits() {
    for batch in 1..=4 {
        for input in 1..=4 {
            for hidden in 1..=4 {
                let lowered = build_gru_step_adjoints(batch, input, hidden).unwrap();
                let graph = lowered.graph();
                let args = lowered.input_bindings();
                let results = lowered.output_bindings();
                let mut expected = vec![[batch, input], [batch, hidden], [batch, hidden]];
                for _ in 0..3 {
                    expected.extend([[input, hidden], [hidden, hidden], [1, hidden]]);
                }
                let mut output_shape = expected.clone();
                output_shape[0] = [batch, hidden];
                output_shape[1] = [batch, input];
                assert_eq!(graph.ops.len(), 82);
                assert!(
                    graph
                        .tensors
                        .iter()
                        .map(|t| t.shape.numel().unwrap())
                        .sum::<u64>()
                        <= 1404
                );

                for (position, (binding, shape)) in args.iter().zip(expected).enumerate() {
                    assert_eq!(binding.tensor, graph.inputs[position].id);
                    assert_eq!(graph.tensor(binding.tensor).unwrap().shape.dims, shape);
                }
                for (position, (binding, shape)) in results.iter().zip(output_shape).enumerate() {
                    assert_eq!(binding.tensor, graph.outputs[position]);
                    assert_eq!(graph.tensor(binding.tensor).unwrap().shape.dims, shape);
                }
                assert_eq!(args[2].name, "upstream_hidden");
                assert_eq!(results[2].name, "previous_state_adjoint");
                assert_eq!(results[3].name, "reset_input_weight_adjoint");
                assert_eq!(results[6].name, "update_input_weight_adjoint");
                assert_eq!(results[9].name, "candidate_input_weight_adjoint");
            }
        }
    }
}

#[test]
fn independent_batch_rows_sum_only_the_shared_parameter_adjoints() {
    let mut state = 0x892e_4e91u32;
    let mut payload = |length| -> Vec<f32> {
        (0..length)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (((state >> 24) & 63) as i32 - 32) as f32 / 32.0
            })
            .collect()
    };

    for (batch, input, hidden) in [(2, 1, 4), (3, 2, 4), (4, 4, 2), (4, 4, 4)] {
        let x = payload(batch * input);
        let previous = payload(batch * hidden);
        let upstream = payload(batch * hidden);
        let w: [_; 3] = std::array::from_fn(|_| payload(input * hidden));
        let u: [_; 3] = std::array::from_fn(|_| payload(hidden * hidden));
        let b: [_; 3] = std::array::from_fn(|_| payload(hidden));
        let [reset, update, candidate] = std::array::from_fn(|gate| GruStepGateInputs {
            input_weights: &w[gate],
            recurrent_weights: &u[gate],
            biases: &b[gate],
        });
        let values = GruStepInputs {
            samples: &x,
            previous_state: &previous,
            upstream_hidden: &upstream,
            reset,
            update,
            candidate,
        };

        let observed = apply(batch as u32, input as u32, hidden as u32, &values);
        let mut summed = observed[3..]
            .iter()
            .map(|array| vec![0.0; array.len()])
            .collect::<Vec<_>>();
        for row in 0..batch {
            let values = GruStepInputs {
                samples: &x[row * input..(row + 1) * input],
                previous_state: &previous[row * hidden..(row + 1) * hidden],
                upstream_hidden: &upstream[row * hidden..(row + 1) * hidden],
                ..values
            };
            let separate = apply(1, input as u32, hidden as u32, &values);
            for (position, width) in [hidden, input, hidden].into_iter().enumerate() {
                assert_eq!(
                    observed[position][row * width..(row + 1) * width],
                    separate[position],
                );
            }
            for (sum, local) in summed.iter_mut().zip(&separate[3..]) {
                for (accumulator, value) in sum.iter_mut().zip(local) {
                    *accumulator += value;
                }
            }
        }
        for (batch_gradient, sum) in observed[3..].iter().flatten().zip(summed.iter().flatten()) {
            assert!((batch_gradient - sum).abs() <= 1e-6);
        }
    }
}
