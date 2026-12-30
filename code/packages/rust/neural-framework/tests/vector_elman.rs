use neural_framework::vector_elman::{VectorElman, VectorElmanParameters};
use neural_framework::Error;

fn zeros(width: usize) -> VectorElmanParameters {
    VectorElmanParameters {
        input_weights: vec![0.0; width],
        recurrent_weights: vec![vec![0.0; width]; width],
        biases: vec![0.0; width],
    }
}

fn elements(params: &VectorElmanParameters) -> Vec<f64> {
    params
        .input_weights
        .iter()
        .chain(params.recurrent_weights.iter().flatten())
        .chain(&params.biases)
        .copied()
        .collect()
}

fn bits(model: &VectorElman) -> Vec<u64> {
    elements(&model.parameters())
        .into_iter()
        .map(f64::to_bits)
        .collect()
}

fn reference(parameters: &VectorElmanParameters, samples: &[f64], initial: &[f64]) -> Vec<f64> {
    let mut state = initial.to_vec();
    for &sample in samples {
        state = parameters
            .input_weights
            .iter()
            .zip(&parameters.biases)
            .enumerate()
            .map(|(destination, (&weight, &bias))| {
                let feedback: f64 = parameters
                    .recurrent_weights
                    .iter()
                    .zip(&state)
                    .map(|(row, &value)| value * row[destination])
                    .sum();
                (sample * weight + feedback + bias).tanh()
            })
            .collect();
    }
    state
}

fn unpack(values: &[f64], width: usize) -> VectorElmanParameters {
    let (input, tail) = values.split_at(width);
    let (recurrent, bias) = tail.split_at(width * width);
    VectorElmanParameters {
        input_weights: input.to_vec(),
        recurrent_weights: recurrent.chunks_exact(width).map(<[f64]>::to_vec).collect(),
        biases: bias.to_vec(),
    }
}

fn scalar_loss(point: &[f64], width: usize, target: &[f64]) -> f64 {
    let (parameters, tail) = point.split_at(width * width + 2 * width);
    let (initial, samples) = tail.split_at(width);
    let result = reference(&unpack(parameters, width), samples, initial);
    0.5 * result
        .iter()
        .zip(target)
        .map(|(&a, &b)| (a - b).powi(2))
        .sum::<f64>()
}

#[test]
fn exact_two_state_orientation_and_detached_report() {
    let config = VectorElmanParameters {
        input_weights: vec![0.5, -0.25],
        recurrent_weights: vec![vec![0.25, 0.125], vec![-0.125, 0.0625]],
        biases: vec![-0.5, 0.0],
    };
    let mut model = VectorElman::new(1, config.clone()).unwrap();
    let trace = model.gradients(&[1.0], &[1.0, 2.0], &[0.5, -0.25]).unwrap();
    assert_eq!(trace.prediction, [0.0, 0.0]);
    assert_eq!(trace.loss, 0.15625);
    assert_eq!(
        trace.parameter_gradients,
        VectorElmanParameters {
            input_weights: vec![-0.5, 0.25],
            recurrent_weights: vec![vec![-0.5, 0.25], vec![-1.0, 0.5]],
            biases: vec![-0.5, 0.25],
        }
    );
    assert_eq!(trace.input_gradients, [-0.3125]);
    assert_eq!(trace.initial_state_gradient, [-0.09375, 0.078125]);

    let mut detached = trace.clone();
    detached.prediction[0] = 100.0;
    detached.parameter_gradients.recurrent_weights[0][1] = 200.0;
    let mut snapshot = model.parameters();
    snapshot.biases[0] = 300.0;
    assert_eq!(model.parameters(), config);
    assert_eq!(
        model
            .train_step(&[1.0], &[1.0, 2.0], &[0.5, -0.25], 0.125)
            .unwrap(),
        trace
    );
    let expected: Vec<_> = elements(&config)
        .iter()
        .zip(elements(&trace.parameter_gradients))
        .map(|(&parameter, gradient)| parameter - 0.125 * gradient)
        .collect();
    assert_eq!(elements(&model.parameters()), expected);
}

