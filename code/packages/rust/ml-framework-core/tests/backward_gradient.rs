use ml_framework_core::{Tensor, TensorError};

#[test]
fn wrong_gradient_length_preserves_leaf_accumulation() {
    let leaf = Tensor::from_slice(&[3.0, 4.0], &[2], true, "cpu");
    leaf.backward(Some(vec![2.0, 5.0])).unwrap();

    for gradient in [vec![], vec![9.0], vec![9.0, 8.0, 7.0]] {
        assert!(matches!(
            leaf.backward(Some(gradient)),
            Err(TensorError::ShapeMismatch(_))
        ));
        assert_eq!(leaf.grad_data(), Some(vec![2.0, 5.0]));
    }

    leaf.backward(Some(vec![1.0, -2.0])).unwrap();
    assert_eq!(leaf.grad_data(), Some(vec![3.0, 3.0]));
}

#[test]
fn matrix_product_rejects_short_gradient_before_indexing_it() {
    let input = Tensor::from_slice(&[1.0, 2.0, 3.0, 4.0], &[2, 2], true, "cpu");
    let weights = Tensor::from_slice(&[2.0, 3.0, 5.0, 7.0], &[2, 2], true, "cpu");
    let output = input.matmul(&weights);

    assert!(matches!(
        output.backward(Some(vec![1.0, 2.0, 3.0])),
        Err(TensorError::ShapeMismatch(_))
    ));
    assert_eq!(input.grad_data(), None);
    assert_eq!(weights.grad_data(), None);

    // With G as the supplied gradient, dX = G Wᵀ and dW = Xᵀ G.
    output.backward(Some(vec![1.0, -2.0, 0.5, 4.0])).unwrap();
    assert_eq!(input.grad_data(), Some(vec![-4.0, -9.0, 13.0, 30.5]));
    assert_eq!(weights.grad_data(), Some(vec![2.5, 10.0, 4.0, 12.0]));
}

#[test]
fn scalar_seed_and_error_precedence_are_preserved() {
    let input = Tensor::from_slice(&[3.0, 4.0], &[2], true, "cpu");
    let scalar = input.sum(None, false);
    assert!(matches!(
        scalar.backward(Some(vec![])),
        Err(TensorError::ShapeMismatch(_))
    ));
    assert!(matches!(
        input.backward(None),
        Err(TensorError::NonScalarBackward(_))
    ));
    assert!(matches!(
        scalar.detach().backward(Some(vec![])),
        Err(TensorError::NoGrad(_))
    ));
    assert_eq!(input.grad_data(), None);

    scalar.backward(None).unwrap();
    scalar.backward(Some(vec![2.0])).unwrap();
    assert_eq!(input.grad_data(), Some(vec![3.0, 3.0]));
}
