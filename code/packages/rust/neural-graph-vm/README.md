# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.

## Frozen gated temporal convolution

`causal_conv1d::build_gated_causal_conv1d_graph` builds an F32 MatrixIR
graph from two causal affine filters, a product gate and a pointwise
readout. Both filter weight banks are oldest tap first. The adapter
`encode_causal_conv1d_inputs` converts batch-major samples into the graph's
chronological input tensors.

```rust
use neural_graph_vm::causal_conv1d::{
    build_gated_causal_conv1d_graph, encode_causal_conv1d_inputs,
    GatedCausalConv1dParameters,
};

let parameters = GatedCausalConv1dParameters {
    input_channels: 1,
    output_channels: 1,
    kernel_size: 2,
    dilation: 1,
    value_weights: &[0.25, 0.5],
    value_biases: &[0.0],
    gate_weights: &[0.5, -0.5],
    gate_biases: &[0.0],
    readout_gains: &[1.0],
    readout_biases: &[0.0],
};
let model = build_gated_causal_conv1d_graph(1, 3, &parameters)?;
let inputs = encode_causal_conv1d_inputs(1, 3, 1, &[0.5, 1.0, -0.5])?;
let outputs = matrix_cpu::run_graph_on_cpu(&model.graph, &inputs)?;
assert_eq!(outputs.len(), 6);
```

The first three outputs are predictions, followed by three sigmoid
gate tensors. Executors can consume the same graph and encoded samples.
See the [gated Conv1D contract](../../../specs/NN-native-product-gated-causal-conv1d.md)
for shapes, resource bounds and arithmetic.
