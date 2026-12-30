use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape};
use neural_graph_vm::causal_conv1d::{
    append_packed_causal_conv1d, build_causal_conv1d_graph, build_packed_causal_conv1d_graph,
    encode_causal_conv1d_inputs, encode_packed_causal_conv1d_inputs, CausalConv1dError,
    CausalConv1dParameters,
};

fn model() -> CausalConv1dParameters<'static> {
    CausalConv1dParameters {
        input_channels: 1,
        output_channels: 1,
        kernel_size: 2,
        dilation: 2,
        weights: &[2.0, -0.5],
        biases: &[0.75],
    }
}

fn f32_words(data: &[u8]) -> Vec<f32> {
    let (words, rest) = data.as_chunks::<4>();
    assert!(rest.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

fn run_packed(
    graph: &Graph,
    batch: u32,
    steps: u32,
    channels: u32,
    samples: &[f32],
) -> Vec<Vec<u8>> {
    let input = encode_packed_causal_conv1d_inputs(batch, steps, channels, samples).unwrap();
    run_graph_on_cpu(graph, &[input]).unwrap()
}

#[test]
fn encoder_packs_time_then_batch_then_channel_with_exact_words() {
    let input = [
        -0.0,
        f32::from_bits(1),
        1.0,
        2.0,
        3.0,
        4.0,
        5.0,
        6.0,
        7.0,
        -8.0,
        -0.0,
        f32::from_bits(0x8000_0001),
    ];
    let packed = encode_packed_causal_conv1d_inputs(2, 3, 2, &input).unwrap();
    let found = f32_words(&packed);
    let expected = [0, 1, 6, 7, 2, 3, 8, 9, 4, 5, 10, 11].map(|index| input[index].to_bits());
    assert_eq!(
        found.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        packed,
        encode_causal_conv1d_inputs(2, 3, 2, &input)
            .unwrap()
            .concat()
    );
}

#[test]
fn packed_active_history_matches_scalar_reference_and_step_builder() {
    let mut seed = 631_u32;
    let mut word = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 20) as f32 - 2048.0) / 1903.0
    };
    for case in 0..80_u32 {
        let batch = case % 4 + 1;
        let steps = case * 13 % 23 + 1;
        let cin = case * 3 % 8 + 1;
        let cout = case * 5 % 8 + 1;
        let kernel = case * 7 % 8 + 1;
        let dilation = (case + case / 8) % 8 + 1;
        let weights: Vec<_> = (0..kernel * cin * cout).map(|_| word()).collect();
        let biases: Vec<_> = (0..cout).map(|_| word()).collect();
        let samples: Vec<_> = (0..batch * steps * cin).map(|_| word()).collect();
        let params = CausalConv1dParameters {
            input_channels: cin,
            output_channels: cout,
            kernel_size: kernel,
            dilation,
            weights: &weights,
            biases: &biases,
        };
        let packed = build_packed_causal_conv1d_graph(batch, steps, &params).unwrap();
        assert_eq!(packed.graph.inputs[0].id, packed.input);
        assert_eq!(packed.graph.outputs, [packed.output]);
        let actual = run_packed(&packed.graph, batch, steps, cin, &samples).remove(0);
        let sequential = build_causal_conv1d_graph(batch, steps, &params).unwrap();
        let columns = encode_causal_conv1d_inputs(batch, steps, cin, &samples).unwrap();
        assert_eq!(
            actual,
            run_graph_on_cpu(&sequential.graph, &columns)
                .unwrap()
                .concat(),
            "case {case}"
        );
        let actual = f32_words(&actual);
        assert_eq!(actual.len(), (batch * steps * cout) as usize);
        for time in 0..steps {
            for row in 0..batch {
                for dest in 0..cout {
                    let mut expected = f64::from(biases[dest as usize]);
                    for source_time in 0..=time {
                        let distance = time - source_time;
                        if !distance.is_multiple_of(dilation) || distance / dilation >= kernel {
                            continue;
                        }
                        let tap = kernel - 1 - distance / dilation;
                        for channel in 0..cin {
                            let input =
                                samples[((row * steps + source_time) * cin + channel) as usize];
                            let weight = weights[((tap * cin + channel) * cout + dest) as usize];
                            expected += f64::from(input) * f64::from(weight);
                        }
                    }
                    let actual = f64::from(actual[((time * batch + row) * cout + dest) as usize]);
                    assert!(
                        (actual - expected).abs() < 3e-6,
                        "case {case}, t={time}, row={row}, c={dest}: {actual} != {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_pulse_reaches_only_its_own_example_and_dilation_phase() {
    let p = CausalConv1dParameters {
        kernel_size: 3,
        dilation: 2,
        weights: &[4.0, 2.0, 1.0],
        ..model()
    };
    let graph = build_packed_causal_conv1d_graph(2, 6, &p).unwrap().graph;
    let mut input = [0.0_f32; 12];
    let before = f32_words(&run_packed(&graph, 2, 6, 1, &input)[0]);
    input[7] = 1.0;
    let changed = f32_words(&run_packed(&graph, 2, 6, 1, &input)[0]);
    for (index, (&a, &b)) in before.iter().zip(&changed).enumerate() {
        match index {
            3 => assert_eq!(b - a, 1.0),
            7 => assert_eq!(b - a, 2.0),
            11 => assert_eq!(b - a, 4.0),
            _ => assert_eq!(a.to_bits(), b.to_bits()),
        }
    }
}

#[test]
fn delayed_tap_keeps_the_untouched_signed_zero_prefix_before_current_tap() {
    let p = CausalConv1dParameters {
        biases: &[-0.0],
        ..model()
    };
    let mut graph = build_packed_causal_conv1d_graph(2, 4, &p).unwrap().graph;
    let past = graph
        .ops
        .iter()
        .find_map(|op| match op {
            Op::Concat { output, .. } => Some(*output),
            _ => None,
        })
        .unwrap();
    graph.outputs.insert(0, past);
    let source = [1.0, 2.0, 1.0, 2.0, 3.0, 4.0, 3.0, 4.0];
    let outputs = run_packed(&graph, 2, 4, 1, &source);
    let before_current = f32_words(&outputs[0]);
    assert_eq!(
        before_current[..4]
            .iter()
            .map(|x| x.to_bits())
            .collect::<Vec<_>>(),
        [0x8000_0000; 4]
    );
    assert_eq!(&before_current[4..], &[2.0, 6.0, 4.0, 8.0]);
    assert_eq!((-0.0_f32 + 0.0).to_bits(), 0);
}

#[test]
fn packed_and_step_admission_agree_and_append_validates_before_emission() {
    let p = model();
    for (batch, steps, params) in [
        (0, 1, p),
        (257, 1, p),
        (1, 0, p),
        (1, 33, p),
        (u32::MAX, u32::MAX, p),
        (1, 1, CausalConv1dParameters { dilation: 0, ..p }),
        (
            1,
            1,
            CausalConv1dParameters {
                weights: &[1.0],
                ..p
            },
        ),
        (
            1,
            1,
            CausalConv1dParameters {
                weights: &[f32::NAN, 1.0],
                ..p
            },
        ),
        (
            1,
            1,
            CausalConv1dParameters {
                biases: &[33.0],
                ..p
            },
        ),
    ] {
        assert_eq!(
            build_packed_causal_conv1d_graph(batch, steps, &params).unwrap_err(),
            build_causal_conv1d_graph(batch, steps, &params).unwrap_err()
        );
    }
    for (batch, steps, channels, samples) in [
        (1, 2, 1, &[0.0_f32][..]),
        (0, 1, 1, &[]),
        (1, 1, 1, &[f32::INFINITY]),
        (1, 1, 9, &[]),
    ] {
        assert_eq!(
            encode_packed_causal_conv1d_inputs(batch, steps, channels, samples).unwrap_err(),
            encode_causal_conv1d_inputs(batch, steps, channels, samples).unwrap_err()
        );
    }

    let mut builder = GraphBuilder::new();
    let wrong_dtype = builder.input(DType::F64, Shape::from(&[2, 1]));
    let wrong_shape = builder.input(DType::F32, Shape::from(&[1, 2]));
    assert_eq!(
        append_packed_causal_conv1d(&mut builder, &wrong_dtype, 1, 2, &p),
        Err(CausalConv1dError::InvalidShape)
    );
    assert_eq!(
        append_packed_causal_conv1d(&mut builder, &wrong_shape, 1, 2, &p),
        Err(CausalConv1dError::InvalidShape)
    );
    builder.output(&wrong_shape);
    let old = builder.build().unwrap();
    assert!(old.ops.is_empty() && old.constants.is_empty());
}

#[test]
fn append_composes_in_a_single_native_graph_and_resource_ledger_is_exact() {
    let model = CausalConv1dParameters {
        dilation: 1,
        ..model()
    };
    let next = CausalConv1dParameters {
        kernel_size: 1,
        weights: &[0.25],
        biases: &[-0.1],
        ..model
    };
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[2, 1]));
    let first = append_packed_causal_conv1d(&mut builder, &input, 1, 2, &model).unwrap();
    let activated = builder.tanh(&first);
    let result = append_packed_causal_conv1d(&mut builder, &activated, 1, 2, &next).unwrap();
    builder.output(&result);
    let graph = builder.build().unwrap();
    let actual = f32_words(&run_packed(&graph, 1, 2, 1, &[1.0, 2.0])[0]);
    for (a, b) in actual
        .into_iter()
        .zip([0.25_f32, 1.75].map(|x| -0.1 + 0.25 * x.tanh()))
    {
        assert!((a - b).abs() < 1e-7);
    }

    let p = CausalConv1dParameters {
        input_channels: 8,
        output_channels: 8,
        kernel_size: 8,
        dilation: 1,
        weights: &[32.0; 512],
        biases: &[-32.0; 8],
    };
    let maximum = build_packed_causal_conv1d_graph(256, 32, &p).unwrap().graph;
    assert_eq!(maximum.ops.len(), 54);
    assert_eq!(maximum.constants.len(), 9);
    let byte_size = |id| {
        let tensor = maximum.tensor(id).unwrap();
        tensor.shape.byte_size(tensor.dtype).unwrap()
    };
    let mut macs = 0;
    let mut copy_words = 0;
    for op in &maximum.ops {
        match op {
            Op::MatMul { a, b, .. } => {
                let a = &maximum.tensor(*a).unwrap().shape.dims;
                let b = &maximum.tensor(*b).unwrap().shape.dims;
                macs += u64::from(a[0]) * u64::from(a[1]) * u64::from(b[1]);
            }
            Op::Broadcast { .. } | Op::Slice { .. } | Op::Concat { .. } => {
                copy_words += byte_size(op.output()) / 4
            }
            _ => {}
        }
    }
    assert_eq!(macs, 3_735_552);
    assert_eq!(copy_words, 1_384_448);
    let bytes: Vec<_> = maximum
        .tensors
        .iter()
        .map(|tensor| byte_size(tensor.id))
        .collect();
    assert_eq!(bytes.iter().sum::<u64>(), 9_539_648);
    assert_eq!(bytes.into_iter().max(), Some(262_144));
    let minimal =
        build_packed_causal_conv1d_graph(1, 1, &CausalConv1dParameters { dilation: 8, ..p })
            .unwrap()
            .graph;
    assert_eq!(minimal.ops.len(), 5);
    assert_eq!(minimal.constants.len(), 2);
    assert!(minimal
        .ops
        .iter()
        .all(|op| !matches!(op, Op::Slice { .. } | Op::Concat { .. })));
}
