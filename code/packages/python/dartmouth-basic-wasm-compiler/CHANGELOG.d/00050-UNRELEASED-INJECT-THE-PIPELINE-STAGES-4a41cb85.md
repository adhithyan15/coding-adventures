## Unreleased — inject the pipeline stages

### Changed

- `run_basic()` takes optional `parse`, `compile_wasm`, `encode` and `runtime_factory` stages; fault tests pass failing ones (CI-S16, #22857).

