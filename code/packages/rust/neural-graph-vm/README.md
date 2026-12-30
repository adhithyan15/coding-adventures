# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
directed graph interface.

The [tiny decoder lowerer](../../../specs/NN-native-tiny-decoder.md) builds a
fixed three-token F32 causal block and returns input and logit tensor bindings
for a caller-selected CPU or Metal executor.

Scalar graph nodes and edges carry string IDs and property bags from the
`multi-directed-graph` substrate.
