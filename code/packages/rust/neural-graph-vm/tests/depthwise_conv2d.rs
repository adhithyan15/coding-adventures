use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{Graph, Op, Shape};
use neural_graph_vm::depthwise_conv2d::{
    build_depthwise_conv2d as build, DepthwiseConv2dError as Error,
    DepthwiseConv2dResource as Resource, DepthwiseConv2dResources as Resources,
};

const INPUT: [u32; 4] = [2, 5, 8, 3];
const KERNEL: [u32; 2] = [2, 3];
const STRIDE: [u32; 2] = [2, 3];
const EXACT: Resources = Resources {
    ops: 37,
    logical_tensor_bytes: 4496,
    products: 144,
};
const UNRESTRICTED: Resources = Resources {
    ops: u64::MAX,
    logical_tensor_bytes: u64::MAX,
    products: u64::MAX,
};

fn wire(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn generated(count: u32, offset: u32) -> Vec<f32> {
    (0..count)
        .map(|index| ((index * 107 + offset) % 43) as f32 / 41.0 - 0.5)
        .collect()
}

fn scalar(
    [batches, height, width, channels]: [u32; 4],
    [kh, kw]: [u32; 2],
    [sh, sw]: [u32; 2],
    input: &[f32],
    weights: &[f32],
    bias: &[f32],
) -> Vec<u8> {
    let mut values = Vec::new();
    for n in 0..batches {
        // Enumerate valid windows rather than using derived Slice extents.
        for y in (0..=height - kh).step_by(sh as usize) {
            for x in (0..=width - kw).step_by(sw as usize) {
                for c in 0..channels {
                    let mut sum = 0.0f32;
                    for dy in 0..kh {
                        for dx in 0..kw {
                            let source =
                                (((n * height + y + dy) * width + x + dx) * channels + c) as usize;
                            let tap = ((dy * kw + dx) * channels + c) as usize;
                            let product = input[source] * weights[tap];
                            sum += product;
                        }
                    }
                    values.extend_from_slice(&(sum + bias[c as usize]).to_le_bytes());
                }
            }
        }
    }
    values
}

fn native(graph: &Graph, values: &[f32]) -> Vec<u8> {
    let encoded = graph.to_bytes();
    let decoded = Graph::from_bytes(&encoded).unwrap();
    assert_eq!(&decoded, graph);
    assert_eq!(decoded.to_bytes(), encoded);
    let [output] = run_graph_on_cpu(&decoded, &[wire(values)])
        .unwrap()
        .try_into()
        .unwrap();
    output
}

fn check_resource_table(graph: &Graph, resources: Resources) {
    assert_eq!(resources.ops, graph.ops.len() as u64);
    assert_eq!(
        resources.logical_tensor_bytes,
        graph
            .tensors
            .iter()
            .map(|t| t.shape.byte_size(t.dtype).unwrap())
            .sum::<u64>()
    );
    assert_eq!(
        resources.products,
        graph
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Mul { .. }))
            .map(|op| graph.tensor(op.output()).unwrap().shape.numel().unwrap())
            .sum::<u64>()
    );
}

#[test]
fn asymmetric_nhwc_depthwise_wire_and_channel_controls() {
    let input = generated(INPUT.into_iter().product(), 1);
    let weights = generated(KERNEL.into_iter().product::<u32>() * INPUT[3], 7);
    let bias = [0.5, -0.75, 1.25];
    let lowered = build(INPUT, KERNEL, STRIDE, &weights, &bias, EXACT).unwrap();
    let graph = &lowered.graph;
    assert_eq!(graph.inputs[0].shape, Shape::from(&INPUT));
    assert_eq!(
        graph.tensor(graph.outputs[0]).unwrap().shape,
        Shape::from(&[2, 2, 2, 3])
    );
    assert_eq!(lowered.resources, EXACT);
    check_resource_table(graph, lowered.resources);
    assert_eq!(
        graph
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Slice { axis: 1, .. }))
            .count(),
        2
    );
    assert_eq!(
        graph
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Slice { axis: 2, .. }))
            .count(),
        6
    );
    let observed = native(graph, &input);
    assert_eq!(
        observed,
        scalar(INPUT, KERNEL, STRIDE, &input, &weights, &bias)
    );

    let mut changed = input;
    let (positions, tail) = changed.as_chunks_mut::<3>();
    assert!(tail.is_empty());
    for position in positions {
        position[1] += 8.0;
    }
    let isolated = native(graph, &changed);
    let (before, before_tail) = observed.as_chunks::<12>();
    let (after, after_tail) = isolated.as_chunks::<12>();
    assert_eq!(before.len(), after.len());
    assert!(before_tail.is_empty() && after_tail.is_empty());
    let mut changed_lane = false;
    for (a, b) in before.iter().zip(after) {
        assert_eq!(a[..4], b[..4]);
        assert_eq!(a[8..], b[8..]);
        changed_lane |= a[4..8] != b[4..8];
    }
    assert!(changed_lane);
}

