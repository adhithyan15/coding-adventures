# Two-layer network

`TwoLayerNetwork` provides a list-based CPU implementation of forward
propagation and full-batch gradient descent for one hidden layer. Layers
support sigmoid and linear activations.

Run the package tests from this directory with `cabal test`. The
`two-layer-network-cold-start` suite trains a 2 → 4 → 1 network with a
sigmoid hidden layer and a linear output. The training set is a 9 × 9 grid
with labels `x * y`. The held-out set is the 8 × 8 grid of cell midpoints.
The model receives `x` and `y`, and one control fits the explicit `x * y`
feature from the same training labels. The suite also scores a raw-feature
affine fit and checks that splitting training at update 1,024 yields the
same checkpoint as uninterrupted training.

To run the proof directly or export results for another NN37 dense
checkpoint consumer:

```sh
cabal build test:two-layer-network-cold-start
binary="$(cabal list-bin test:two-layer-network-cold-start)"
"$binary"
"$binary" --checkpoint 1024 > step-1024.json
"$binary" --checkpoint 1025 > step-1025.json
"$binary" --checkpoint 2048 > step-2048.json
"$binary" --predictions > predictions.json
```

The checkpoint contains the step and trained parameters. For a next-update
comparison, use both raw features in ascending `x` order and then ascending
`y` order, on the inclusive grid from −1 to 1 with step 0.25. Use product
labels and learning rate 0.5. The prediction output follows the same
lexicographic order on the cell midpoints.
