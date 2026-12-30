use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape};

#[test]
fn a_direct_literal_is_preloaded_and_needs_no_copy_operation() {
    let mut b = GraphBuilder::new();
    let input = b.input(DType::F32, Shape::from(&[2]));
    let bytes: Vec<_> = [2.0_f32, -4.5]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let multiplier = b.literal(DType::F32, Shape::from(&[2]), bytes.clone());
    let multiplied = b.mul(&input, &multiplier);
    b.output(&multiplier);
    b.output(&multiplied);
    let graph = b.build().unwrap();
    assert_eq!(graph.tensors.len(), 3);
    assert_eq!(graph.constants[0].tensor, multiplier);
    assert_eq!(graph.constants[0].bytes, bytes);
    assert_eq!(graph.outputs, [multiplier.id, multiplied.id]);
    assert_eq!(graph.ops.len(), 1);
    assert!(matches!(graph.ops[0], Op::Mul { rhs, .. } if rhs == multiplier.id));
    assert_eq!(Graph::from_bytes(&graph.to_bytes()).unwrap(), graph);
}

#[test]
fn mixed_literals_preserve_existing_copy_indices() {
    let mut b = GraphBuilder::new();
    let direct = b.literal(
        DType::F64,
        Shape::from(&[]),
        (-0.0_f64).to_le_bytes().into(),
    );
    let existing = b.constant(DType::F64, Shape::from(&[]), 2.25_f64.to_le_bytes().into());
    let last = b.literal(
        DType::F64,
        Shape::from(&[]),
        f64::from_bits(1).to_le_bytes().into(),
    );
    for output in [&direct, &existing, &last] {
        b.output(output);
    }
    let graph = b.build().unwrap();
    assert_eq!(
        graph.ops,
        [Op::Const {
            constant: 1,
            output: existing.id
        }]
    );
    assert_eq!(graph.constants.len(), 3);
    assert_ne!(existing.id, graph.constants[1].tensor.id);
    assert_eq!(graph.constants[0].bytes, (-0.0_f64).to_le_bytes());
    assert_eq!(graph.constants[2].bytes, f64::from_bits(1).to_le_bytes());
    assert_eq!(Graph::from_bytes(&graph.to_bytes()).unwrap(), graph);
}

#[test]
fn unavailable_bytes_leave_the_builder_available_for_retry() {
    let mut b = GraphBuilder::new();
    let input = b.input(DType::U8, Shape::from(&[2]));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        b.literal(DType::U8, Shape::from(&[2]), vec![1]);
    }))
    .is_err());
    let literal = b.literal(DType::U8, Shape::from(&[2]), vec![1, 2]);
    b.output(&literal);
    let graph = b.build().unwrap();
    assert_eq!(literal.id.0, input.id.0 + 1);
    assert_eq!(graph.constants.len(), 1);
    assert_eq!(graph.tensors.len(), 2);
    assert!(graph.ops.is_empty());
}
