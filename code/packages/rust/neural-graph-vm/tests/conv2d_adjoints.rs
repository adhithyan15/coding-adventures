use matrix_ir::{DType, Op};
use neural_graph_vm::conv2d_adjoints::{
    build_conv2d_adjoints_graph, encode_conv2d_adjoint_inputs, Conv2dAdjointsError as Error,
};

#[test]
fn fixed_bindings_distinguish_input_kernel_and_bias() {
    let lowered = build_conv2d_adjoints_graph(1, &[0.25; 8]).unwrap();
    let graph = &lowered.graph;
    assert_eq!(
        graph
            .inputs
            .iter()
            .map(|input| input.id)
            .collect::<Vec<_>>(),
        [lowered.image, lowered.upstream]
    );
    assert_eq!(
        graph.outputs,
        [lowered.d_input, lowered.d_kernel, lowered.d_bias]
    );
    let shape = |id| &graph.tensor(id).unwrap().shape.dims;
    assert_eq!(shape(lowered.image), &[1, 5, 5, 1]);
    assert_eq!(shape(lowered.upstream), &[1, 4, 4, 2]);
    assert_eq!(shape(lowered.d_input), &[1, 5, 5, 1]);
    assert_eq!(shape(lowered.d_kernel), &[2, 2, 1, 2]);
    assert_eq!(shape(lowered.d_bias), &[2]);
    let [features, gradient] = encode_conv2d_adjoint_inputs(1, &[0.5; 25], &[-0.5; 32]).unwrap();
    assert_eq!(&features[..4], &0.5_f32.to_le_bytes());
    assert_eq!(&gradient[..4], &(-0.5_f32).to_le_bytes());
}

fn words(bytes: &[u8]) -> Vec<f32> {
    let (chunks, trailing) = bytes.as_chunks::<4>();
    assert!(trailing.is_empty());
    chunks.iter().copied().map(f32::from_le_bytes).collect()
}

fn execute(batch: u32, input: &[f32], kernel: &[f32], upstream: &[f32]) -> [Vec<f32>; 3] {
    let graph = build_conv2d_adjoints_graph(batch, kernel).unwrap();
    let payloads = encode_conv2d_adjoint_inputs(batch, input, upstream).unwrap();
    let output = matrix_cpu::run_graph_on_cpu(&graph.graph, &payloads).unwrap();
    let [dx, dk, db] = output.try_into().unwrap();
    [words(&dx), words(&dk), words(&db)]
}

#[test]
fn declared_native_ops_and_exact_resource_bound() {
    let mut kernel = [1.0, -2.0, 3.0, 4.0, 7.0, 8.0, 9.0, 10.0];
    let graph = build_conv2d_adjoints_graph(16, &kernel).unwrap().graph;
    graph.validate().unwrap();
    kernel.fill(21.0);
    let packed = words(&graph.constants[0].bytes);
    let selector = words(&graph.constants[1].bytes);
    assert_eq!(packed.len(), 32 * 25);
    assert_eq!(selector.len(), 25 * 64);
    assert_eq!(&packed[..7], &[1.0, 3.0, 0.0, 0.0, 0.0, 7.0, 9.0]);
    assert_eq!(&packed[25..32], &[-2.0, 4.0, 0.0, 0.0, 0.0, 8.0, 10.0]);
    for column in 0..64 {
        assert_eq!((0..25).map(|r| selector[r * 64 + column]).sum::<f32>(), 1.0);
    }
    assert_eq!(graph.ops.len(), 13);
    assert!(graph
        .tensors
        .iter()
        .all(|tensor| tensor.dtype == DType::F32));
    assert!(graph.ops.iter().all(|op| matches!(
        op,
        Op::Const { .. }
            | Op::Reshape { .. }
            | Op::Transpose { .. }
            | Op::MatMul { .. }
            | Op::ReduceSum { .. }
    )));
    let [(axes, keep_dims)] = graph
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::ReduceSum {
                axes, keep_dims, ..
            } => Some((axes, *keep_dims)),
            _ => None,
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(axes.as_slice(), &[0]);
    assert!(!keep_dims);
    let logical_elements: u64 = graph
        .tensors
        .iter()
        .map(|tensor| tensor.shape.numel().unwrap())
        .sum();
    assert_eq!(logical_elements, 11_026);
    let literal_bytes: usize = graph
        .constants
        .iter()
        .map(|constant| constant.bytes.len())
        .sum();
    assert_eq!(literal_bytes, 9_600);
    assert_eq!(logical_elements * 4 + literal_bytes as u64, 53_704);
}

