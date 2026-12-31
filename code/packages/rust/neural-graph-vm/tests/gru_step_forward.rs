use matrix_cpu::run_graph_on_cpu;
use neural_graph_vm::gru_step_adjoints::{
    build_gru_step_adjoints, build_gru_step_forward, GruStepAdjointsError, GruStepForwardInputs,
    GruStepGateInputs, GruStepInputs,
};

#[test]
fn forward_uses_caller_state_with_no_seed_input() {
    let gate = GruStepGateInputs {
        input_weights: &[0.0],
        recurrent_weights: &[0.0],
        biases: &[0.0],
    };
    let forward = build_gru_step_forward(1, 1, 1).unwrap();
    let values = GruStepForwardInputs {
        samples: &[2.0],
        previous_state: &[-1.25],
        reset: gate,
        update: gate,
        candidate: gate,
    };
    let encoded = forward.encode_inputs(&values).unwrap();
    assert_eq!(encoded[0], 2.0f32.to_le_bytes());
    assert_eq!(encoded[1], (-1.25f32).to_le_bytes());
    assert_eq!(forward.input_bindings().len(), 11);
    assert_eq!(forward.input_bindings()[2].name, "reset_input_weights");
    assert_eq!(forward.output_binding().name, "next_state");
    assert_eq!(forward.output_binding().tensor, forward.graph().outputs[0]);
    let output = run_graph_on_cpu(forward.graph(), &encoded).unwrap();
    assert_eq!(output, [(-0.625f32).to_le_bytes()]);
}

#[test]
fn forward_and_adjoint_next_state_match_bits_for_every_shape() {
    let mut random = 47u32;
    let mut values = |length| -> Vec<f32> {
        (0..length)
            .map(|_| {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (((random >> 24) & 127) as i32 - 64) as f32 / 64.0
            })
            .collect()
    };
    for b in 1..=4 {
        for i in 1..=4 {
            for h in 1..=4 {
                let sample = values(b * i);
                let previous = values(b * h);
                let seed = values(b * h);
                let w: [_; 3] = std::array::from_fn(|_| values(i * h));
                let u: [_; 3] = std::array::from_fn(|_| values(h * h));
                let z: [_; 3] = std::array::from_fn(|_| values(h));
                let [reset, update, candidate] = std::array::from_fn(|gate| GruStepGateInputs {
                    input_weights: &w[gate],
                    recurrent_weights: &u[gate],
                    biases: &z[gate],
                });
                let inputs = GruStepForwardInputs {
                    samples: &sample,
                    previous_state: &previous,
                    reset,
                    update,
                    candidate,
                };
                let full = GruStepInputs {
                    samples: &sample,
                    previous_state: &previous,
                    upstream_hidden: &seed,
                    reset,
                    update,
                    candidate,
                };
                let forward = build_gru_step_forward(b as u32, i as u32, h as u32).unwrap();
                let adjoints = build_gru_step_adjoints(b as u32, i as u32, h as u32).unwrap();
                assert_eq!(forward.graph().ops.len(), 39);
                assert!(
                    forward
                        .graph()
                        .tensors
                        .iter()
                        .map(|t| t.shape.numel().unwrap())
                        .sum::<u64>()
                        <= 736
                );
                let output =
                    run_graph_on_cpu(forward.graph(), &forward.encode_inputs(&inputs).unwrap())
                        .unwrap();
                let wanted =
                    run_graph_on_cpu(adjoints.graph(), &adjoints.encode_inputs(&full).unwrap())
                        .unwrap();
                assert_eq!(output.as_slice(), &wanted[..1]);
            }
        }
    }
}

#[test]
fn forward_validates_the_final_parameter_before_encoding() {
    let gate = GruStepGateInputs {
        input_weights: &[0.0],
        recurrent_weights: &[0.0],
        biases: &[0.0],
    };
    let mut inputs = GruStepForwardInputs {
        samples: &[2.0],
        previous_state: &[-2.0],
        reset: gate,
        update: gate,
        candidate: gate,
    };
    let lowered = build_gru_step_forward(1, 1, 1).unwrap();
    assert!(matches!(
        build_gru_step_forward(1, 5, 1),
        Err(GruStepAdjointsError::InvalidShape)
    ));
    assert!(lowered.encode_inputs(&inputs).is_ok());
    inputs.candidate.biases = &[];
    assert_eq!(
        lowered.encode_inputs(&inputs).unwrap_err(),
        GruStepAdjointsError::InputLength {
            binding: "candidate_bias",
            expected: 1,
            actual: 0,
        }
    );
    inputs.candidate.biases = &[f32::NAN];
    assert_eq!(
        lowered.encode_inputs(&inputs).unwrap_err(),
        GruStepAdjointsError::InputValue {
            binding: "candidate_bias",
            index: 0,
        }
    );
}
