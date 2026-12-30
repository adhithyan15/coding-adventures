use neural_framework::scalar_elman::{ElmanParameters, ScalarElman, MAX_ELMAN_STEPS};
use neural_framework::{Activation, Error};

fn parameters(input_weight: f64, recurrent_weight: f64, bias: f64) -> ElmanParameters {
    ElmanParameters {
        input_weight,
        recurrent_weight,
        bias,
    }
}

#[test]
fn replays_nn10_shared_backward_totals_and_update() {
    let sequence = [1.0, 2.0, 0.0];
    let mut model = ScalarElman::new(3, parameters(2.0, 0.5, -1.0), Activation::Relu).unwrap();
    let trace = model.gradients(&sequence, 0.0, 0.0).unwrap();
    assert_eq!(trace.prediction, 0.75);
    assert_eq!(trace.loss, 0.28125);
    assert_eq!(trace.parameter_gradients, parameters(0.9375, 3.0, 1.3125));
    assert_eq!(trace.initial_state_gradient, 0.09375);
    assert_eq!(model.train_step(&sequence, 0.0, 0.0, 0.1).unwrap(), trace);
    let updated = model.parameters();
    close(updated.input_weight, 1.90625, 1e-14);
    close(updated.recurrent_weight, 0.2, 1e-14);
    close(updated.bias, -1.13125, 1e-14);
    assert_eq!(model.predict(&sequence, 0.0).unwrap(), 0.0);
}

#[test]
fn order_and_initial_state_enter_through_the_recurrent_weight() {
    let with_memory = ScalarElman::new(3, parameters(1.0, 0.5, 0.0), Activation::Linear).unwrap();
    let memoryless = ScalarElman::new(3, parameters(1.0, 0.0, 0.0), Activation::Linear).unwrap();
    assert_eq!(with_memory.predict(&[1.0, 0.0, 0.0], 0.0).unwrap(), 0.25);
    assert_eq!(with_memory.predict(&[0.0, 1.0, 0.0], 0.0).unwrap(), 0.5);
    assert_eq!(with_memory.predict(&[1.0, 0.0, 0.0], 2.0).unwrap(), 0.5);
    assert_eq!(memoryless.predict(&[1.0, 0.0, 0.0], 2.0).unwrap(), 0.0);
    assert_eq!(memoryless.predict(&[0.0, 1.0, 0.0], 0.0).unwrap(), 0.0);
    let at_kink = ScalarElman::new(1, parameters(1.0, 1.0, 0.0), Activation::Relu).unwrap();
    let trace = at_kink.gradients(&[0.0], 0.0, 2.0).unwrap();
    assert_eq!(trace.parameter_gradients, parameters(0.0, 0.0, 0.0));
    assert_eq!(trace.initial_state_gradient, 0.0);
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual {actual}, expected {expected}, tolerance {tolerance}",
    );
}

fn scalar_loss(values: [f64; 4], inputs: &[f64], target: f64) -> f64 {
    let [w_input, w_recurrent, bias, initial] = values;
    let state = inputs.iter().fold(initial, |previous, &input| {
        (w_input * input + w_recurrent * previous + bias).tanh()
    });
    0.5 * (state - target).powi(2)
}

#[test]
fn tanh_all_derivatives_match_independent_central_differences() {
    let values = [0.37, -0.23, 0.14, -0.19];
    let inputs = [-0.7, 0.25, 0.4, -0.16, 0.0];
    let model = ScalarElman::new(
        inputs.len(),
        parameters(values[0], values[1], values[2]),
        Activation::Tanh,
    )
    .unwrap();
    let target = 0.23;
    let trace = model.gradients(&inputs, values[3], target).unwrap();
    let actual = [
        trace.parameter_gradients.input_weight,
        trace.parameter_gradients.recurrent_weight,
        trace.parameter_gradients.bias,
        trace.initial_state_gradient,
    ];
    let epsilon = 1e-6;
    for (axis, &gradient) in actual.iter().enumerate() {
        let mut plus = values;
        let mut minus = values;
        plus[axis] += epsilon;
        minus[axis] -= epsilon;
        let expected = (scalar_loss(plus, &inputs, target) - scalar_loss(minus, &inputs, target))
            / (2.0 * epsilon);
        close(gradient, expected, 1e-9);
    }
}

