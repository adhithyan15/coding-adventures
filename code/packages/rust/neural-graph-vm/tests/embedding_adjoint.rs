use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Op, Shape};
use neural_graph_vm::embedding_adjoint::{
    build_embedding_adjoint_graph, encode_embedding_adjoint_inputs, EmbeddingAdjointError as Error,
    EmbeddingAdjointShape,
};

#[test]
fn named_graph_uses_existing_ops_and_row_major_bindings() {
    let shape = EmbeddingAdjointShape::new(8, 3, 8, 4).unwrap();
    let lowered = build_embedding_adjoint_graph(shape).unwrap();
    let graph = lowered.graph;
    assert_eq!(
        graph
            .inputs
            .iter()
            .map(|tensor| tensor.id)
            .collect::<Vec<_>>(),
        [lowered.token_one_hot, lowered.feature_adjoints]
    );
    assert_eq!(
        graph.outputs,
        [lowered.token_adjoints, lowered.position_adjoints]
    );
    for (id, dimensions) in [
        (lowered.token_one_hot, &[24, 8][..]),
        (lowered.feature_adjoints, &[24, 4][..]),
        (lowered.token_adjoints, &[8, 4][..]),
        (lowered.position_adjoints, &[8, 3, 4][..]),
    ] {
        let tensor = graph.tensor(id).unwrap();
        assert_eq!(tensor.dtype, DType::F32);
        assert_eq!(tensor.shape, Shape::from(dimensions));
    }
    assert!(matches!(
        graph.ops.as_slice(),
        [Op::Transpose { .. }, Op::MatMul { .. }, Op::Reshape { .. }]
    ));
}

#[test]
fn cpu_accumulates_repeated_ids_across_examples_and_copies_positions() {
    let shape = EmbeddingAdjointShape::new(2, 3, 4, 2).unwrap();
    let ids = [2, 0, 2, 2, 0, 3];
    let dy = [
        3.0,
        -4.0,
        -0.0,
        2.0,
        2.0,
        1.0,
        -4.0,
        3.0,
        5.0,
        0.0,
        -64.0,
        f32::from_bits(1),
    ];
    let input = encode_embedding_adjoint_inputs(shape, &ids, &dy).unwrap();
    let lowered = build_embedding_adjoint_graph(shape).unwrap();
    let [hot, source] = input.input_bytes();
    assert_eq!(
        hot[..16]
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect::<Vec<_>>(),
        [0.0, 0.0, 1.0, 0.0]
    );
    let results = run_graph_on_cpu(&lowered.graph, &[hot.to_vec(), source.to_vec()]).unwrap();
    let observed = input.decode_outputs([&results[0], &results[1]]).unwrap();
    assert_eq!(&observed.token[..7], &[5.0, 2.0, 0.0, 0.0, 1.0, 0.0, -64.0]);
    assert_eq!(
        observed
            .position
            .iter()
            .map(|f| f.to_bits())
            .collect::<Vec<_>>(),
        dy.map(f32::to_bits)
    );
}

#[test]
fn rejects_invalid_shapes_ids_and_f32_inputs_before_encoding() {
    let shape = EmbeddingAdjointShape::new(1, 1, 2, 2).unwrap();
    for dimensions in [
        (0, 1, 1, 1),
        (9, 1, 1, 1),
        (1, 0, 1, 1),
        (1, 4, 1, 1),
        (1, 1, 0, 1),
        (1, 1, 9, 1),
        (1, 1, 1, 0),
        (1, 1, 1, 5),
        (u32::MAX, 3, 8, 4),
    ] {
        assert_eq!(
            EmbeddingAdjointShape::new(dimensions.0, dimensions.1, dimensions.2, dimensions.3),
            Err(Error::ShapeOutsidePortableProfile)
        );
    }
    assert_eq!(
        encode_embedding_adjoint_inputs(shape, &[], &[0.0, 0.0]),
        Err(Error::TokenCount)
    );
    assert_eq!(
        encode_embedding_adjoint_inputs(shape, &[0], &[0.0]),
        Err(Error::FeatureCount)
    );
    assert_eq!(
        encode_embedding_adjoint_inputs(shape, &[2], &[0.0, 0.0]),
        Err(Error::TokenOutOfRange)
    );
    for value in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, -64.125, 64.125] {
        assert_eq!(
            encode_embedding_adjoint_inputs(shape, &[1], &[0.0, value]),
            Err(Error::FeatureOutOfRange)
        );
    }
    assert!(encode_embedding_adjoint_inputs(shape, &[1], &[-64.0, 64.0]).is_ok());
}

#[test]
fn rejects_late_malformed_readbacks_atomically_and_allows_exact_retry() {
    let shape = EmbeddingAdjointShape::new(1, 1, 1, 2).unwrap();
    let input = encode_embedding_adjoint_inputs(shape, &[0], &[64.0, -0.0]).unwrap();
    let [_, dy] = input.input_bytes();
    let initial = input.decode_outputs([dy, dy]).unwrap();
    assert_eq!(
        input.decode_outputs([dy, &dy[..7]]),
        Err(Error::OutputLength)
    );
    assert_eq!(
        input.decode_outputs([&dy[..7], dy]),
        Err(Error::OutputLength)
    );
    let mut changed_word = dy.to_vec();
    changed_word[7] = 0;
    assert_eq!(
        input.decode_outputs([dy, &changed_word]),
        Err(Error::PositionAdjointMismatch)
    );
    for value in [f32::NAN, f32::INFINITY, 65.0] {
        changed_word[..4].copy_from_slice(&value.to_le_bytes());
        assert_eq!(
            input.decode_outputs([&changed_word, dy]),
            Err(Error::TokenAdjointOutOfRange)
        );
    }
    let repeated = input.decode_outputs([dy, dy]).unwrap();
    assert_eq!(initial, repeated);
    assert_eq!(repeated.position[1].to_bits(), (-0.0_f32).to_bits());
}
