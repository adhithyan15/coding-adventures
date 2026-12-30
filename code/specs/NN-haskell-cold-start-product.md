# Haskell cold-start training on a product target

Add an executable CPU training proof to the Haskell `two-layer-network`
package. It uses the public `trainOneEpoch` and `forward` functions to fit
`y = x₁ × x₂` from a deterministic cold start.

## Fixture and acceptance

- Training uses the 81 lexicographically ordered grid pairs with each feature
  drawn from `{-4/4, -3/4, …, 4/4}`. Evaluation uses the 64 cell midpoints
  in the same order. The two input sets are disjoint.
- The network sees the two raw features. It has four sigmoid hidden units
  and a linear scalar output. Seed 7 initializes the weights in `[-2, 2)`
  using a wrapping unsigned 64-bit linear congruential generator. Biases
  start at zero. Train with 2,048 full-batch SGD updates at learning rate 0.5.
- Report held-out mean squared error for the initial and trained network,
  the least-squares affine fit on the raw training features, and a linear
  fit on the explicit product feature. The trained network must beat its
  initial state and the raw affine fit, reach MSE below 0.01, and change all
  17 parameter values. The product-feature fit must reach zero MSE.
- A continuous fit and a fit split at update 1,024 must finish with identical
  parameters. A nonfinite result fails the proof.

The package build runs the proof. The same binary can emit holdout predictions
and the canonical NN37 v1 checkpoint at steps 0, 1,024, 1,025, and 2,048.
A consumer can load the final checkpoint to compare holdout predictions and
load the midpoint to compare the next full-batch update. Checkpoint emission
uses the existing NN37 dense format and the existing feature-by-unit weight
orientation. The proof adds no public library API.
