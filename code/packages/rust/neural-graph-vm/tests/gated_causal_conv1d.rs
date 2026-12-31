use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Op, Shape};
use neural_graph_vm::causal_conv1d::{
    build_gated_causal_conv1d_graph, encode_causal_conv1d_inputs, CausalConv1dError,
    GatedCausalConv1dParameters,
};

fn decode(bytes: &[u8]) -> Vec<f32> {
    let (words, remainder) = bytes.as_chunks::<4>();
    assert!(remainder.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

fn compare(actual: f32, expected: f64) {
    assert!(
        actual.is_finite()
            && (f64::from(actual) - expected).abs() <= 3e-6 * expected.abs().max(1.0),
        "{actual} differs from {expected}"
    );
}

fn simple() -> GatedCausalConv1dParameters<'static> {
    GatedCausalConv1dParameters {
        input_channels: 1,
        output_channels: 1,
        kernel_size: 3,
        dilation: 2,
        value_weights: &[0.8, -0.3, 0.6],
        value_biases: &[-0.2],
        gate_weights: &[-0.2, 0.7, 0.9],
        gate_biases: &[0.25],
        readout_gains: &[-1.25],
        readout_biases: &[0.125],
    }
}

/// Independent example-major F64 loops, latest-to-oldest dot products and
/// a piecewise scalar sigmoid. Neither routing nor arithmetic copies IR.
fn oracle(
    p: &GatedCausalConv1dParameters<'_>,
    samples: &[f32],
    dims: (usize, usize),
    time: usize,
    batch: usize,
    channel: usize,
) -> (f64, f64) {
    let (steps, source_width) = dims;
    let dest_width = p.output_channels as usize;
    let taps = p.kernel_size as usize;
    let mut value = f64::from(p.value_biases[channel]);
    let mut logit = f64::from(p.gate_biases[channel]);
    for lag in 0..taps {
        let delay = lag * p.dilation as usize;
        if delay > time {
            break;
        }
        let sample_start = (batch * steps + time - delay) * source_width;
        for source in 0..source_width {
            let k = ((taps - 1 - lag) * source_width + source) * dest_width + channel;
            let x = f64::from(samples[sample_start + source]);
            value += x * f64::from(p.value_weights[k]);
            logit += x * f64::from(p.gate_weights[k]);
        }
    }
    let gate = if logit < 0.0 {
        let exp = logit.exp();
        exp / (1.0 + exp)
    } else {
        1.0 / (1.0 + (-logit).exp())
    };
    let prediction = value.tanh() * gate * f64::from(p.readout_gains[channel])
        + f64::from(p.readout_biases[channel]);
    (prediction, gate)
}

#[test]
fn independent_oracle_over_batched_nonsquare_shapes() {
    let mut state = 471_u64;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((state >> 32) as i32 % 257) as f32 / 128.0
    };
    for case in 0..108 {
        let batch = 1 + case % 3;
        let steps = 1 + case % 11;
        let inputs = 1 + case / 3 % 4;
        let outputs = 1 + case / 5 % 3;
        let taps = 1 + case / 7 % 4;
        let dilation = 1 + case / 9 % 5;
        let mut make = |size| (0..size).map(|_| next()).collect::<Vec<_>>();
        let value_weights = make(taps * inputs * outputs);
        let value_biases = make(outputs);
        let gate_weights = make(taps * inputs * outputs);
        let gate_biases = make(outputs);
        let readout_gains = make(outputs);
        let readout_biases = make(outputs);
        let p = GatedCausalConv1dParameters {
            input_channels: inputs as u32,
            output_channels: outputs as u32,
            kernel_size: taps as u32,
            dilation: dilation as u32,
            value_weights: &value_weights,
            value_biases: &value_biases,
            gate_weights: &gate_weights,
            gate_biases: &gate_biases,
            readout_gains: &readout_gains,
            readout_biases: &readout_biases,
        };
        let samples = make(batch * steps * inputs);
        let model = build_gated_causal_conv1d_graph(batch as u32, steps as u32, &p).unwrap();
        assert_eq!(
            model
                .graph
                .inputs
                .iter()
                .map(|tensor| tensor.id)
                .collect::<Vec<_>>(),
            model.inputs
        );
        assert_eq!(
            model.graph.outputs,
            [&model.predictions[..], &model.gates].concat()
        );
        assert_eq!(model.inputs.len(), steps);
        for &input in &model.inputs {
            assert_eq!(model.graph.tensors[input.0 as usize].dtype, DType::F32);
            assert_eq!(
                model.graph.tensors[input.0 as usize].shape,
                Shape::from(&[batch as u32, inputs as u32])
            );
        }
        let encoded =
            encode_causal_conv1d_inputs(batch as u32, steps as u32, inputs as u32, &samples)
                .unwrap();
        let result = run_graph_on_cpu(&model.graph, &encoded).unwrap();
        for time in 0..steps {
            let predictions = decode(&result[time]);
            let gates = decode(&result[steps + time]);
            assert_eq!(predictions.len(), batch * outputs);
            assert_eq!(gates.len(), predictions.len());
            for example in 0..batch {
                for dest in 0..outputs {
                    let index = example * outputs + dest;
                    let (prediction, gate) =
                        oracle(&p, &samples, (steps, inputs), time, example, dest);
                    compare(predictions[index], prediction);
                    compare(gates[index], gate);
                }
            }
        }
    }
}

