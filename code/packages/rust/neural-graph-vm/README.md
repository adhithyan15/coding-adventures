# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The [valid spatial convolution lowerer](../../../specs/NN-native-spatial-conv2d.md)
uses a frozen kernel to produce NHWC feature maps on CPU or Metal.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
