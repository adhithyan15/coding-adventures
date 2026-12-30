### Lower a fixed LSTM cell to native MatrixIR

- Add [bounded F32 LSTM forward lowering](../../../../specs/NN-native-vector-lstm.md) with per-step cell and hidden readback.
- Keep raw cell memory persistent while input and forget gates control writes and retention.
- Test independent forward equations, resource endpoints, and validator-passing gate and memory controls.
