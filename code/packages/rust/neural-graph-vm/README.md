# neural-graph-vm #

The [native GRU](../../../specs/NN-native-vector-gru.md) lowers a frozen
scalar-input, vector-state cell with reset-before and the NN11 update
convention. It returns one F32 state matrix per step.

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
