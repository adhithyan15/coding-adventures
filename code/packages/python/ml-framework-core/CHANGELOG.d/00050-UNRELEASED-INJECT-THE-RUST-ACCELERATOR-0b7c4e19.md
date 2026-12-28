## Unreleased — inject the Rust accelerator

### Changed

- Rust dispatch is decided by a `RustAccel(extension | None)` object instead of the module flag `_RUST_AVAILABLE`. `Function.apply(..., accel=...)` selects it, backward uses the same one, and `DEFAULT_ACCEL` is the package default. The private `_rust_backend` helper functions are now `RustAccel` methods (CI-S16, #22857).
- `Tensor.from_numpy` and `Tensor.to_numpy` accept an `import_numpy` parameter.
- Skipped tests are printed and counted by the test runner instead of reported as `ok`.
- `scripts/benchmark_mx10.py` takes the accelerator as a parameter.

### Fixed

- With the Rust extension installed, reduce-all `sum`/`mean` backward on a tensor of rank 2 or more and at least 100,000 cells raised `InvalidBroadcast`.
- With the Rust extension installed, division backward at that size raised `TensorIdMismatch`.
