## Unreleased — Native F32 Slice

- Advertise and dispatch MatrixIR Slice on non-scalar F32 tensors. Copy
  32-bit payloads without floating-point conversion.
- Validate the shape, interval and distinct device-buffer capacities before
  a nonempty dispatch. Empty slices issue no GPU command.