#[test]
fn causal_batch_and_unreachable_tap_controls() {
    let p = simple();
    let model = build_gated_causal_conv1d_graph(2, 6, &p).unwrap();
    let input = [
        0.4, 1.2, -0.5, 0.6, 0.1, -1.0, 1.4, -1.7, 0.2, 0.5, 0.7, 1.1,
    ];
    let mut changed = input;
    changed[2] = 2.0;
    let run = |samples| {
        let bytes = encode_causal_conv1d_inputs(2, 6, 1, samples).unwrap();
        run_graph_on_cpu(&model.graph, &bytes).unwrap()
    };
    let before = run(&input);
    let after = run(&changed);
    for index in 0..12 {
        // Only sample zero, times 2 and 4 read the modified time-2 input.
        assert_eq!(&before[index][4..], &after[index][4..]);
        assert_eq!(
            before[index][..4] != after[index][..4],
            matches!(index % 6, 2 | 4),
            "unexpected causal route at output index {index}"
        );
    }

    let one = build_gated_causal_conv1d_graph(1, 1, &p).unwrap();
    let p_changed = GatedCausalConv1dParameters {
        value_weights: &[32.0, -32.0, 0.6],
        gate_weights: &[32.0, -32.0, 0.9],
        ..p
    };
    assert_eq!(
        one,
        build_gated_causal_conv1d_graph(1, 1, &p_changed).unwrap()
    );
}

#[test]
fn sigmoid_is_finite_at_extreme_logits_and_preserves_a_normal_tail() {
    let p = GatedCausalConv1dParameters {
        kernel_size: 1,
        dilation: 1,
        value_weights: &[0.0],
        value_biases: &[1.0],
        gate_weights: &[16.0],
        gate_biases: &[0.0],
        readout_gains: &[1.0],
        readout_biases: &[0.0],
        ..simple()
    };
    let model = build_gated_causal_conv1d_graph(5, 1, &p).unwrap();
    let op_count = model
        .graph
        .ops
        .iter()
        .filter(|op| matches!(op, Op::MatMul { .. }))
        .count();
    assert_eq!(op_count, 2);
    let inputs = [32.0, -32.0, 0.0, -5.0, 5.0];
    let bytes = encode_causal_conv1d_inputs(5, 1, 1, &inputs).unwrap();
    let result = run_graph_on_cpu(&model.graph, &bytes).unwrap();
    let gate = decode(&result[1]);
    assert_eq!(&gate[..3], &[1.0, 0.0, 0.5]);
    assert!(gate[3] > 0.0);
    assert!((f64::from(gate[3]) / (-80.0_f64).exp() - 1.0).abs() < 1e-6);
    assert_eq!(gate[4], 1.0);
    assert!(decode(&result[0]).iter().all(|v| v.is_finite()));
}

