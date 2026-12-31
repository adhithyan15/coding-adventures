use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Op, Shape, Tensor, TensorId};
use neural_graph_vm::tiny_decoder::{
    build_tiny_decoder_batch_graph, build_tiny_decoder_graph, encode_tiny_decoder_batch_input,
    encode_tiny_decoder_input, TinyDecoderBatchInputError, TinyDecoderBatchSize, TinyDecoderError,
    TinyDecoderParameters,
};

fn execute(graph: &Graph, samples: &[f32; 12]) -> [f32; 9] {
    let inputs = [encode_tiny_decoder_input(samples).unwrap().to_vec()];
    let [output]: [Vec<u8>; 1] = run_graph_on_cpu(graph, &inputs)
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(output.len(), 36);
    std::array::from_fn(|index| {
        f32::from_le_bytes(output[4 * index..4 * index + 4].try_into().unwrap())
    })
}

fn project<const IN: usize, const OUT: usize>(
    row: &[f64; IN],
    weights: &[f32],
    bias: Option<&[f32]>,
) -> [f64; OUT] {
    std::array::from_fn(|column| {
        row.iter()
            .enumerate()
            .map(|(i, value)| value * f64::from(weights[i * OUT + column]))
            .sum::<f64>()
            + bias.map_or(0.0, |values| f64::from(values[column]))
    })
}

fn normalize(row: [f64; 4], scale: &[f32], offset: &[f32]) -> [f64; 4] {
    let mean = row.iter().sum::<f64>() / 4.0;
    let variance = row.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 4.0;
    let denominator = (variance + 0.125).sqrt();
    std::array::from_fn(|i| {
        (row[i] - mean) / denominator * f64::from(scale[i]) + f64::from(offset[i])
    })
}

fn reference(samples: &[f32; 12], parameters: &[f32; 121]) -> [f64; 9] {
    let tokens: [[f64; 4]; 3] =
        std::array::from_fn(|row| std::array::from_fn(|j| f64::from(samples[row * 4 + j])));
    let mut outputs = [0.0; 9];
    for (row, token) in tokens.iter().enumerate() {
        let query: [f64; 2] = project(token, &parameters[..8], None);
        // The reference enumerates real prefix keys. It never constructs the
        // production padding, mask, or per-query value tensor.
        let scores: Vec<_> = tokens[..=row]
            .iter()
            .map(|token| {
                let key: [f64; 2] = project(token, &parameters[8..16], None);
                (query[0] * key[0] + query[1] * key[1]) / 2.0_f64.sqrt()
            })
            .collect();
        let maximum = scores.iter().copied().reduce(f64::max).unwrap();
        let weights: Vec<_> = scores.iter().map(|score| (score - maximum).exp()).collect();
        let sum = weights.iter().sum::<f64>();
        let mut residual = *token;
        for (token, weight) in tokens[..=row].iter().zip(weights) {
            let value: [f64; 4] = project(token, &parameters[16..32], None);
            for (feature, value) in value.into_iter().enumerate() {
                residual[feature] += value * (weight / sum);
            }
        }
        let first = normalize(residual, &parameters[32..36], &parameters[36..40]);
        let hidden: [f64; 6] = project(&first, &parameters[40..64], Some(&parameters[64..70]));
        let projected: [f64; 4] = project(
            &hidden.map(|value| value.max(0.0)),
            &parameters[70..94],
            Some(&parameters[94..98]),
        );
        let residual = std::array::from_fn(|i| first[i] + projected[i]);
        let second = normalize(residual, &parameters[98..102], &parameters[102..106]);
        let logits: [f64; 3] = project(&second, &parameters[106..118], Some(&parameters[118..121]));
        outputs[row * 3..row * 3 + 3].copy_from_slice(&logits);
    }
    outputs
}

fn assert_close(actual: [f32; 9], expected: [f64; 9]) {
    for (i, (a, b)) in actual.into_iter().zip(expected).enumerate() {
        assert!((f64::from(a) - b).abs() < 3e-5, "logit {i}: {a} vs {b}");
    }
}

fn identity_parameters() -> [f32; 121] {
    let mut flat = [0.0; 121];
    for i in 0..4 {
        flat[16 + i * 5] = 1.0;
        flat[32 + i] = 1.0;
        flat[98 + i] = 1.0;
    }
    for i in 0..3 {
        flat[106 + i * 4] = 1.0;
    }
    flat
}

