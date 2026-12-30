# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The [scalar Elman readback](../../../specs/NN-native-scalar-elman.md)
accepts frozen tanh cell parameters and emits separate F32 input and
state columns. Its bindings identify the initial state, samples, and
all post-step outputs in chronological order.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
