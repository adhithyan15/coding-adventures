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