fn check_forward_derivatives(
    inputs: &[f64],
    parameters: ElmanParameters,
    activation: Activation,
    initial: f64,
    target: f64,
) {
    let mut state = initial;
    let mut sensitivities = [0.0, 0.0, 0.0, 1.0];
    // Carry each derivative forward through the recurrence instead of
    // accumulating local contributions in a backward walk.
    for &input in inputs {
        let raw =
            parameters.input_weight * input + parameters.recurrent_weight * state + parameters.bias;
        let (activated, derivative) = match activation {
            Activation::Linear => (raw, 1.0),
            Activation::Relu => {
                if raw > 0.0 {
                    (raw, 1.0)
                } else {
                    (0.0, 0.0)
                }
            }
            Activation::Tanh => (raw.tanh(), 1.0 - raw.tanh().powi(2)),
            Activation::Sigmoid => {
                let value = 1.0 / (1.0 + (-raw).exp());
                (value, value * (1.0 - value))
            }
        };
        for (sensitivity, local) in sensitivities.iter_mut().zip([input, state, 1.0, 0.0]) {
            *sensitivity = derivative * (local + parameters.recurrent_weight * *sensitivity);
        }
        state = activated;
    }

    let model = ScalarElman::new(inputs.len(), parameters, activation).unwrap();
    let trace = model.gradients(inputs, initial, target).unwrap();
    close(model.predict(inputs, initial).unwrap(), state, 1e-12);
    close(trace.prediction, state, 1e-12);
    close(trace.loss, 0.5 * (state - target).powi(2), 1e-12);
    for (actual, sensitivity) in [
        trace.parameter_gradients.input_weight,
        trace.parameter_gradients.recurrent_weight,
        trace.parameter_gradients.bias,
        trace.initial_state_gradient,
    ]
    .into_iter()
    .zip(sensitivities)
    {
        close(actual, (state - target) * sensitivity, 1e-12);
    }
}

#[test]
fn bounded_generated_sequences_match_a_forward_mode_oracle() {
    let mut seed = 47_u64;
    let mut value = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        f64::from((seed >> 32) as u32) / f64::from(u32::MAX) - 0.5
    };
    for activation in [
        Activation::Linear,
        Activation::Relu,
        Activation::Tanh,
        Activation::Sigmoid,
    ] {
        for example in 0..64 {
            let inputs: Vec<_> = (0..1 + example % 9).map(|_| value()).collect();
            check_forward_derivatives(
                &inputs,
                parameters(value(), value(), value()),
                activation,
                value(),
                value(),
            );
        }
    }
}

#[test]
fn validates_lengths_numbers_and_bounds() {
    let p = parameters(0.5, 0.5, 0.0);
    for length in [0, MAX_ELMAN_STEPS + 1, usize::MAX] {
        assert_eq!(
            ScalarElman::new(length, p, Activation::Tanh),
            Err(Error::Shape)
        );
    }
    let longest = ScalarElman::new(MAX_ELMAN_STEPS, p, Activation::Tanh).unwrap();
    assert_eq!(longest.predict(&vec![0.0; MAX_ELMAN_STEPS], 0.0), Ok(0.0));
    let model = ScalarElman::new(2, p, Activation::Tanh).unwrap();
    assert_eq!(model.predict(&[f64::NAN], 0.0), Err(Error::Shape));
    assert_eq!(model.predict(&[0.0, 0.0, 0.0], 0.0), Err(Error::Shape));
    for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            ScalarElman::new(2, parameters(number, 0.5, 0.0), Activation::Tanh),
            Err(Error::NonFinite),
        );
        assert_eq!(model.predict(&[0.0, number], 0.0), Err(Error::NonFinite));
        assert_eq!(model.predict(&[0.0, 0.0], number), Err(Error::NonFinite));
        assert_eq!(
            model.gradients(&[0.0, 0.0], 0.0, number),
            Err(Error::NonFinite)
        );
    }
    let huge = ScalarElman::new(1, parameters(f64::MAX, 0.0, 0.0), Activation::Tanh).unwrap();
    assert_eq!(huge.predict(&[2.0], 0.0), Err(Error::NonFinite));
    let zero = ScalarElman::new(1, parameters(0.0, 0.0, 0.0), Activation::Tanh).unwrap();
    assert_eq!(zero.gradients(&[0.0], 0.0, f64::MAX), Err(Error::NonFinite));
    assert_eq!(zero.gradients(&[f64::MAX], 0.0, 2.0), Err(Error::NonFinite));
}

