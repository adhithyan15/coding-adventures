## Lower a fixed GRU cell to native MatrixIR

- Lower bounded F32 scalar-input vector-state GRU with reset-before and the NN11 update convention.
- Check ordered sample payloads and expose all chronological states.
- Pin native work and storage budgets and verify reset, update, and history controls.
