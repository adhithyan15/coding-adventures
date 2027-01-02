# neural-graph-vm

The [diagonal state-space builder](../../../specs/NN-native-diagonal-ssm.md)
constructs bounded F32 MatrixIR chunks with explicit carry for native
regression inference.

The [depthwise Conv2D builder](../../../specs/NN-native-depthwise-conv2d.md)
accepts a raw NHWC F32 input shape, `[KH,KW,C]` frozen weights, per-channel
bias and positive strides. It checks caller limits on op count, logical
tensor bytes and elementwise product work before constructing the MatrixIR.

```rust
use neural_graph_vm::depthwise_conv2d::{build_depthwise_conv2d, DepthwiseConv2dResources};

let model = build_depthwise_conv2d(
    [1, 8, 8, 2], [2, 3], [2, 1], &[0.125; 12], &[0.0; 2],
    DepthwiseConv2dResources::default(),
).unwrap();
let matrix_ir = model.graph.to_bytes();
```

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
