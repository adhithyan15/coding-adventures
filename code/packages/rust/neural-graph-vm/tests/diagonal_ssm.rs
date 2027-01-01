use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Op, Shape, TensorId};
use neural_graph_vm::diagonal_ssm::{
    build_diagonal_ssm_graph, DiagonalSsmChunk as Chunk, DiagonalSsmError as Error,
    DiagonalSsmGraph, DiagonalSsmParameters as Parameters, BATCH_ROWS,
};

fn predict(graph: &DiagonalSsmGraph, values: &[Vec<u8>]) -> [Vec<u8>; 2] {
    run_graph_on_cpu(&graph.graph, values)
        .unwrap()
        .try_into()
        .unwrap()
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    let (words, trailing) = bytes.as_chunks::<4>();
    assert!(trailing.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

#[test]
fn graph_exposes_typed_ordered_bindings_and_existing_operations() {
    let p = Parameters::new(&[0.5, -0.625], &[1.0, -1.0], 0.25).unwrap();
    for (chunk, steps) in [(Chunk::One, 1), (Chunk::Four, 4), (Chunk::Eight, 8)] {
        let lowered = build_diagonal_ssm_graph(&p, chunk).unwrap();
        assert_eq!(chunk.steps(), steps);
        let graph = &lowered.graph;
        assert_eq!(lowered.samples.len(), steps);
        let expected: Vec<_> = std::iter::once(lowered.initial_carry)
            .chain(lowered.samples.iter().copied())
            .collect();
        assert_eq!(
            graph.inputs.iter().map(|x| x.id).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(graph.outputs, [lowered.final_carry, lowered.prediction]);
        assert!(graph
            .inputs
            .iter()
            .all(|x| x.dtype == DType::F32 && x.shape == Shape::from(&[8, 2])));
        let outputs: [(TensorId, [u32; 2]); 2] =
            [(lowered.final_carry, [8, 2]), (lowered.prediction, [8, 1])];
        for (id, shape) in outputs {
            assert_eq!(graph.tensor(id).unwrap().shape, Shape::from(&shape));
            assert_eq!(graph.tensor(id).unwrap().dtype, DType::F32);
        }
        assert_eq!(graph.constants.len(), 4);
        assert!(graph.ops[..4]
            .iter()
            .all(|op| matches!(op, Op::Const { .. })));
        let math = &graph.ops[4..];
        assert_eq!(math.len(), 3 * steps + 2);
        for operations in math[..3 * steps].as_chunks::<3>().0 {
            assert!(matches!(
                operations,
                [Op::Mul { .. }, Op::Mul { .. }, Op::Add { .. }]
            ));
        }
        assert!(matches!(
            &math[3 * steps..],
            [Op::MatMul { .. }, Op::Add { .. }]
        ));
        graph.validate().unwrap();
    }
}

#[test]
fn coefficient_and_input_admission_rejects_lengths_and_nonfinite_values() {
    assert_eq!(Parameters::new(&[], &[], 0.0), Err(Error::CoefficientWidth));
    assert_eq!(
        Parameters::new(&[0.0; 4], &[0.0; 4], 0.0),
        Err(Error::CoefficientWidth)
    );
    assert_eq!(
        Parameters::new(&[0.0; 2], &[0.0], 0.0),
        Err(Error::CoefficientWidth)
    );
    for error in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            Parameters::new(&[error], &[1.0], 0.0),
            Err(Error::DecayOutsideProfile)
        );
        assert_eq!(
            Parameters::new(&[0.5], &[error], 0.0),
            Err(Error::ReadoutOutsideProfile)
        );
        assert_eq!(
            Parameters::new(&[0.5], &[0.5], error),
            Err(Error::ReadoutOutsideProfile)
        );
    }
    assert_eq!(
        Parameters::new(&[0.875_f32.next_up()], &[1.0], 0.0),
        Err(Error::DecayOutsideProfile)
    );
    assert_eq!(
        Parameters::new(&[(-0.875_f32).next_down()], &[1.0], 0.0),
        Err(Error::DecayOutsideProfile)
    );
    assert_eq!(
        Parameters::new(&[-0.875], &[16.0_f32.next_up()], 0.0),
        Err(Error::ReadoutOutsideProfile)
    );
    assert_eq!(
        Parameters::new(&[-0.875], &[16.0], (-16.0_f32).next_down()),
        Err(Error::ReadoutOutsideProfile)
    );
    let p = Parameters::new(&[-0.875, 0.875], &[-16.0, 16.0], -16.0).unwrap();
    assert_eq!(p.width(), 2);
    assert_eq!(p.encode_rows(&[0.0; 15]), Err(Error::BindingLength));
    assert_eq!(p.encode_rows(&[0.0; 17]), Err(Error::BindingLength));
    for value in [
        f32::NAN,
        f32::INFINITY,
        1.0_f32.next_up(),
        (-1.0_f32).next_down(),
    ] {
        let mut input = [0.0; 16];
        input[15] = value;
        assert_eq!(p.encode_rows(&input), Err(Error::BindingOutsideProfile));
    }
    let mut input = [-0.0_f32; 16];
    input[0] = f32::from_bits(1);
    input[7] = -1.0;
    let result = floats(&p.encode_rows(&input).unwrap());
    assert!(result
        .iter()
        .zip(input)
        .all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn cap_is_reachable_and_padding_is_independent() {
    let p = Parameters::new(&[0.875; 3], &[16.0; 3], 16.0).unwrap();
    let mut real_and_padding = [0.0; 24];
    real_and_padding[..3].fill(1.0);
    let encoded = p.encode_rows(&real_and_padding).unwrap();
    let graph = build_diagonal_ssm_graph(&p, Chunk::Eight).unwrap();
    let [carry, prediction] = predict(&graph, &vec![encoded; 9]);
    assert_eq!(floats(&carry), real_and_padding);
    assert_eq!(
        floats(&prediction),
        [64.0, 16.0, 16.0, 16.0, 16.0, 16.0, 16.0, 16.0]
    );
}

fn word(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / 8_388_608.0 - 1.0
}

#[test]
fn randomized_partitions_keep_rounding_order_and_match_scalar_f64() {
    let mut seed = 38_441u32;
    for width in 1..=3 {
        for _ in 0..24 {
            let decay: Vec<_> = (0..width).map(|_| word(&mut seed) * 0.875).collect();
            let readout: Vec<_> = (0..width).map(|_| word(&mut seed) * 16.0).collect();
            let bias = word(&mut seed) * 16.0;
            let p = Parameters::new(&decay, &readout, bias).unwrap();
            let initial: Vec<_> = (0..width * BATCH_ROWS).map(|_| word(&mut seed)).collect();
            let inputs: Vec<Vec<f32>> = (0..8)
                .map(|_| (0..width * BATCH_ROWS).map(|_| word(&mut seed)).collect())
                .collect();
            let x: Vec<_> = inputs
                .iter()
                .map(|row| p.encode_rows(row).unwrap())
                .collect();
            let carry = p.encode_rows(&initial).unwrap();
            let mut full = vec![carry.clone()];
            full.extend_from_slice(&x);
            let all = predict(&build_diagonal_ssm_graph(&p, Chunk::Eight).unwrap(), &full);
            for (graph_size, step) in [(Chunk::One, 1), (Chunk::Four, 4)] {
                let graph = build_diagonal_ssm_graph(&p, graph_size).unwrap();
                let mut run = [carry.clone(), vec![]];
                for segment in x.chunks_exact(step) {
                    let mut init_and_rows = vec![run[0].clone()];
                    init_and_rows.extend_from_slice(segment);
                    run = predict(&graph, &init_and_rows);
                }
                assert_eq!(all, run);
            }
            let mut expected: Vec<_> = initial.iter().copied().map(f64::from).collect();
            for row in inputs {
                for (i, value) in row.into_iter().enumerate() {
                    expected[i] =
                        expected[i] * f64::from(decay[i % width]) + f64::from(value) / 8.0;
                }
            }
            assert!(floats(&all[0])
                .iter()
                .zip(&expected)
                .all(|(a, b)| (f64::from(*a) - b).abs() < 3e-7));
            let y: Vec<_> = expected
                .chunks_exact(width)
                .map(|lane| {
                    lane.iter()
                        .zip(&readout)
                        .fold(f64::from(bias), |sum, (h, w)| sum + h * f64::from(*w))
                })
                .collect();
            assert!(floats(&all[1])
                .iter()
                .zip(y)
                .all(|(a, b)| (f64::from(*a) - b).abs() < 1e-5));
        }
    }
}

#[test]
fn errors_identify_the_failed_profile_constraint() {
    for (error, detail) in [
        (Error::CoefficientWidth, "widths must agree"),
        (Error::DecayOutsideProfile, "[-0.875, 0.875]"),
        (Error::ReadoutOutsideProfile, "[-16, 16]"),
        (Error::BindingLength, "eight rows"),
        (Error::BindingOutsideProfile, "[-1, 1]"),
    ] {
        assert!(error.to_string().contains(detail));
    }
}
