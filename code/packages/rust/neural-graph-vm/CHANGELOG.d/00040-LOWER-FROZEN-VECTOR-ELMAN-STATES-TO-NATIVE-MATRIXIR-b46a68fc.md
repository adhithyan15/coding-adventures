## Lower frozen vector Elman states to native MatrixIR

- Accept typed, bounded F32 input weights, source-by-destination recurrent weights,
  and biases for a fixed-step tanh cell.
- Bind time-ordered sample columns and expose every post-step state.
- Include independent numerical, history, transpose, and resource-limit controls.
