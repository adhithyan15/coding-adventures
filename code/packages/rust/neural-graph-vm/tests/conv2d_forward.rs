use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Shape, TensorId};
use neural_graph_vm::conv2d_forward::{
    build_valid_conv2d_graph, encode_conv2d_input, Conv2dError, Conv2dShape,
};

fn dimensions(
    [batch, input_height, input_width, input_channels]: [u32; 4],
    [kernel_height, kernel_width, output_channels]: [u32; 3],
    [stride_height, stride_width]: [u32; 2],
) -> Conv2dShape {
    Conv2dShape {
        batch,
        input_height,
        input_width,
        input_channels,
        kernel_height,
        kernel_width,
        output_channels,
        stride_height,
        stride_width,
    }
}

fn execute(graph: &Graph, shape: Conv2dShape, data: &[f32]) -> Vec<f32> {
    let input = encode_conv2d_input(shape, data).unwrap();
    let [output]: [Vec<u8>; 1] = run_graph_on_cpu(graph, &[input])
        .unwrap()
        .try_into()
        .unwrap();
    let (words, tail) = output.as_chunks::<4>();
    assert!(tail.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

fn reference(shape: Conv2dShape, input: &[f32], kernel: &[f32], bias: &[f32]) -> Vec<f64> {
    let h = shape.input_height as usize;
    let w = shape.input_width as usize;
    let cin = shape.input_channels as usize;
    let kh = shape.kernel_height as usize;
    let kw = shape.kernel_width as usize;
    let cout = shape.output_channels as usize;
    let sy = shape.stride_height as usize;
    let sx = shape.stride_width as usize;
    let mut result = Vec::new();
    for image in input.chunks_exact(h * w * cin) {
        // Walk valid spatial origins directly. This scalar loop never builds
        // a packed coefficient matrix or a reshaped patch tensor.
        for y in (0..=h - kh).step_by(sy) {
            for x in (0..=w - kw).step_by(sx) {
                for (co, &offset) in bias.iter().enumerate() {
                    let mut dot = 0.0;
                    for dy in 0..kh {
                        for dx in 0..kw {
                            for ci in 0..cin {
                                let feature = image[((y + dy) * w + x + dx) * cin + ci];
                                let coefficient = kernel[((dy * kw + dx) * cin + ci) * cout + co];
                                dot += f64::from(feature) * f64::from(coefficient);
                            }
                        }
                    }
                    result.push(dot + f64::from(offset));
                }
            }
        }
    }
    result
}

fn assert_close(actual: &[f32], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (&actual, &expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (f64::from(actual) - expected).abs() <= 2e-5,
            "feature {index}: {actual} vs {expected}"
        );
    }
}

#[test]
fn asymmetric_taps_packed_bytes_and_batch_layout_are_exact() {
    let shape = dimensions([2, 2, 3, 1], [2, 2, 1], [1, 1]);
    let mut kernel = [1.0, 2.0, 3.0, 4.0];
    let lowered = build_valid_conv2d_graph(shape, &kernel, &[-2.0]).unwrap();
    assert_eq!(lowered.input, TensorId(0));
    assert_eq!(lowered.graph.inputs[0].shape, Shape::from(&[2, 2, 3, 1]));
    assert_eq!(lowered.graph.outputs, [lowered.output]);
    let output = lowered.graph.tensor(lowered.output).unwrap();
    assert_eq!(output.shape, Shape::from(&[2, 1, 2, 1]));
    assert_eq!(output.dtype, DType::F32);
    assert_eq!(lowered.graph.ops.len(), 7);
    let packed = &lowered.graph.constants[0];
    assert_eq!(packed.tensor.shape, Shape::from(&[6, 2]));
    let words: Vec<_> = packed
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();
    assert_eq!(
        words,
        [1.0, 0.0, 2.0, 1.0, 0.0, 2.0, 3.0, 0.0, 4.0, 3.0, 0.0, 4.0]
    );

    let data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0];
    let actual = execute(&lowered.graph, shape, &data);
    assert_eq!(actual, [35.0, 45.0, 31.0, 21.0]);
    assert_close(&actual, &reference(shape, &data, &kernel, &[-2.0]));
    kernel.swap(1, 2);
    let mutated = build_valid_conv2d_graph(shape, &kernel, &[-2.0]).unwrap();
    assert_eq!(
        execute(&mutated.graph, shape, &data),
        [33.0, 43.0, 33.0, 23.0]
    );
    assert_eq!(execute(&lowered.graph, shape, &data), actual);
}