#[test]
fn value_activation_is_guarded_on_both_sides() {
    let p = GatedCausalConv1dParameters {
        kernel_size: 1,
        dilation: 1,
        value_weights: &[2.0],
        value_biases: &[0.0],
        gate_weights: &[0.0],
        gate_biases: &[0.0],
        readout_gains: &[1.0],
        readout_biases: &[0.0],
        ..simple()
    };
    let model = build_gated_causal_conv1d_graph(2, 1, &p).unwrap();
    let op_by_output = |id| model.graph.ops.iter().find(|op| op.output() == id).unwrap();
    let literal_values = |id| {
        let Op::Const { constant, .. } = op_by_output(id) else {
            panic!("clamp operand must be a literal");
        };
        decode(&model.graph.constants[*constant as usize].bytes)
    };
    let tanh_input = model
        .graph
        .ops
        .iter()
        .find_map(|op| match op {
            Op::Tanh { input, .. } => Some(*input),
            _ => None,
        })
        .unwrap();
    let Op::Min { lhs, rhs, .. } = op_by_output(tanh_input) else {
        panic!("value Tanh must receive an upper-bounded argument");
    };
    assert_eq!(literal_values(*rhs), [10.0; 2]);
    let Op::Max { rhs, .. } = op_by_output(*lhs) else {
        panic!("value Tanh must receive a lower-bounded argument");
    };
    assert_eq!(literal_values(*rhs), [-10.0; 2]);

    let x = f32::from_bits(0x41b30833);
    let inputs = encode_causal_conv1d_inputs(2, 1, 1, &[x, -x]).unwrap();
    let result = run_graph_on_cpu(&model.graph, &inputs).unwrap();
    assert_eq!(decode(&result[0]), [0.5, -0.5]);
    assert_eq!(decode(&result[1]), [0.5, 0.5]);
}

#[test]
fn frozen_bytes_and_checked_preflight() {
    let original = simple();
    let mut weights = [-0.2, 0.7, 0.9];
    let model = build_gated_causal_conv1d_graph(
        2,
        5,
        &GatedCausalConv1dParameters {
            gate_weights: &weights,
            ..original
        },
    )
    .unwrap();
    weights.fill(0.0);
    assert_eq!(
        model,
        build_gated_causal_conv1d_graph(2, 5, &original).unwrap()
    );
    assert_ne!(
        model,
        build_gated_causal_conv1d_graph(
            2,
            5,
            &GatedCausalConv1dParameters {
                gate_weights: &weights,
                ..original
            },
        )
        .unwrap()
    );
    for (batch, time) in [(0, 1), (257, 1), (1, 0), (1, 33), (u32::MAX, u32::MAX)] {
        assert_eq!(
            build_gated_causal_conv1d_graph(batch, time, &original),
            Err(CausalConv1dError::InvalidShape)
        );
    }
    for bad in [
        GatedCausalConv1dParameters {
            input_channels: 0,
            ..original
        },
        GatedCausalConv1dParameters {
            output_channels: 9,
            ..original
        },
        GatedCausalConv1dParameters {
            kernel_size: 0,
            ..original
        },
        GatedCausalConv1dParameters {
            dilation: 9,
            ..original
        },
    ] {
        assert_eq!(
            build_gated_causal_conv1d_graph(1, 1, &bad),
            Err(CausalConv1dError::InvalidShape)
        );
    }
    for bad in [
        GatedCausalConv1dParameters {
            value_biases: &[],
            ..original
        },
        GatedCausalConv1dParameters {
            gate_weights: &[0.0],
            ..original
        },
        GatedCausalConv1dParameters {
            readout_gains: &[],
            ..original
        },
        GatedCausalConv1dParameters {
            readout_biases: &[0.0, 0.0],
            ..original
        },
    ] {
        assert_eq!(
            build_gated_causal_conv1d_graph(1, 1, &bad),
            Err(CausalConv1dError::ParameterLength)
        );
    }
    for bad in [
        GatedCausalConv1dParameters {
            value_weights: &[f32::NAN, 0.0, 0.0],
            ..original
        },
        GatedCausalConv1dParameters {
            gate_biases: &[f32::INFINITY],
            ..original
        },
        GatedCausalConv1dParameters {
            readout_gains: &[-32.25],
            ..original
        },
        GatedCausalConv1dParameters {
            readout_biases: &[32.25],
            ..original
        },
    ] {
        assert_eq!(
            build_gated_causal_conv1d_graph(1, 1, &bad),
            Err(CausalConv1dError::ParameterValue)
        );
    }
}

#[test]
fn exact_maximum_graph_resource_bounds() {
    let p = GatedCausalConv1dParameters {
        input_channels: 8,
        output_channels: 8,
        kernel_size: 8,
        dilation: 1,
        value_weights: &[32.0; 512],
        value_biases: &[32.0; 8],
        gate_weights: &[-32.0; 512],
        gate_biases: &[-32.0; 8],
        readout_gains: &[32.0; 8],
        readout_biases: &[-32.0; 8],
    };
    let model = build_gated_causal_conv1d_graph(256, 32, &p).unwrap();
    assert_eq!(model.graph.ops.len(), 1352);
    assert_eq!(
        model
            .graph
            .tensors
            .iter()
            .map(|tensor| tensor.shape.byte_size(tensor.dtype).unwrap())
            .sum::<u64>(),
        11_280_384
    );
}
