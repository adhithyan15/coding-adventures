# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.

[Spatial Conv2D adjoints](../../../specs/NN-native-spatial-conv2d-adjoints.md)
lower the 5×5 reference layer's input, kernel, and bias gradients to F32
MatrixIR. Use `conv2d_adjoints::build_conv2d_adjoints_graph` with a batch
size and kernel, then supply the image and output gradient through
`encode_conv2d_adjoint_inputs`. The graph returns the three derivatives
through its named tensor bindings.