#[test]
fn failed_update_preserves_last_success_and_allows_exact_retry() {
    let mut model = ScalarElman::new(1, parameters(0.0, 0.0, 0.0), Activation::Linear).unwrap();
    model.train_step(&[0.0], 0.0, 1.0, 0.1).unwrap();
    let committed = model.clone();
    assert_eq!(committed.parameters(), parameters(0.0, 0.0, 0.1));

    let trace = model.gradients(&[1e200], 0.0, 1.0).unwrap();
    assert!(trace.parameter_gradients.input_weight.is_finite());
    // The proposed parameters are finite. Their forward product would
    // overflow on this same input, so the candidate cannot commit.
    assert_eq!(
        model.train_step(&[1e200], 0.0, 1.0, 1.0),
        Err(Error::NonFinite)
    );
    assert_eq!(model, committed);
    for rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(model.train_step(&[0.0], 0.0, 1.0, rate), Err(Error::Rate));
        assert_eq!(model, committed);
    }
    let mut retry_control = committed;
    let trace = model.train_step(&[0.5], 0.1, 0.3, 0.4).unwrap();
    assert_eq!(
        trace,
        retry_control.train_step(&[0.5], 0.1, 0.3, 0.4).unwrap()
    );
    assert_eq!(model, retry_control);
}

#[test]
fn tanh_training_changes_shared_parameters_and_reduces_loss() {
    let sequence = [0.4, -0.6, 0.3, 0.0];
    let initial = parameters(0.2, 0.3, -0.1);
    let mut model = ScalarElman::new(4, initial, Activation::Tanh).unwrap();
    let before = model.gradients(&sequence, 0.1, 0.5).unwrap().loss;
    for _ in 0..64 {
        model.train_step(&sequence, 0.1, 0.5, 0.1).unwrap();
    }
    let after = model.gradients(&sequence, 0.1, 0.5).unwrap().loss;
    assert!(after < before / 100.0);
    let trained = model.parameters();
    assert_ne!(trained.input_weight, initial.input_weight);
    assert_ne!(trained.recurrent_weight, initial.recurrent_weight);
    assert_ne!(trained.bias, initial.bias);
}

#[test]
fn bounded_float_faults_preserve_committed_state() {
    let inputs = [0.25, -0.2, 0.5];
    let mut committed = ScalarElman::new(3, parameters(0.2, 0.4, 0.1), Activation::Tanh).unwrap();
    committed.train_step(&inputs, 0.1, 0.3, 0.125).unwrap();

    let mut seed = 173_u64;
    let mut accepted = 0;
    let mut discarded = 0;
    for index in 0..512 {
        seed = seed
            .wrapping_mul(2_862_933_555_777_941_757)
            .wrapping_add(3_037_000_493);
        let value = match index % 31 {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            _ => f64::from_bits(seed),
        };
        let mut inputs = inputs;
        let mut initial_state = 0.1;
        let mut target = 0.3;
        let mut rate = 0.125;
        match index % 4 {
            0 => inputs[(index / 4) % inputs.len()] = value,
            1 => initial_state = value,
            2 => target = value,
            _ => rate = value,
        }

        let mut candidate = committed.clone();
        let result = candidate.train_step(&inputs, initial_state, target, rate);
        if !rate.is_finite() || rate <= 0.0 {
            assert_eq!(result, Err(Error::Rate));
        } else if !value.is_finite() {
            assert_eq!(result, Err(Error::NonFinite));
        }
        match result {
            Ok(report) => {
                accepted += 1;
                assert_eq!(
                    report,
                    committed.gradients(&inputs, initial_state, target).unwrap()
                );
                assert!(candidate.gradients(&inputs, initial_state, target).is_ok());
            }
            Err(error) => {
                discarded += 1;
                assert!(matches!(error, Error::Rate | Error::NonFinite));
                assert_eq!(candidate, committed);
            }
        }
    }
    assert!(accepted > 0 && discarded > 0);
}