#[test]
fn bound_graph_matches_hand_expanded_causal_attention_and_postnorm() {
    let flat = identity_parameters();
    let mut parameters = TinyDecoderParameters::from_flat(flat);
    let lowered = build_tiny_decoder_graph(&parameters).unwrap();
    parameters.value_weights.fill(0.0);

    assert_eq!(lowered.input, TensorId(0));
    assert_eq!(lowered.graph.inputs.len(), 1);
    assert_eq!(lowered.graph.inputs[0].dtype, DType::F32);
    assert_eq!(lowered.graph.inputs[0].shape, Shape::from(&[3, 4]));
    assert_eq!(lowered.graph.outputs, [lowered.logits]);
    let logits = lowered.graph.tensor(lowered.logits).unwrap();
    assert_eq!(logits.dtype, DType::F32);
    assert_eq!(logits.shape, Shape::from(&[3, 3]));
    assert_eq!(lowered.graph.ops.len(), 90);
    let sizes: Vec<_> = lowered
        .graph
        .tensors
        .iter()
        .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
        .collect();
    assert!(sizes.iter().all(|&size| size <= 36 * 4));
    assert!(sizes.iter().sum::<u64>() <= 25 * 1024);

    let input = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let actual = execute(&lowered.graph, &input);
    let (a, b, c) = (55.0_f64.sqrt(), 7.0_f64.sqrt(), 3.0 * 19.0_f64.sqrt());
    assert_close(
        actual,
        [
            12.0 / a,
            -4.0 / a,
            -4.0 / a,
            0.0,
            4.0 / b,
            -2.0 / b,
            -4.0 / c,
            -4.0 / c,
            20.0 / c,
        ],
    );
    assert_close(actual, reference(&input, &flat));
}

#[test]
fn generated_weights_match_reference_and_suffix_isolation() {
    let mut seed = 647_u32;
    let mut value = |magnitude| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as f32 / 32_768.0 * magnitude - magnitude
    };
    for case in 0..128 {
        let scale = if case % 11 == 0 { 4.0 } else { 0.8 };
        let flat = std::array::from_fn(|_| value(scale));
        let input = std::array::from_fn(|_| value(2.0));
        let lowered = build_tiny_decoder_graph(&TinyDecoderParameters::from_flat(flat)).unwrap();
        let normal = execute(&lowered.graph, &input);
        assert_close(normal, reference(&input, &flat));

        let fixed_rows = case % 2 + 1;
        let mut alternate = input;
        for (index, sample) in alternate[4 * fixed_rows..].iter_mut().enumerate() {
            let tiny = if case % 4 < 2 {
                -0.0
            } else {
                -f32::from_bits(1)
            };
            *sample = [-2.0, 2.0, tiny, -tiny][index % 4];
        }
        let changed = execute(&lowered.graph, &alternate);
        assert_close(changed, reference(&alternate, &flat));
        assert_eq!(
            &normal.map(f32::to_bits)[..3 * fixed_rows],
            &changed.map(f32::to_bits)[..3 * fixed_rows],
            "case {case}",
        );
    }
}

#[test]
fn extreme_future_scores_cannot_win_the_maximum() {
    let mut flat = identity_parameters();
    flat[..8].fill(4.0);
    flat[8..16].fill(-4.0);
    let lowered = build_tiny_decoder_graph(&TinyDecoderParameters::from_flat(flat)).unwrap();
    let input = [
        2.0, 1.5, 1.75, 2.0, 1.0, 2.0, 1.0, 1.5, -2.0, -2.0, -2.0, -2.0,
    ];
    let baseline = execute(&lowered.graph, &input);
    assert_close(baseline, reference(&input, &flat));

    let mut changed = input;
    changed[8..].copy_from_slice(&[2.0, 2.0, 2.0, 1.5]);
    let after = execute(&lowered.graph, &changed);
    assert_close(after, reference(&changed, &flat));
    assert_eq!(
        &baseline.map(f32::to_bits)[..6],
        &after.map(f32::to_bits)[..6]
    );
    assert_ne!(baseline[6..], after[6..]);
}