#[test]
fn wire_truncation_and_mutation_preserve_codec_invariants() {
    let graph = build(INPUT, KERNEL, STRIDE, &[0.125; 18], &[0.0; 3], EXACT)
        .unwrap()
        .graph;
    let encoded = graph.to_bytes();
    for cut in 0..encoded.len() {
        assert!(Graph::from_bytes(&encoded[..cut]).is_err(), "cut at {cut}");
    }
    let mut trailing = encoded.clone();
    trailing.push(0);
    assert!(Graph::from_bytes(&trailing).is_err());
    let mut decode_refusals = 0;
    let mut validation_refusals = 0;
    let mut admitted = 0;
    for case in 0..64 {
        let mut mutant = encoded.clone();
        let offset = (case * 127) % mutant.len();
        mutant[offset] ^= 1 << (case % 8);
        match Graph::from_bytes(&mutant) {
            Err(_) => decode_refusals += 1,
            // Wire decoding checks the encoding. Graph validation checks
            // the semantics, such as a Slice's declared output shape.
            Ok(decoded) if decoded.validate().is_err() => validation_refusals += 1,
            Ok(decoded) => {
                assert_eq!(Graph::from_bytes(&decoded.to_bytes()).unwrap(), decoded);
                admitted += 1;
            }
        }
    }
    assert!(decode_refusals > 0 && validation_refusals > 0 && admitted > 0);
}

#[test]
fn preserves_tap_order_and_initial_positive_zero() {
    let lowered = build(
        [1, 2, 2, 1],
        [2, 2],
        [1, 1],
        &[1.0; 4],
        &[1.0],
        Resources::default(),
    )
    .unwrap();
    assert_eq!(
        native(&lowered.graph, &[1e20, 1.0, -1e20, 0.0]),
        wire(&[1.0])
    );
    let single = build(
        [1; 4],
        [1; 2],
        [u32::MAX; 2],
        &[1.0],
        &[-0.0],
        Resources::default(),
    )
    .unwrap();
    assert_eq!(native(&single.graph, &[-0.0]), wire(&[0.0]));
    assert_eq!(
        native(&single.graph, &[f32::INFINITY]),
        wire(&[f32::INFINITY])
    );
    let overflow = build([1; 4], [1; 2], [1; 2], &[2.0], &[0.0], Resources::default()).unwrap();
    assert_eq!(native(&overflow.graph, &[f32::MAX]), wire(&[f32::INFINITY]));
}

#[test]
fn bounded_shape_sweep_matches_independent_scalar_and_exact_resource_table() {
    for case in 0..64 {
        let height = case % 5 + 1;
        let width = case / 5 % 6 + 1;
        let dims = [case % 2 + 1, height, width, (case * 7) % 4 + 1];
        let taps = [(case * 13) % height + 1, (case * 17) % width + 1];
        let stride = [case % 4 + 1, case / 3 % 5 + 1];
        let input = generated(dims.into_iter().product(), case);
        let weights = generated(taps.into_iter().product::<u32>() * dims[3], case + 17);
        let bias = generated(dims[3], case + 3);
        let lowered = build(dims, taps, stride, &weights, &bias, Resources::default()).unwrap();
        check_resource_table(&lowered.graph, lowered.resources);
        assert_eq!(
            native(&lowered.graph, &input),
            scalar(dims, taps, stride, &input, &weights, &bias),
            "shape case {case}"
        );
    }
}

