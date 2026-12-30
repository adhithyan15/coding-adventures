use neural_framework::{Activation, DenseLayer, DenseNetwork};

const NON_SQUARE: &str = r#"{
  "format": "coding-adventures-dense", "version": 1, "step": 17,
  "layers": [
    {
      "activation": "tanh",
      "weights": [[1.0, -2.0, 0.5], [0.25, 1.0, -0.5]],
      "biases": [0.125, -0.25, 0.75]
    },
    {
      "activation": "linear",
      "weights": [[2.0, -1.0], [-0.5, 0.25], [1.5, 0.5]],
      "biases": [-0.25, 0.125]
    }
  ]
}"#;

#[test]
fn keeps_checkpoint_and_emits_non_square_row_major_batches() {
    let model = DenseNetwork::from_json(NON_SQUARE).unwrap();
    let checkpoint = model.to_checkpoint();
    let lowered = model.lower_forward_to_matrix_ir(4).unwrap();
    let graph = &lowered.graph;
    assert_eq!(lowered.checkpoint_step, 17);
    assert_eq!(graph.inputs.len(), 1);
    assert_eq!(graph.inputs[0].id, lowered.input);
    assert_eq!(graph.inputs[0].shape.dims, [4, 2]);
    assert_eq!(graph.outputs, [lowered.output]);
    assert_eq!(graph.tensor(lowered.output).unwrap().shape.dims, [4, 2]);
    assert_eq!(graph.constants.len(), 4);
    assert_eq!(graph.constants[0].tensor.shape.dims, [2, 3]);
    assert_eq!(graph.constants[1].tensor.shape.dims, [1, 3]);
    assert_eq!(graph.constants[2].tensor.shape.dims, [3, 2]);
    assert_eq!(graph.constants[3].tensor.shape.dims, [1, 2]);
    let expected: Vec<u8> = [1.0f32, -2.0, 0.5, 0.25, 1.0, -0.5]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    assert_eq!(graph.constants[0].bytes, expected);
    assert_eq!(model.to_checkpoint(), checkpoint);
    assert!(graph.validate().is_ok());
}

#[test]
fn refuses_invalid_batch_activation_conversion_and_tensor_limits() {
    let model = DenseNetwork::from_json(NON_SQUARE).unwrap();
    assert!(model.lower_forward_to_matrix_ir(0).is_err());
    assert!(model.lower_forward_to_matrix_ir(16_385).is_err());

    for activation in [Activation::Sigmoid, Activation::Relu] {
        let unsupported = DenseNetwork::seeded(&[2, 1], &[activation], 7).unwrap();
        assert!(unsupported.lower_forward_to_matrix_ir(1).is_err());
    }

    let oversized = DenseNetwork::new(vec![DenseLayer {
        weights: vec![vec![1.; 1024]],
        biases: vec![0.; 1024],
        activation: Activation::Linear,
    }])
    .unwrap();
    assert!(oversized.lower_forward_to_matrix_ir(16_384).is_err());

    let overflowing = DenseNetwork::new(vec![DenseLayer {
        weights: vec![vec![f64::MAX]],
        biases: vec![0.0],
        activation: Activation::Linear,
    }])
    .unwrap();
    assert!(overflowing.lower_forward_to_matrix_ir(1).is_err());
}

#[test]
fn bias_follows_reduction_and_tanh_precedes_the_next_layer() {
    use matrix_ir::Op::{Add, Broadcast, Const, MatMul, Tanh};

    let model = DenseNetwork::from_json(NON_SQUARE).unwrap();
    let batch = model.lower_forward_to_matrix_ir(3).unwrap();
    let ops = &batch.graph.ops;
    let [Const { output: w1, .. }, Const { output: b1, .. }, MatMul {
        a: from,
        b: weights,
        output: product,
    }, Broadcast {
        input: bias,
        output: expanded,
        target_shape,
    }, Add {
        lhs: reduced,
        rhs: bias_batch,
        output: affine,
    }, Tanh {
        input: activated,
        output: hidden,
    }, Const { output: w2, .. }, Const { output: b2, .. }, MatMul {
        a: second_input,
        b: second_weights,
        output: second_product,
    }, Broadcast {
        input: second_bias,
        output: second_expanded,
        ..
    }, Add {
        lhs: second_reduced,
        rhs: second_bias_batch,
        output,
    }] = ops.as_slice()
    else {
        panic!("unexpected native dense order: {ops:?}");
    };
    assert_eq!(from, &batch.input);
    assert_eq!(weights, w1);
    assert_eq!(bias, b1);
    assert_eq!(target_shape.dims, [3, 3]);
    assert_eq!(reduced, product);
    assert_eq!(bias_batch, expanded);
    assert_eq!(activated, affine);
    assert_eq!(second_input, hidden);
    assert_eq!(second_weights, w2);
    assert_eq!(second_bias, b2);
    assert_eq!(second_reduced, second_product);
    assert_eq!(second_bias_batch, second_expanded);
    assert_eq!(output, &batch.output);

    let only_row = model.lower_forward_to_matrix_ir(1).unwrap();
    assert!(!only_row
        .graph
        .ops
        .iter()
        .any(|op| matches!(op, Broadcast { .. })));
    let [a, b, c] = [1.875_f64.tanh(), (-5.25_f64).tanh(), 2.25_f64.tanh()];
    let expected = [
        2.0 * a - 0.5 * b + 1.5 * c - 0.25,
        -a + 0.25 * b + 0.5 * c + 0.125,
    ];
    let observed = model.predict(&[vec![2.0, -1.0]]).unwrap();
    assert_eq!(observed[0], expected);
}

#[test]
fn preserves_f32_rounding_and_refuses_aggregate_work() {
    use neural_framework::DenseMatrixError;

    let wider_than_f32 = 1.0 + f64::EPSILON;
    let model = DenseNetwork::new(vec![DenseLayer {
        weights: vec![vec![wider_than_f32]],
        biases: vec![-0.0],
        activation: Activation::Linear,
    }])
    .unwrap();
    let one = model.lower_forward_to_matrix_ir(16_384).unwrap();
    assert_eq!(one.graph.constants[0].bytes, 1.0_f32.to_le_bytes());
    assert_eq!(one.graph.constants[1].bytes, (-0.0_f32).to_le_bytes());
    assert_ne!(model.to_checkpoint().layers[0].weights[0][0], 1.0);
    assert_eq!(
        model.lower_forward_to_matrix_ir(16_385).unwrap_err(),
        DenseMatrixError::BatchRows,
    );

    let aggregate = DenseNetwork::seeded(&[1, 256], &[Activation::Linear], 7).unwrap();
    // The 16 MiB product alone fits, while its broadcast and Add exceed the
    // aggregate bound. Validation happens before constructing tensors.
    assert_eq!(
        aggregate.lower_forward_to_matrix_ir(16_384).unwrap_err(),
        DenseMatrixError::TensorBudget,
    );
    let wide = DenseNetwork::seeded(&[1, 16_385], &[Activation::Linear], 7).unwrap();
    assert_eq!(
        wide.lower_forward_to_matrix_ir(1).unwrap_err(),
        DenseMatrixError::TensorBudget
    );
    let deep = DenseNetwork::seeded(&[1; 66], &[Activation::Tanh; 65], 7).unwrap();
    assert_eq!(
        deep.lower_forward_to_matrix_ir(1).unwrap_err(),
        DenseMatrixError::TensorBudget
    );
    assert!(DenseMatrixError::NonFiniteF32
        .to_string()
        .contains("NonFiniteF32"));
}