#[test]
fn maximum_positive_batch_reaches_every_tap_and_both_channels() {
    let [dx, dk, db] = execute(16, &[32.0; 400], &[32.0; 8], &[32.0; 512]);
    assert_eq!(dk, [262_144.0; 8]);
    assert_eq!(db, [8_192.0; 2]);
    for image in dx.as_chunks::<25>().0 {
        for (pixel, &value) in image.iter().enumerate() {
            let row = pixel / 5;
            let column = pixel % 5;
            let cover_y = if row == 0 || row == 4 { 1 } else { 2 };
            let cover_x = if column == 0 || column == 4 { 1 } else { 2 };
            assert_eq!(value, (2_048 * cover_y * cover_x) as f32);
        }
    }
}

// The objective gathers complete windows using explicit row and column
// coordinates. It avoids the candidate's constant matrices and F32 sums.
fn direct_objective(image: &[f64], kernel: &[f64], bias: &[f64], upstream: &[f32]) -> f64 {
    let mut objective = 0.0;
    for (pixels, gradient) in image
        .as_chunks::<25>()
        .0
        .iter()
        .zip(upstream.as_chunks::<32>().0)
    {
        for y in 0..4 {
            for x in 0..4 {
                let top_left = 5 * y + x;
                let patch = [
                    pixels[top_left],
                    pixels[top_left + 1],
                    pixels[top_left + 5],
                    pixels[top_left + 6],
                ];
                for (channel, seed) in bias.iter().enumerate() {
                    let value = patch
                        .iter()
                        .zip(kernel.iter().skip(channel).step_by(2))
                        .fold(*seed, |sum, (&sample, &weight)| sum + sample * weight);
                    objective += value * f64::from(gradient[2 * (4 * y + x) + channel]);
                }
            }
        }
    }
    objective
}

fn dot(a: &[f64], b: &[f32]) -> f64 {
    a.iter().zip(b).map(|(&a, &b)| a * f64::from(b)).sum()
}

#[test]
fn seeded_independent_finite_differences_and_dot_transposes() {
    let mut seed = 20_853_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 21) as f32 - 1024.0) / 2039.0
    };
    let mut checks = 0;
    let mut worst: f64 = 0.0;
    for i in 0..24 {
        let batch = 1 + i % 3;
        let x: Vec<_> = (0..batch * 25).map(|_| next()).collect();
        let k: Vec<_> = (0..8).map(|_| next()).collect();
        let u: Vec<_> = (0..batch * 32).map(|_| next()).collect();
        let [dx, dk, db] = execute(batch, &x, &k, &u);
        let mut rows = [
            x.iter().copied().map(f64::from).collect::<Vec<_>>(),
            k.iter().copied().map(f64::from).collect(),
            vec![0.125, -0.375],
        ];
        let loss = |state: &[Vec<f64>; 3]| direct_objective(&state[0], &state[1], &state[2], &u);
        let no_bias = direct_objective(&rows[0], &rows[1], &[0.0, 0.0], &u);
        assert!((dot(&rows[0], &dx) - no_bias).abs() < 1e-6);
        assert!((dot(&rows[1], &dk) - no_bias).abs() < 1e-6);
        assert!((dot(&rows[2], &db) - (loss(&rows) - no_bias)).abs() < 1e-6);
        const DELTA: f64 = 1.0 / 4096.0;
        for (operand, updated) in [dx, dk, db].iter().enumerate() {
            assert_eq!(updated.len(), rows[operand].len());
            for (index, &obtained) in updated.iter().enumerate() {
                let center = rows[operand][index];
                rows[operand][index] = center + DELTA;
                let plus = loss(&rows);
                rows[operand][index] = center - DELTA;
                let minus = loss(&rows);
                rows[operand][index] = center;
                let expected = (plus - minus) / (2.0 * DELTA);
                let drift = (expected - f64::from(obtained)).abs();
                assert!(
                    drift <= 2e-6,
                    "operand {operand} coordinate {index}: {obtained} vs {expected}"
                );
                worst = worst.max(drift);
                checks += 1;
            }
        }
    }
    assert_eq!(checks, 1440);
    eprintln!("24 finite-difference settings, {checks} derivatives, maximum drift {worst:.9}");
}

