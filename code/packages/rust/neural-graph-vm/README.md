# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The [embedding adjoint lowerer](../../../specs/NN-native-embedding-adjoints.md)
returns summed token gradients and direct positional rows for a bounded batch.
The caller uses the input encoder, runs the graph on CPU or Metal, and validates
both readbacks together before passing them to an optimizer.

The compiler consumes neural-network models backed by the generic
directed graph interface.

The [tiny decoder lowerer](../../../specs/NN-native-tiny-decoder.md) builds a
fixed three-token F32 causal block and returns input and logit tensor bindings
for a caller-selected CPU or Metal executor.

Scalar graph nodes and edges carry string IDs and property bags from the
`multi-directed-graph` substrate.