#[test]
fn rejects_nonfinite_and_excessive_inputs_and_each_coefficient() {
    let bounds = [
        2.0, -2.0, 0.0, -0.0, 0.125, -0.125, 1.0, -1.0, 0.25, -0.25, 0.5, -0.5,
    ];
    let bytes = encode_tiny_decoder_input(&bounds).unwrap();
    assert_eq!(&bytes[12..16], &(-0.0_f32).to_le_bytes());
    let mut seed = 353_u32;
    for index in 0..484 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match index / 121 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -f32::from_bits(4.0_f32.to_bits() + 1),
            _ => f32::from_bits(seed),
        };
        let mut flat = [0.0; 121];
        flat[index % 121] = value;
        match build_tiny_decoder_graph(&TinyDecoderParameters::from_flat(flat)) {
            Ok(_) => assert!(value.abs() <= 4.0),
            Err(error) => {
                assert!(matches!(error, TinyDecoderError::ParameterOutOfRange));
                assert!(error.to_string().contains("parameters"));
                assert!(!value.is_finite() || value.abs() > 4.0);
            }
        }
        let mut input = bounds;
        input[index % 12] = value;
        match encode_tiny_decoder_input(&input) {
            Ok(_) => assert!(value.abs() <= 2.0),
            Err(error) => {
                assert!(matches!(error, TinyDecoderError::InputOutOfRange));
                assert!(error.to_string().contains("input"));
                assert!(!value.is_finite() || value.abs() > 2.0);
            }
        }
    }
    let zero = build_tiny_decoder_graph(&TinyDecoderParameters::from_flat([0.0; 121])).unwrap();
    assert!(run_graph_on_cpu(&zero.graph, &[vec![0; 44]]).is_err());
    assert!(run_graph_on_cpu(&zero.graph, &[]).is_err());
    assert_eq!(execute(&zero.graph, &bounds), [0.0; 9]);
}

fn batch_weights(seed: usize) -> [f32; 121] {
    std::array::from_fn(|index| {
        let value = ((index * 37 + seed * 11) % 97) as f32;
        (value - 48.0) / 32.0
    })
}

fn batch_examples(size: TinyDecoderBatchSize, seed: usize) -> Vec<[f32; 12]> {
    (0..size.examples())
        .map(|example| {
            std::array::from_fn(|index| {
                let value = (seed * 19 + index * 13 + example * 7) % 65;
                if value % 11 == 0 {
                    -0.0
                } else {
                    (value as f32 - 32.0) / 16.0
                }
            })
        })
        .collect()
}

fn execute_batch(
    graph: &Graph,
    size: TinyDecoderBatchSize,
    features: &[[f32; 12]],
) -> Vec<[f32; 9]> {
    let payload = encode_tiny_decoder_batch_input(size, features).unwrap();
    let [output]: [Vec<u8>; 1] = run_graph_on_cpu(graph, &[payload])
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(output.len(), 36 * size.examples());
    output
        .as_chunks::<36>()
        .0
        .iter()
        .map(|row| std::array::from_fn(|index| f32::from_le_bytes(row.as_chunks::<4>().0[index])))
        .collect()
}

#[test]
fn bounded_batch_matches_single_and_independent_f64_on_asymmetric_models() {
    for size in [TinyDecoderBatchSize::Four, TinyDecoderBatchSize::Sixteen] {
        let n = size.examples() as u32;
        for seed in 0..12 {
            let flat = batch_weights(seed);
            let parameters = TinyDecoderParameters::from_flat(flat);
            let batch = build_tiny_decoder_batch_graph(&parameters, size).unwrap();
            let single = build_tiny_decoder_graph(&parameters).unwrap();
            assert_eq!(batch.input, batch.graph.inputs[0].id);
            assert_eq!(batch.graph.inputs[0].shape, Shape::from(&[n, 3, 4]));
            assert_eq!(batch.graph.outputs, [batch.logits]);
            assert_eq!(
                batch.graph.tensor(batch.logits).unwrap().shape,
                Shape::from(&[n, 3, 3])
            );
            assert!(batch.graph.ops.len() <= 100);
            assert!(batch.graph.tensors.iter().all(|t| t.shape.rank() <= 4));
            let tensors: Vec<_> = batch
                .graph
                .tensors
                .iter()
                .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
                .collect();
            let literals = batch
                .graph
                .constants
                .iter()
                .map(|c| c.bytes.len() as u64)
                .sum::<u64>();
            assert!(tensors.iter().all(|&bytes| bytes <= 576 * 4));
            assert!(tensors.iter().sum::<u64>() + literals <= 96 * 1024);
            let features = batch_examples(size, seed);
            let output = execute_batch(&batch.graph, size, &features);
            for (row, logits) in features.iter().zip(output) {
                assert_close(logits, reference(row, &flat));
                assert_eq!(
                    logits.map(f32::to_bits),
                    execute(&single.graph, row).map(f32::to_bits)
                );
            }
        }
    }
}

