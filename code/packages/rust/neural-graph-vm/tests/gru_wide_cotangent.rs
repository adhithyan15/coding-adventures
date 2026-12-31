use matrix_cpu::run_graph_on_cpu;
use neural_graph_vm::gru_step_adjoints::{
    build_gru_step_adjoints, build_gru_step_forward, GruStepAdjointsError, GruStepForwardInputs,
    GruStepGateInputs, GruStepInputs, GruStepWideCotangentError, GRU_STEP_WIDE_COTANGENT_LIMIT,
};

fn zero_gate() -> GruStepGateInputs<'static> {
    GruStepGateInputs {
        input_weights: &[0.0],
        recurrent_weights: &[0.0],
        biases: &[0.0],
    }
}

fn single(seed: &[f32]) -> GruStepInputs<'_> {
    GruStepInputs {
        samples: &[-2.0],
        previous_state: &[2.0],
        upstream_hidden: seed,
        reset: zero_gate(),
        update: zero_gate(),
        candidate: zero_gate(),
    }
}

#[test]
fn opt_in_preserves_raw_seed_bits_and_default_admission() {
    let lowered = build_gru_step_adjoints(1, 1, 1).unwrap();
    let bound = GRU_STEP_WIDE_COTANGENT_LIMIT;
    assert_eq!(bound, 2.0_f32.powi(26));
    for seed in [-2.0, -0.0, 0.0, 2.0] {
        let block = [seed];
        let values = single(&block);
        let legacy = lowered.encode_inputs(&values).unwrap();
        assert_eq!(legacy[2], seed.to_le_bytes());
        assert_eq!(
            lowered.encode_inputs_with_wide_cotangent(&values).unwrap(),
            legacy
        );
    }
    for seed in [-bound, -3.0, 3.0, bound] {
        let block = [seed];
        let values = single(&block);
        assert_eq!(
            lowered.encode_inputs(&values).unwrap_err(),
            GruStepAdjointsError::InputValue {
                binding: "upstream_hidden",
                index: 0
            }
        );
        let wide = lowered.encode_inputs_with_wide_cotangent(&values).unwrap();
        assert_eq!(wide[2], seed.to_le_bytes());
        assert_eq!(wide[0], (-2.0f32).to_le_bytes());
        assert_eq!(wide[1], 2.0f32.to_le_bytes());
    }
}

#[test]
fn opt_in_keeps_primal_bounds_and_reports_the_upstream_index() {
    let lowered = build_gru_step_adjoints(2, 1, 1).unwrap();
    let bound = GRU_STEP_WIDE_COTANGENT_LIMIT;
    for rejected in [
        bound.next_up(),
        (-bound).next_down(),
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        let seeds = [3.0, rejected];
        let values = GruStepInputs {
            samples: &[0.0, 0.0],
            previous_state: &[1.0, 2.0],
            ..single(&seeds)
        };
        assert_eq!(
            lowered
                .encode_inputs_with_wide_cotangent(&values)
                .unwrap_err(),
            GruStepWideCotangentError::UpstreamValue { index: 1 }
        );
    }

    let gate = GruStepGateInputs {
        biases: &[3.0],
        ..zero_gate()
    };
    let adjoints = build_gru_step_adjoints(1, 1, 1).unwrap();
    let mut inputs = single(&[3.0]);
    inputs.candidate = gate;
    let expected = GruStepAdjointsError::InputValue {
        binding: "candidate_bias",
        index: 0,
    };
    assert_eq!(
        adjoints
            .encode_inputs_with_wide_cotangent(&inputs)
            .unwrap_err(),
        GruStepWideCotangentError::Input(expected.clone())
    );

    let forward = build_gru_step_forward(1, 1, 1).unwrap();
    let input = GruStepForwardInputs {
        samples: inputs.samples,
        previous_state: inputs.previous_state,
        reset: inputs.reset,
        update: inputs.update,
        candidate: inputs.candidate,
    };
    assert_eq!(forward.encode_inputs(&input).unwrap_err(), expected);

    assert_eq!(
        adjoints
            .encode_inputs_with_wide_cotangent(&single(&[]))
            .unwrap_err(),
        GruStepWideCotangentError::Input(GruStepAdjointsError::InputLength {
            binding: "upstream_hidden",
            expected: 1,
            actual: 0,
        })
    );
}

#[test]
fn rounded_gate_saturation_remains_visible_at_the_wide_boundary() {
    let lowered = build_gru_step_adjoints(1, 4, 1).unwrap();
    let zero = GruStepGateInputs {
        input_weights: &[0.0; 4],
        ..zero_gate()
    };
    let inputs = GruStepInputs {
        samples: &[2.0; 4],
        previous_state: &[0.5],
        upstream_hidden: &[GRU_STEP_WIDE_COTANGENT_LIMIT],
        reset: zero,
        update: GruStepGateInputs {
            input_weights: &[2.0; 4],
            biases: &[2.0],
            ..zero
        },
        candidate: zero,
    };
    let payloads = lowered.encode_inputs_with_wide_cotangent(&inputs).unwrap();
    let results = run_graph_on_cpu(lowered.graph(), &payloads).unwrap();
    assert_eq!(lowered.output_bindings()[8].name, "update_bias_adjoint");
    assert_eq!(results[8], 0.0_f32.to_le_bytes());
    let tail = (-18.0_f64).exp();
    let analytic = -0.5 * f64::from(GRU_STEP_WIDE_COTANGENT_LIMIT) * tail / (1.0 + tail).powi(2);
    assert!((-0.512..-0.510).contains(&analytic));
}