#[test]
fn admission_counts_and_limits_before_inspecting_coefficients() {
    for (resource, cap, required) in [
        (
            Resource::Ops,
            Resources {
                ops: EXACT.ops - 1,
                ..EXACT
            },
            EXACT.ops,
        ),
        (
            Resource::LogicalTensorBytes,
            Resources {
                logical_tensor_bytes: EXACT.logical_tensor_bytes - 1,
                ..EXACT
            },
            EXACT.logical_tensor_bytes,
        ),
        (
            Resource::Products,
            Resources {
                products: EXACT.products - 1,
                ..EXACT
            },
            EXACT.products,
        ),
    ] {
        assert_eq!(
            build(INPUT, KERNEL, STRIDE, &[], &[], cap),
            Err(Error::LimitExceeded {
                resource,
                required,
                limit: required - 1
            })
        );
    }
    // The resource model admits higher than default budgets, and can ask
    // for an independently checkable weight length without building a graph.
    let wide = [1, 12_000, 1, 1];
    let tall_kernel = [12_000, 1];
    let default = Resources::default();
    let expanded = Resources {
        ops: 100_000,
        ..default
    };
    assert!(matches!(
        build(wide, tall_kernel, [1, 1], &[], &[], default),
        Err(Error::LimitExceeded {
            resource: Resource::Ops,
            ..
        })
    ));
    assert_eq!(
        build(wide, tall_kernel, [1, 1], &[], &[], expanded),
        Err(Error::WeightLength {
            expected: 12_000,
            actual: 0
        })
    );
}

#[test]
fn hostile_geometry_and_arithmetic_refuse_without_building() {
    for (input_nhwc, kernel_hw, stride_hw) in [
        ([0, 1, 1, 1], [1; 2], [1; 2]),
        ([1; 4], [0, 1], [1; 2]),
        ([1; 4], [1; 2], [0, 1]),
        ([1; 4], [1, 2], [1; 2]),
    ] {
        assert_eq!(
            build(input_nhwc, kernel_hw, stride_hw, &[], &[], UNRESTRICTED),
            Err(Error::InvalidGeometry {
                input_nhwc,
                kernel_hw,
                stride_hw
            })
        );
    }
    let max = u32::MAX;
    assert_eq!(
        build([1, max, max, 1], [max; 2], [1; 2], &[], &[], UNRESTRICTED),
        Err(Error::ArithmeticOverflow(Resource::Ops))
    );
    assert_eq!(
        build([max, max, 2, 1], [1; 2], [1; 2], &[], &[], UNRESTRICTED),
        Err(Error::ArithmeticOverflow(Resource::LogicalTensorBytes))
    );
    assert_eq!(
        build(
            [1, 1, max, max / 8],
            [1, max / 2],
            [1; 2],
            &[],
            &[],
            UNRESTRICTED
        ),
        Err(Error::ArithmeticOverflow(Resource::Products))
    );
    assert!(matches!(
        build(
            [1, 1, 1_000_000_000, 1],
            [1, 1_000_000_000],
            [1; 2],
            &[],
            &[],
            UNRESTRICTED
        ),
        Err(Error::RepresentationLimit { .. })
    ));
}

#[test]
fn coefficient_shape_and_finiteness_are_checked() {
    let wrong = build(INPUT, KERNEL, STRIDE, &[0.0; 18], &[0.0; 2], EXACT);
    assert_eq!(
        wrong,
        Err(Error::BiasLength {
            expected: 3,
            actual: 2
        })
    );
    let mut weights = [0.0; 18];
    let wrong = build(INPUT, KERNEL, STRIDE, &weights[..17], &[0.0; 3], EXACT);
    assert_eq!(
        wrong,
        Err(Error::WeightLength {
            expected: 18,
            actual: 17
        })
    );
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        weights[17] = value;
        assert_eq!(
            build(INPUT, KERNEL, STRIDE, &weights, &[0.0; 3], EXACT),
            Err(Error::NonfiniteWeight { index: 17 })
        );
        assert_eq!(
            build(INPUT, KERNEL, STRIDE, &[0.0; 18], &[0.0, value, 0.0], EXACT),
            Err(Error::NonfiniteBias { index: 1 })
        );
    }
}
