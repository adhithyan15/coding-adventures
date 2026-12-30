### Resume native LSTM from caller state

- Add [explicit native LSTM continuation](../../../../specs/NN-native-vector-lstm.md) with checked initial cell and hidden inputs and named final state bindings.
- Reuse the existing frozen recurrence and keep the zero-state graph and bounded chunk sizes.
- Verify exact CPU chunk joins, state encoding and admission, row isolation, and the binary32 cell bound.
