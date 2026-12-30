use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{Graph, Op, Shape};
use neural_graph_vm::causal_conv1d::{
    build_causal_conv1d_graph, encode_causal_conv1d_inputs, CausalConv1dError,
    CausalConv1dParameters,
};

fn run(graph: &Graph, batch: u32, steps: u32, channels: u32, samples: &[f32]) -> Vec<Vec<f32>> {
    let encoded = encode_causal_conv1d_inputs(batch, steps, channels, samples).unwrap();
    run_graph_on_cpu(graph, &encoded)
        .unwrap()
        .into_iter()
        .map(|bytes| {
            let (words, rest) = bytes.as_chunks::<4>();
            assert!(rest.is_empty());
            words.iter().copied().map(f32::from_le_bytes).collect()
        })
        .collect()
}

fn reference(
    batch: u32,
    steps: u32,
    p: &CausalConv1dParameters<'_>,
    samples: &[f32],
) -> Vec<Vec<f64>> {
    let channels = p.input_channels as usize;
    let outputs = p.output_channels as usize;
    let taps = p.kernel_size as usize;
    let dilation = p.dilation as usize;
    let steps = steps as usize;
    (0..steps)
        .map(|time| {
            (0..batch as usize)
                .flat_map(|row| {
                    (0..outputs).map(move |dest| {
                        let history = &samples[row * steps * channels..][..steps * channels];
                        let mut answer = f64::from(p.biases[dest]);
                        for (lag, tap) in
                            p.weights.chunks_exact(channels * outputs).rev().enumerate()
                        {
                            if let Some(source_time) = time.checked_sub(lag * dilation) {
                                let source = &history[source_time * channels..][..channels];
                                answer += source
                                    .iter()
                                    .zip(tap.chunks_exact(outputs))
                                    .map(|(&x, weights)| f64::from(x) * f64::from(weights[dest]))
                                    .sum::<f64>();
                            }
                        }
                        assert_eq!(p.weights.len() / (channels * outputs), taps);
                        answer
                    })
                })
                .collect()
        })
        .collect()
}

fn one_channel() -> CausalConv1dParameters<'static> {
    CausalConv1dParameters {
        input_channels: 1,
        output_channels: 1,
        kernel_size: 3,
        dilation: 2,
        weights: &[2.0, -1.0, 3.0],
        biases: &[0.5],
    }
}

#[test]
fn hand_computed_left_padding_and_oldest_first_taps() {
    let input = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let p = one_channel();
    let lowered = build_causal_conv1d_graph(1, 6, &p).unwrap();
    assert_eq!(
        lowered.inputs,
        lowered
            .graph
            .inputs
            .iter()
            .map(|tensor| tensor.id)
            .collect::<Vec<_>>()
    );
    assert_eq!(lowered.outputs, lowered.graph.outputs);
    let actual = run(&lowered.graph, 1, 6, 1, &input);
    assert_eq!(
        actual.into_iter().flatten().collect::<Vec<_>>(),
        [3.5, 6.5, 8.5, 10.5, 14.5, 18.5]
    );

    for wrong in [
        CausalConv1dParameters {
            weights: &[3.0, -1.0, 2.0],
            ..p
        },
        CausalConv1dParameters { dilation: 1, ..p },
    ] {
        let graph = build_causal_conv1d_graph(1, 6, &wrong).unwrap().graph;
        let changed = run(&graph, 1, 6, 1, &input);
        assert_ne!(changed[2], [8.5]);
    }
}

#[test]
fn generated_multichannel_cases_match_independent_f64_reference() {
    let mut seed = 7_u32;
    let mut word = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 20) as f32 - 2048.0) / 1367.0
    };
    for case in 0..96_u32 {
        let batch = case % 4 + 1;
        let steps = case * 13 % 17 + 1;
        let channels = case * 5 % 8 + 1;
        let outputs = (case * 3 + 2) % 8 + 1;
        let taps = case * 7 % 8 + 1;
        let weights = (0..taps * channels * outputs)
            .map(|_| word())
            .collect::<Vec<_>>();
        let biases = (0..outputs).map(|_| word()).collect::<Vec<_>>();
        let input = (0..batch * steps * channels)
            .map(|_| word())
            .collect::<Vec<_>>();
        let p = CausalConv1dParameters {
            input_channels: channels,
            output_channels: outputs,
            kernel_size: taps,
            dilation: (case + case / 8) % 8 + 1,
            weights: &weights,
            biases: &biases,
        };
        let lowered = build_causal_conv1d_graph(batch, steps, &p).unwrap();
        for (found, expected) in run(&lowered.graph, batch, steps, channels, &input)
            .iter()
            .flatten()
            .zip(reference(batch, steps, &p, &input).iter().flatten())
        {
            assert!(
                (f64::from(*found) - expected).abs() < 1e-5,
                "case {case}: {found} != {expected}"
            );
        }
    }
}

