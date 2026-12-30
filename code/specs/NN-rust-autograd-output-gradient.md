# Rust autograd output gradients

`Tensor::backward` in the Rust `ml-framework-core` package computes a
vector–Jacobian product. For a tensor output, the caller supplies one
gradient entry per output element in row-major order.

- If the output does not require gradients, return `TensorError::NoGrad`.
- If the caller supplies an explicit gradient with the wrong number of
  entries, return `TensorError::ShapeMismatch` before traversing the
  graph or modifying any stored gradient.
- If the caller omits the gradient, use the unit gradient for an output
  with one element. For other outputs return `TensorError::NonScalarBackward`.

A valid call uses the existing reverse-mode rules and adds its
contributions to any gradients already stored on leaf tensors. A caller
can retry a refused call with a correctly sized gradient.

The validation cases include a leaf with accumulated gradients, a
non-scalar matrix product whose adjoint indexes the incoming gradient,
and a one-element reduction. The matrix product's exact numerical oracle
also checks that row-major order and leaf accumulation survive a retry.
