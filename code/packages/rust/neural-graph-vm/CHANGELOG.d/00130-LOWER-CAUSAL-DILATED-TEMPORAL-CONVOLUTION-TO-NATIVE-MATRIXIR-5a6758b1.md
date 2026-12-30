### Lower causal dilated temporal convolution to native MatrixIR

- Add [bounded F32 causal dilated Conv1D](../../../../specs/NN-native-causal-dilated-conv1d.md) with chronological output and row-major input encoding.
- Preserve oldest-to-current tap order, row isolation, and causal zero padding over native affine operations.
- Verify exact resource ceilings, independent numerical results, and wrong-tap controls.