#[test]
fn input_words_and_single_row_dilation_phase_are_preserved() {
    let p = CausalConv1dParameters {
        input_channels: 2,
        output_channels: 1,
        weights: &[2.0, 0.5, -1.0, 0.5, 3.0, 0.5],
        ..one_channel()
    };
    let mut input = [0.0; 24];
    input[12] = -0.0;
    input[15] = f32::from_bits(1);
    let encoded = encode_causal_conv1d_inputs(2, 6, 2, &input).unwrap();
    assert_eq!(&encoded[0][8..12], &(-0.0_f32).to_le_bytes());
    assert_eq!(&encoded[1][12..16], &f32::from_bits(1).to_le_bytes());
    let lowered = build_causal_conv1d_graph(2, 6, &p).unwrap();
    let before = run(&lowered.graph, 2, 6, 2, &input);
    input[2] = 2.0;
    let after = run(&lowered.graph, 2, 6, 2, &input);
    for t in 0..6 {
        assert_eq!(before[t][1].to_bits(), after[t][1].to_bits());
        assert_eq!(
            after[t][0] - before[t][0],
            [0.0, 6.0, 0.0, -2.0, 0.0, 4.0][t]
        );
    }
}

#[test]
fn validation_returns_typed_errors_even_for_unreachable_taps() {
    let p = one_channel();
    for (b, t, q) in [
        (0, 1, p),
        (257, 1, p),
        (1, 0, p),
        (1, 33, p),
        (u32::MAX, u32::MAX, p),
        (
            1,
            1,
            CausalConv1dParameters {
                input_channels: 0,
                ..p
            },
        ),
        (
            1,
            1,
            CausalConv1dParameters {
                output_channels: 9,
                ..p
            },
        ),
        (
            1,
            1,
            CausalConv1dParameters {
                kernel_size: 0,
                ..p
            },
        ),
        (
            1,
            1,
            CausalConv1dParameters {
                dilation: u32::MAX,
                ..p
            },
        ),
    ] {
        assert_eq!(
            build_causal_conv1d_graph(b, t, &q),
            Err(CausalConv1dError::InvalidShape)
        );
    }
    for q in [
        CausalConv1dParameters { weights: &[], ..p },
        CausalConv1dParameters {
            biases: &[0.0, 0.0],
            ..p
        },
    ] {
        assert_eq!(
            build_causal_conv1d_graph(1, 1, &q),
            Err(CausalConv1dError::ParameterLength)
        );
    }
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 32.01, -32.01] {
        let invalid_weights = [invalid, -1.0, 3.0];
        let invalid_bias = [invalid];
        for q in [
            CausalConv1dParameters {
                weights: &invalid_weights,
                ..p
            },
            CausalConv1dParameters {
                biases: &invalid_bias,
                ..p
            },
        ] {
            assert_eq!(
                build_causal_conv1d_graph(1, 1, &q),
                Err(CausalConv1dError::ParameterValue)
            );
        }
        assert_eq!(
            encode_causal_conv1d_inputs(1, 1, 1, &[invalid]),
            Err(CausalConv1dError::InputValue)
        );
    }
    assert_eq!(
        encode_causal_conv1d_inputs(1, 2, 1, &[0.0]),
        Err(CausalConv1dError::InputLength)
    );
    assert_eq!(
        encode_causal_conv1d_inputs(1, 1, 1, &[0.0, 0.0]),
        Err(CausalConv1dError::InputLength)
    );
    assert_eq!(
        encode_causal_conv1d_inputs(u32::MAX, u32::MAX, u32::MAX, &[]),
        Err(CausalConv1dError::InvalidShape)
    );
}

#[test]
fn resource_ledger_counts_only_reachable_taps_and_both_constant_descriptors() {
    let p = CausalConv1dParameters {
        input_channels: 8,
        output_channels: 8,
        kernel_size: 8,
        dilation: 1,
        weights: &[32.0; 512],
        biases: &[-32.0; 8],
    };
    let lowered = build_causal_conv1d_graph(256, 32, &p).unwrap();
    assert_eq!(lowered.graph.ops.len(), 465);
    assert_eq!(lowered.graph.constants.len(), 9);
    assert_eq!(
        lowered
            .graph
            .ops
            .iter()
            .filter(|op| matches!(op, Op::MatMul { .. }))
            .count(),
        228
    );
    assert_eq!(
        lowered
            .graph
            .tensors
            .iter()
            .map(|t| t.shape.byte_size(t.dtype).unwrap())
            .sum::<u64>(),
        4_018_176
    );
    for (time, id) in lowered.outputs.iter().enumerate() {
        assert_eq!(lowered.inputs[time].0, time as u32);
        assert_eq!(
            lowered.graph.tensor(*id).unwrap().shape,
            Shape::from(&[256, 8])
        );
    }
    let sparse =
        build_causal_conv1d_graph(1, 1, &CausalConv1dParameters { dilation: 8, ..p }).unwrap();
    assert_eq!(sparse.graph.constants.len(), 2);
    assert_eq!(sparse.graph.ops.len(), 4);
    assert_eq!(
        run(&sparse.graph, 1, 1, 8, &[32.0; 8]),
        vec![vec![8160.0; 8]]
    );
}
