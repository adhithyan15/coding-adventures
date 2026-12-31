# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
directed graph interface.

The [tiny decoder lowerer](../../../specs/NN-native-tiny-decoder.md) builds a
fixed three-token F32 causal block and returns input and logit tensor bindings
for a caller-selected CPU or Metal executor.

The [batch decoder](../../../specs/NN-native-tiny-decoder-batch.md) adds
`tiny_decoder::build_tiny_decoder_batch_graph` for four or sixteen
independent examples. Call `encode_tiny_decoder_batch_input` with one
12-word feature array per example. The graph reads `[batch, 3, 4]`
chronological features and returns `[batch, 3, 3]` logits. Features,
including any token embeddings, come from the caller.

Scalar graph nodes and edges carry string IDs and property bags from the
`multi-directed-graph` substrate.