#[test]
fn strides_floor_partial_windows_and_keep_channels_distinct() {
    let shape = dimensions([2, 5, 6, 2], [2, 3, 3], [2, 2]);
    let mut input: Vec<_> = (0..120).map(|i| (i % 13) as f32 * 0.125 - 0.75).collect();
    let kernel: Vec<_> = (0..36).map(|i| (i % 7) as f32 * 0.25 - 0.75).collect();
    let bias = [-1.0, 0.0, 1.0];
    let lowered = build_valid_conv2d_graph(shape, &kernel, &bias).unwrap();
    assert_eq!(
        lowered.graph.tensor(lowered.output).unwrap().shape,
        Shape::from(&[2, 2, 2, 3])
    );
    let actual = execute(&lowered.graph, shape, &input);
    assert_close(&actual, &reference(shape, &input, &kernel, &bias));
    for (pixel, pair) in input.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let (y, x) = (pixel / 6 % 5, pixel % 6);
        if y == 4 || x == 5 {
            *pair = [32.0, -32.0];
        }
    }
    assert_eq!(execute(&lowered.graph, shape, &input), actual);

    let mixed = dimensions([2, 5, 6, 2], [2, 3, 3], [1, 2]);
    let mixed_graph = build_valid_conv2d_graph(mixed, &kernel, &bias).unwrap();
    assert_eq!(
        mixed_graph.graph.tensor(mixed_graph.output).unwrap().shape,
        Shape::from(&[2, 4, 2, 3])
    );
    assert_close(
        &execute(&mixed_graph.graph, mixed, &input),
        &reference(mixed, &input, &kernel, &bias),
    );
}

#[test]
fn generated_valid_graphs_match_an_independent_f64_oracle() {
    let mut seed = 132_u32;
    let mut vector = |count| {
        (0..count)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 32_768.0 - 1.0
            })
            .collect::<Vec<_>>()
    };
    for case in 0..96 {
        let b = 1 + case % 3;
        let h = 1 + case % 7;
        let w = 1 + case % 8;
        let cin = 1 + case % 4;
        let cout = 1 + case % 5;
        let kh = 1 + (case / 3) % h.min(5);
        let kw = 1 + (case / 5) % w.min(5);
        let shape = dimensions(
            [b, h, w, cin],
            [kh, kw, cout],
            [1 + case % 2, 1 + (case / 2) % 2],
        );
        let input = vector(b * h * w * cin);
        let kernel = vector(kh * kw * cin * cout);
        let bias = vector(cout);
        let graph = build_valid_conv2d_graph(shape, &kernel, &bias)
            .unwrap()
            .graph;
        assert_close(
            &execute(&graph, shape, &input),
            &reference(shape, &input, &kernel, &bias),
        );
    }
}

#[test]
fn resource_caps_admit_last_batch_and_reject_the_next() {
    let work_shape = dimensions([128, 16, 16, 2], [1, 1, 2], [1, 1]);
    let graph = build_valid_conv2d_graph(work_shape, &[0.0; 4], &[0.0; 2])
        .unwrap()
        .graph;
    let packed = &graph.constants[0];
    assert_eq!(packed.bytes.len(), 512 * 512 * 4);
    assert_eq!(
        u64::from(work_shape.batch) * (packed.bytes.len() as u64 / 4),
        33_554_432
    );
    let next = Conv2dShape {
        batch: 129,
        ..work_shape
    };
    let error = build_valid_conv2d_graph(next, &[0.0; 4], &[0.0; 2]).unwrap_err();
    assert_eq!(error, Conv2dError::WorkLimit);
    assert!(error.to_string().contains("multiply"));

    let storage_shape = dimensions([22, 16, 16, 4], [2, 1, 4], [1, 1]);
    let graph = build_valid_conv2d_graph(storage_shape, &[0.0; 32], &[0.0; 4])
        .unwrap()
        .graph;
    let bytes: u64 = graph
        .tensors
        .iter()
        .map(|t| t.shape.byte_size(t.dtype).unwrap())
        .sum();
    assert_eq!(graph.constants[0].bytes.len(), 1024 * 960 * 4);
    assert_eq!(bytes, 8_382_496);
    let next = Conv2dShape {
        batch: 23,
        ..storage_shape
    };
    let error = build_valid_conv2d_graph(next, &[0.0; 32], &[0.0; 4]).unwrap_err();
    assert_eq!(error, Conv2dError::StorageLimit);
    assert!(error.to_string().contains("storage"));
}