#[test]
fn invalid_batch_shape_and_late_nonfinite_word_fail_before_execution_signal() {
    use std::cell::Cell;
    for size in [TinyDecoderBatchSize::Four, TinyDecoderBatchSize::Sixteen] {
        let mut features = batch_examples(size, 0);
        let submits = Cell::new(0);
        let submit = |batch: &[[f32; 12]]| {
            let encoded = encode_tiny_decoder_batch_input(size, batch)?;
            submits.set(submits.get() + 1);
            Ok::<_, TinyDecoderBatchInputError>(encoded)
        };
        assert!(matches!(
            submit(&features[..size.examples() - 1]),
            Err(TinyDecoderBatchInputError::WrongExampleCount { expected, actual })
                if expected == size.examples() && actual + 1 == expected
        ));
        let last = features.last_mut().unwrap();
        last[11] = -0.0;
        for invalid in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            2.000_000_2,
            -2.000_000_2,
        ] {
            features.last_mut().unwrap()[11] = invalid;
            assert!(matches!(
                submit(&features),
                Err(TinyDecoderBatchInputError::FeatureOutOfRange { example })
                    if example == size.examples() - 1
            ));
        }
        assert_eq!(submits.get(), 0);
        features.last_mut().unwrap()[11] = -0.0;
        let admitted = submit(&features).unwrap();
        assert_eq!(submits.get(), 1);
        assert_eq!(admitted.len(), size.examples() * 48);
        assert_eq!(admitted[admitted.len() - 4..], (-0.0f32).to_le_bytes());
        let mut malformed = TinyDecoderParameters::from_flat(batch_weights(0));
        malformed.readout_bias[2] = f32::NAN;
        assert!(matches!(
            build_tiny_decoder_batch_graph(&malformed, size),
            Err(TinyDecoderError::ParameterOutOfRange)
        ));
    }
}

fn mix_key_rows(graph: &Graph, count: u32) -> Graph {
    let mut mutant = graph.clone();
    let key_shape = Shape::from(&[count, 1, 3, 2]);
    let position = mutant
        .ops
        .iter()
        .position(|op| matches!(op, Op::Reshape { new_shape, .. } if *new_shape == key_shape))
        .unwrap();
    let Op::Reshape { input, .. } = &mut mutant.ops[position] else {
        unreachable!()
    };
    let before = Tensor::new(
        TensorId(mutant.tensors.len() as u32),
        DType::F32,
        Shape::from(&[count, 3, 2]),
    );
    let crossed = Tensor::new(
        TensorId(before.id.0 + 1),
        DType::F32,
        Shape::from(&[3, count, 2]),
    );
    let original = *input;
    *input = crossed.id;
    mutant.ops.splice(
        position..position,
        [
            Op::Reshape {
                input: original,
                new_shape: before.shape.clone(),
                output: before.id,
            },
            Op::Transpose {
                input: before.id,
                perm: vec![1, 0, 2],
                output: crossed.id,
            },
        ],
    );
    mutant.tensors.extend([before, crossed]);
    mutant.validate().unwrap();
    mutant
}

#[test]
fn altering_any_example_preserves_other_rows_and_its_prefix_but_mixed_keys_fail() {
    for size in [TinyDecoderBatchSize::Four, TinyDecoderBatchSize::Sixteen] {
        let parameters = TinyDecoderParameters::from_flat(batch_weights(3));
        let batch = build_tiny_decoder_batch_graph(&parameters, size).unwrap();
        let mixed = mix_key_rows(&batch.graph, size.examples() as u32);
        let features = batch_examples(size, 3);
        let original = execute_batch(&batch.graph, size, &features);
        let mixed_original = execute_batch(&mixed, size, &features);
        let mut contaminated = false;
        for edited in 0..size.examples() {
            let mut changed = features.clone();
            changed[edited][8..].copy_from_slice(&[-2.0, 2.0, -2.0, 2.0]);
            let output = execute_batch(&batch.graph, size, &changed);
            for (lane, (previous, next)) in original.iter().zip(&output).enumerate() {
                if lane == edited {
                    assert_eq!(previous.map(f32::to_bits)[..6], next.map(f32::to_bits)[..6]);
                    assert_ne!(previous.map(f32::to_bits)[6..], next.map(f32::to_bits)[6..]);
                } else {
                    assert_eq!(previous.map(f32::to_bits), next.map(f32::to_bits));
                }
            }
            if !contaminated {
                let mixed_output = execute_batch(&mixed, size, &changed);
                contaminated = mixed_original.iter().zip(mixed_output).enumerate().any(
                    |(sample, (previous, next))| {
                        sample != edited && previous.map(f32::to_bits) != next.map(f32::to_bits)
                    },
                );
            }
        }
        assert!(contaminated);
    }
}