#[test]
fn generated_full_trajectories_match_all_numerical_derivatives() {
    let mut seed = 61_u64;
    let mut value = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        f64::from((seed >> 32) as u32) / f64::from(u32::MAX) - 0.5
    };
    for case in 0..32 {
        let width = 1 + case % 4;
        let steps = 1 + case % 5;
        let parameter_count = width * width + 2 * width;
        let point: Vec<_> = (0..parameter_count + width + steps)
            .map(|_| value())
            .collect();
        let config = unpack(&point[..parameter_count], width);
        let initial = &point[parameter_count..parameter_count + width];
        let sequence = &point[parameter_count + width..];
        let targets: Vec<_> = (0..width).map(|_| value()).collect();
        let model = VectorElman::new(steps, config.clone()).unwrap();
        let gradient = model.gradients(sequence, initial, &targets).unwrap();
        assert_eq!(
            model.predict(sequence, initial).unwrap(),
            gradient.prediction
        );
        for (actual, expected) in gradient
            .prediction
            .iter()
            .zip(reference(&config, sequence, initial))
        {
            assert!((actual - expected).abs() <= 1e-12);
        }
        assert!((gradient.loss - scalar_loss(&point, width, &targets)).abs() <= 1e-12);
        let analytical: Vec<_> = elements(&gradient.parameter_gradients)
            .into_iter()
            .chain(gradient.initial_state_gradient)
            .chain(gradient.input_gradients)
            .collect();
        assert_eq!(analytical.len(), point.len());
        let epsilon = 1e-6;
        for (index, gradient) in analytical.into_iter().enumerate() {
            let mut left = point.clone();
            let mut right = point.clone();
            left[index] -= epsilon;
            right[index] += epsilon;
            let expected = (scalar_loss(&right, width, &targets)
                - scalar_loss(&left, width, &targets))
                / (2.0 * epsilon);
            assert!(
                (gradient - expected).abs() < 2e-9,
                "case {case} component {index}: {gradient} vs {expected}"
            );
        }
    }
}

#[test]
fn an_early_sample_changes_the_final_state_through_shared_recurrence() {
    let parameters = VectorElmanParameters {
        input_weights: vec![0.5, -0.25],
        recurrent_weights: vec![vec![0.4, 0.5], vec![0.25, -0.5]],
        biases: vec![0.0; 2],
    };
    let modeled = VectorElman::new(3, parameters.clone()).unwrap();
    let without_memory = VectorElman::new(
        3,
        VectorElmanParameters {
            recurrent_weights: vec![vec![0.0; 2]; 2],
            ..parameters
        },
    )
    .unwrap();
    let initial = [0.0, 0.0];
    let original = [0.5, 0.0, 0.0];
    let altered = [-0.5, 0.0, 0.0];
    assert_ne!(
        modeled.predict(&original, &initial).unwrap(),
        modeled.predict(&altered, &initial).unwrap()
    );
    assert_eq!(
        without_memory.predict(&original, &initial),
        without_memory.predict(&altered, &initial)
    );
}

#[test]
fn validates_shape_caps_before_reading_numbers() {
    for steps in [0, 65, usize::MAX] {
        assert_eq!(VectorElman::new(steps, zeros(2)), Err(Error::Shape));
    }
    for width in [0, 17] {
        assert_eq!(VectorElman::new(1, zeros(width)), Err(Error::Shape));
    }
    let mut ragged = zeros(2);
    ragged.recurrent_weights[1].extend([f64::NAN]);
    assert_eq!(VectorElman::new(1, ragged), Err(Error::Shape));
    let mut nonfinite = zeros(2);
    nonfinite.recurrent_weights[0][1] = f64::INFINITY;
    assert_eq!(VectorElman::new(1, nonfinite), Err(Error::NonFinite));

    let model = VectorElman::new(64, zeros(16)).unwrap();
    let values = [0.0; 64];
    let initial = [0.0; 16];
    let trace = model.gradients(&values, &initial, &initial).unwrap();
    assert_eq!(trace.input_gradients, values);
    assert_eq!(trace.initial_state_gradient, initial);
    assert_eq!(model.predict(&[f64::NAN], &initial), Err(Error::Shape));
    assert_eq!(
        model.gradients(&values, &[f64::NAN], &initial),
        Err(Error::Shape)
    );
    assert_eq!(
        model.gradients(&values, &initial, &[f64::NAN]),
        Err(Error::Shape)
    );
}

#[test]
fn failure_after_a_success_preserves_all_committed_parameter_bits() {
    let mut model = VectorElman::new(1, zeros(2)).unwrap();
    assert_eq!(
        model
            .train_step(&[0.0], &[0.0, 0.0], &[1.0, 0.0], 0.1)
            .unwrap()
            .loss,
        0.5
    );
    let committed = bits(&model);
    assert_eq!(model.parameters().biases, [0.1, 0.0]);
    assert!(model.gradients(&[1e200], &[0.0, 0.0], &[1.0, 0.0]).is_ok());
    assert_eq!(
        model.train_step(&[1e200], &[0.0, 0.0], &[1.0, 0.0], 1.0),
        Err(Error::NonFinite)
    );
    assert_eq!(bits(&model), committed);
    let mut control = model.clone();
    assert_eq!(
        model.train_step(&[0.4], &[0.2, 0.1], &[0.3, -0.1], 0.08),
        control.train_step(&[0.4], &[0.2, 0.1], &[0.3, -0.1], 0.08)
    );
    assert_eq!(bits(&model), bits(&control));
}