#[test]
fn malformed_shapes_coefficients_and_payloads_fail_before_execution() {
    let goal = dimensions([1, 2, 3, 2], [2, 1, 1], [1, 1]);
    for shape in [
        Conv2dShape { batch: 0, ..goal },
        Conv2dShape { batch: 257, ..goal },
        Conv2dShape {
            input_height: 17,
            ..goal
        },
        Conv2dShape {
            input_width: 0,
            ..goal
        },
        Conv2dShape {
            input_channels: 9,
            ..goal
        },
        Conv2dShape {
            output_channels: 0,
            ..goal
        },
        Conv2dShape {
            kernel_height: 3,
            ..goal
        },
        Conv2dShape {
            kernel_width: 6,
            ..goal
        },
        Conv2dShape {
            stride_height: 0,
            ..goal
        },
        Conv2dShape {
            stride_width: 3,
            ..goal
        },
        Conv2dShape {
            input_width: u32::MAX,
            ..goal
        },
    ] {
        let error = build_valid_conv2d_graph(shape, &[0.0; 4], &[0.0]).unwrap_err();
        assert_eq!(error, Conv2dError::InvalidShape);
        assert!(error.to_string().contains("shape"));
    }
    for (kernel, bias) in [
        (&[1.0; 3][..], &[1.0][..]),
        (&[1.0; 4][..], &[1.0, 1.0][..]),
    ] {
        let error = build_valid_conv2d_graph(goal, kernel, bias).unwrap_err();
        assert_eq!(error, Conv2dError::ParameterLength);
        assert!(error.to_string().contains("length"));
    }
    let input = [
        -0.0, -32.0, 32.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    let encoded = encode_conv2d_input(goal, &input).unwrap();
    assert_eq!(encoded[..4], (-0.0_f32).to_le_bytes());
    let error = encode_conv2d_input(goal, &input[..11]).unwrap_err();
    assert_eq!(error, Conv2dError::InputLength);
    assert!(error.to_string().contains("length"));
    let mut seed = 649_u32;
    for index in 0_usize..480 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match index % 7 {
            0 => f32::NAN,
            1 => f32::NEG_INFINITY,
            2 => f32::from_bits(32.0_f32.to_bits() + 1),
            _ => f32::from_bits(seed),
        };
        let mut kernel = [1.0; 4];
        let mut bias = [0.0];
        let mut features = input;
        if index.is_multiple_of(2) {
            kernel[index % 4] = value;
        } else {
            bias[0] = value;
        }
        features[index % 12] = value;
        let model = build_valid_conv2d_graph(goal, &kernel, &bias);
        let sample = encode_conv2d_input(goal, &features);
        if value.abs() <= 32.0 {
            assert!(model.is_ok() && sample.is_ok());
        } else {
            let model = model.unwrap_err();
            let sample = sample.unwrap_err();
            assert_eq!(model, Conv2dError::ParameterValue);
            assert_eq!(sample, Conv2dError::InputValue);
            assert!(model.to_string().contains("finite"));
            assert!(sample.to_string().contains("finite"));
        }
    }
}

#[test]
fn largest_batch_of_full_resolution_keeps_metal_extent_limits() {
    let shape = dimensions([256, 16, 16, 1], [1, 1, 1], [1, 1]);
    let g = build_valid_conv2d_graph(shape, &[32.0], &[-32.0])
        .unwrap()
        .graph;
    let output = g.tensor(g.outputs[0]).unwrap();
    assert_eq!(output.shape, Shape::from(&[256, 16, 16, 1]));
    assert!(g.tensors.iter().all(|tensor| {
        tensor.shape.rank() <= 4 && tensor.shape.dims.iter().all(|&dim| dim <= 2048)
    }));
}
