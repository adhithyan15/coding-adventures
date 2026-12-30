### Resume native LSTM from caller state

- Add [explicit native LSTM continuation](../../../../specs/NN-native-vector-lstm.md) with checked initial cell and hidden inputs and named final state bindings.
- Reuse the frozen recurrence and bound only the continuation tanh readout argument to keep large finite cells portable on Metal. Preserve the zero-state graph and chunk limits.
- Verify exact CPU chunk joins, state encoding and admission, row isolation, and the binary32 cell bound.
