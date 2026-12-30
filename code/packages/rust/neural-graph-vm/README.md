# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.
The [vector Elman lowerer](../../../specs/NN-native-vector-elman.md) accepts
frozen tanh parameters and supplies all chronological F32 states. Pass its
graph and tensor bindings to a CPU or Metal executor.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
