# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.

The [batched causal attention lowerer](../../../specs/NN-native-batched-causal-attention.md)
produces native F32 context tensors from queries, keys and values. Supply
each sequence's static valid length to make its padded queries return zero.
