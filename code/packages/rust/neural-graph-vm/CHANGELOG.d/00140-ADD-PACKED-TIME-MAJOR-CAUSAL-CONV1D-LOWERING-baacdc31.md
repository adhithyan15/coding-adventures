### Add packed time-major causal Conv1D lowering

- Add [packed causal Conv1D](../../../../specs/NN-native-packed-causal-conv1d.md) with a batch-major input encoder and a composable time-major MatrixIR layer.
- Apply taps only to reachable rows and copy each untouched prefix with its exact F32 words.
- Pin the packed resource ledger, malformed input behavior and parity with the per-timestep layer.
