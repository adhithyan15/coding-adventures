# neural-graph-vm

The [diagonal state-space builder](../../../specs/NN-native-diagonal-ssm.md)
constructs bounded F32 MatrixIR chunks with explicit carry for native
regression inference.

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.