#[test]
fn finite_candidate_prediction_and_loss_do_not_hide_late_reverse_overflow() {
    let mut parameters = zeros(2);
    parameters.recurrent_weights[0][1] = 1e145;
    parameters.recurrent_weights[1][1] = 1e145;
    let mut model = VectorElman::new(3, parameters.clone()).unwrap();
    let committed = bits(&model);
    let sequence = [0.0; 3];
    let initial = [0.0; 2];
    let target = [1.0, 0.0];
    let trace = model.gradients(&sequence, &initial, &target).unwrap();
    assert_eq!(trace.parameter_gradients.biases, [-1.0, 0.0]);

    // The only proposed change is this bias. Its tiny signal stays
    // finite through the forward pass, but the recurrent multiplier
    // amplifies the reverse carry repeatedly.
    parameters.biases[0] = 1e-300;
    let candidate = VectorElman::new(3, parameters).unwrap();
    let predicted = candidate.predict(&sequence, &initial).unwrap();
    assert!(predicted[1] > 0.0 && predicted[1] < 1e-8);
    let candidate_loss: f64 = 0.5 * ((predicted[0] - 1.0).powi(2) + predicted[1].powi(2));
    assert!(candidate_loss.is_finite());
    assert_eq!(
        candidate.gradients(&sequence, &initial, &target),
        Err(Error::NonFinite)
    );
    assert_eq!(
        model.train_step(&sequence, &initial, &target, 1e-300),
        Err(Error::NonFinite)
    );
    assert_eq!(bits(&model), committed);
}

#[test]
fn bounded_f64_faults_do_not_publish_partial_updates() {
    let mut committed = VectorElman::new(3, zeros(2)).unwrap();
    committed
        .train_step(&[0.5, 0.25, -0.5], &[0.0, 0.0], &[0.4, -0.2], 0.1)
        .unwrap();
    let expected = bits(&committed);
    let mut seed = 13_u64;
    let mut accepted = 0;
    let mut discarded = 0;
    for case in 0..384 {
        seed = seed
            .wrapping_mul(2_862_933_555_777_941_757)
            .wrapping_add(3_037_000_493);
        let number = match case % 19 {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            _ => f64::from_bits(seed),
        };
        let mut inputs = [0.5, 0.25, -0.5];
        let mut initial = [0.0, 0.0];
        let mut targets = [0.4, -0.2];
        let mut rate = 0.1;
        match case % 4 {
            0 => inputs[1] = number,
            1 => initial[1] = number,
            2 => targets[1] = number,
            _ => rate = number,
        }
        let mut candidate = committed.clone();
        let result = candidate.train_step(&inputs, &initial, &targets, rate);
        if !rate.is_finite() || rate <= 0.0 {
            assert_eq!(result, Err(Error::Rate));
        } else if !number.is_finite() {
            assert_eq!(result, Err(Error::NonFinite));
        }
        match result {
            Ok(report) => {
                accepted += 1;
                assert_eq!(
                    report,
                    committed.gradients(&inputs, &initial, &targets).unwrap()
                );
                assert!(candidate.gradients(&inputs, &initial, &targets).is_ok());
            }
            Err(error) => {
                discarded += 1;
                assert!(matches!(error, Error::Rate | Error::NonFinite));
                assert_eq!(bits(&candidate), expected);
            }
        }
    }
    assert!(accepted > 0 && discarded > 0);
}

#[test]
fn trains_all_shared_parameters_on_a_bounded_teacher_task() {
    let teacher = VectorElmanParameters {
        input_weights: vec![0.8, -0.55],
        recurrent_weights: vec![vec![0.36, -0.23], vec![0.15, 0.4]],
        biases: vec![0.08, -0.12],
    };
    let examples = |mut seed: u32, rows: usize| {
        (0..rows)
            .map(|_| {
                let samples = std::array::from_fn::<_, 4, _>(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    f64::from(seed >> 12) / 524_288.0 - 1.0
                });
                let target = reference(&teacher, &samples, &[0.0, 0.0]);
                (samples, target)
            })
            .collect::<Vec<_>>()
    };
    let training = examples(81, 64);
    let holdout = examples(369, 24);
    let initial = VectorElmanParameters {
        input_weights: vec![0.45, -0.25],
        recurrent_weights: vec![vec![0.11, -0.05], vec![-0.07, 0.19]],
        biases: vec![0.04, -0.02],
    };
    let mut model = VectorElman::new(4, initial.clone()).unwrap();
    let evaluate = |model: &VectorElman| {
        holdout
            .iter()
            .map(|(sample, target)| {
                let output = model.predict(sample, &[0.0; 2]).unwrap();
                output
                    .iter()
                    .zip(target)
                    .map(|(&a, &b)| (a - b).powi(2))
                    .sum::<f64>()
            })
            .sum::<f64>()
            / (2 * holdout.len()) as f64
    };
    let before = evaluate(&model);
    for _ in 0..30 {
        for (inputs, target) in &training {
            model.train_step(inputs, &[0.0; 2], target, 0.08).unwrap();
        }
    }
    let after = evaluate(&model);
    assert!(after < before / 50.0, "held-out MSE {before} -> {after}");
    assert!(elements(&initial)
        .iter()
        .zip(elements(&model.parameters()))
        .all(|(&a, b)| a != b));
}
