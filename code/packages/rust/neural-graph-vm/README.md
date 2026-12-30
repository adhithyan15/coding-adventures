# neural-graph-vm

Rust scalar compiler and reference runner for NN02 neural graph bytecode.

The compiler consumes neural-network models backed by the generic
`multi-directed-graph` substrate.

The [bounded native F32 LSTM](../../../specs/NN-native-vector-lstm.md)
lowers frozen coefficients into MatrixIR. Use `build_lstm_forward_graph`
for a zero start or `build_lstm_continuation_graph` for a chunk that
takes the caller's raw cell and exposed hidden state. The continuation
descriptor validates the two state inputs and exposes `next_cell` and
`next_hidden` for the next chunk.