#[test]
fn clean_shape_and_payload_refusals_before_retry() {
    for batch in [0, 17, u32::MAX] {
        assert_eq!(
            build_conv2d_adjoints_graph(batch, &[]).unwrap_err(),
            Error::Batch
        );
        assert_eq!(
            encode_conv2d_adjoint_inputs(batch, &[], &[]).unwrap_err(),
            Error::Batch
        );
    }
    for len in [0, 7, 9] {
        assert_eq!(
            build_conv2d_adjoints_graph(1, &vec![0.0; len]).unwrap_err(),
            Error::KernelLength
        );
    }
    for bad in [f32::NAN, f32::NEG_INFINITY, 32.125, -32.125] {
        let mut kernel = [0.25; 8];
        let mut image = [0.5; 25];
        let mut upstream = [0.75; 32];
        kernel[7] = bad;
        image[24] = bad;
        upstream[31] = bad;
        assert_eq!(
            build_conv2d_adjoints_graph(1, &kernel).unwrap_err(),
            Error::KernelValue
        );
        assert_eq!(
            encode_conv2d_adjoint_inputs(1, &image, &upstream).unwrap_err(),
            Error::ImageValue
        );
        assert_eq!(
            encode_conv2d_adjoint_inputs(1, &[0.0; 25], &upstream).unwrap_err(),
            Error::UpstreamValue
        );
    }
    assert_eq!(
        encode_conv2d_adjoint_inputs(1, &[0.0; 24], &[0.0; 32]).unwrap_err(),
        Error::ImageLength
    );
    assert_eq!(
        encode_conv2d_adjoint_inputs(1, &[0.0; 25], &[0.0; 33]).unwrap_err(),
        Error::UpstreamLength
    );
    let good = execute(1, &[0.5; 25], &[0.5; 8], &[0.75; 32]);
    assert_eq!(good[1], [6.0; 8]);
    assert_eq!(good[2], [12.0; 2]);
}

#[test]
fn image_kernel_and_bias_dependencies_are_separate() {
    let mut upstream = [0.0; 32];
    // Only the second output channel at the last position gets a derivative.
    upstream[31] = 2.0;
    let pixels = std::array::from_fn::<_, 25, _>(|value| value as f32);
    let first_kernel = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let [dx, dk, db] = execute(1, &pixels, &first_kernel, &upstream);
    let mut expect_x = [0.0; 25];
    for (index, expected) in [(18, 4.0), (19, 8.0), (23, 12.0), (24, 16.0)] {
        expect_x[index] = expected;
    }
    assert_eq!(dx, expect_x);
    assert_eq!(dk, [0.0, 36.0, 0.0, 38.0, 0.0, 46.0, 0.0, 48.0]);
    assert_eq!(db, [0.0, 2.0]);
    let [zero_dx, same_dk, same_db] = execute(1, &pixels, &[0.0; 8], &upstream);
    assert_eq!(zero_dx, [0.0; 25]);
    assert_eq!(same_dk, dk);
    assert_eq!(same_db, db);
    let [same_dx, zero_dk, same_db] = execute(1, &[0.0; 25], &first_kernel, &upstream);
    assert_eq!(same_dx, dx);
    assert_eq!(zero_dk, [0.0; 8]);
    assert_eq!(same_db, db);
}
