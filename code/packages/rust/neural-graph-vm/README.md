# neural-graph-vm

## Frozen motif CNN

Build a typed one-channel classifier with the `motif_cnn` module. The
lowering uses F32 MatrixIR for valid stride-one filtering, global max
pooling, tanh and a sigmoid binary head. Choose direct input or explicit
row centering. The graph accepts one row-major `[batch, width]` tensor
and returns one `[batch, 1]` tensor of probabilities.

```rust
use matrix_ir::Shape;
use neural_graph_vm::motif_cnn::{
    build_motif_cnn_graph, MotifFilter, RowPreprocessing,
};

let filters = [MotifFilter {
    taps: &[0.5, -0.25],
    bias: 0.125,
    head_weight: 0.75,
}];
let graph = build_motif_cnn_graph(
    &Shape::from(&[2, 5]), &filters, 0.0, RowPreprocessing::Center,
).unwrap();
assert_eq!(graph.tensor(graph.outputs[0]).unwrap().shape.dims, [2, 1]);
```

Supply finite input samples and choose the executor at the call site.
The [motif CNN specification](../../../specs/NN-native-motif-cnn.md)
defines the coefficient layout, computation and resource limits.

## Scalar graph bytecode

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
