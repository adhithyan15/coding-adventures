use matrix_ir::{
    compose_graphs, ComposeError, DType, Graph, GraphBuilder, Op, Shape, Tensor, TensorId,
};

fn constant(b: &mut GraphBuilder, a: f32, c: f32) -> Tensor {
    b.constant(
        DType::F32,
        Shape::from(&[2]),
        [a, c].into_iter().flat_map(f32::to_le_bytes).collect(),
    )
}

fn producer() -> (Graph, TensorId, TensorId) {
    let mut b = GraphBuilder::new();
    let x = b.input(DType::F32, Shape::from(&[2]));
    let offset = constant(&mut b, 2.0, 5.0);
    let y = b.add(&x, &offset);
    b.output(&y);
    (b.build().unwrap(), x.id, y.id)
}

fn consumer() -> Graph {
    let mut b = GraphBuilder::new();
    let activation = b.input(DType::F32, Shape::from(&[2]));
    let weights = constant(&mut b, 3.0, 4.0);
    let residual = b.input(DType::F32, Shape::from(&[2]));
    let z = b.mul(&activation, &weights);
    let result = b.add(&z, &residual);
    b.output(&result);
    b.output(&residual);
    b.output(&result);
    b.build().unwrap()
}

#[test]
fn residual_and_literal_mappings_preserve_order() {
    let (left, x, y) = producer();
    let right = consumer();
    let combined = compose_graphs(&left, &right, &[y, x]).unwrap();
    combined.validate().unwrap();
    assert_eq!(combined.inputs, left.inputs);
    assert_eq!(&combined.ops[..left.ops.len()], &left.ops);
    assert_eq!(combined.constants[0], left.constants[0]);
    assert_eq!(combined.constants[1].bytes, right.constants[0].bytes);
    assert_ne!(
        combined.constants[1].tensor.id,
        right.constants[0].tensor.id
    );
    assert!(matches!(combined.ops[2], Op::Const { constant: 1, .. }));
    assert!(matches!(combined.ops[3], Op::Mul { lhs, .. } if lhs == y));
    assert!(matches!(combined.ops[4], Op::Add { rhs, .. } if rhs == x));
    assert_eq!(
        combined.outputs,
        [combined.ops[4].output(), x, combined.ops[4].output()]
    );
    assert_eq!(Graph::from_bytes(&combined.to_bytes()).unwrap(), combined);
}

#[test]
fn bindings_may_share_one_tensor() {
    let (left, x, _) = producer();
    let joined = compose_graphs(&left, &consumer(), &[x, x]).unwrap();
    assert!(matches!(joined.ops[3], Op::Mul { lhs, .. } if lhs == x));
    assert!(matches!(joined.ops[4], Op::Add { rhs, .. } if rhs == x));
    assert_eq!(joined.outputs[1], x);
}

#[test]
fn rejects_bad_bindings_without_mutating_sources() {
    let (upstream, x, y) = producer();
    let next = consumer();
    let original = (upstream.clone(), next.clone());
    assert!(matches!(
        compose_graphs(&upstream, &next, &[y]),
        Err(ComposeError::BindingCount)
    ));
    assert!(matches!(
        compose_graphs(&upstream, &next, &[y, TensorId(300)]),
        Err(ComposeError::UnknownBinding { input: 1, .. })
    ));
    for (dtype, shape) in [
        (DType::F32, Shape::from(&[1, 2])),
        (DType::I32, Shape::from(&[2])),
    ] {
        let mut b = GraphBuilder::new();
        let input = b.input(dtype, shape);
        b.output(&input);
        let wrong = b.build().unwrap();
        assert!(matches!(
            compose_graphs(&upstream, &wrong, &[x]),
            Err(ComposeError::IncompatibleBinding { input: 0 })
        ));
    }
    assert_eq!((upstream, next), original);
}

#[test]
fn validates_each_source_before_rewriting_ids() {
    let (left, x, y) = producer();
    let right = consumer();
    let mut malformed = right.clone();
    malformed.constants[0].tensor.id = TensorId(u32::MAX);
    assert!(matches!(
        compose_graphs(&left, &malformed, &[y, x]),
        Err(ComposeError::InvalidDownstream)
    ));

    let mut malformed = left.clone();
    malformed.ops.push(malformed.ops[0].clone());
    assert!(matches!(
        compose_graphs(&malformed, &right, &[y, x]),
        Err(ComposeError::InvalidUpstream)
    ));
    let mut malformed = left.clone();
    malformed.outputs.push(TensorId(u32::MAX));
    assert!(matches!(
        compose_graphs(&malformed, &right, &[y, x]),
        Err(ComposeError::InvalidUpstream)
    ));
    let mut malformed = left.clone();
    malformed
        .tensors
        .push(Tensor::new(TensorId(3), DType::F32, Shape::from(&[2])));
    assert!(matches!(
        compose_graphs(&malformed, &right, &[y, x]),
        Err(ComposeError::InvalidUpstream)
    ));
}

#[test]
fn repeated_typed_stages_stay_topological_and_keep_the_residual() {
    let (init, x, y) = producer();
    let next = consumer();
    let mut left = init;
    let mut activation = y;
    for stage in 0..128 {
        let joined = compose_graphs(&left, &next, &[activation, x]).unwrap();
        assert_eq!(joined.inputs, left.inputs);
        assert_eq!(joined.constants.len(), stage + 2);
        assert_eq!(joined.outputs[1], x);
        joined.validate().unwrap();
        activation = joined.outputs[0];
        left = joined;
    }
}
