## Unreleased — inject the polynomial bridge

### Changed

- `try_solve_transcendental()` and `try_solve_inequality()` take an optional keyword `bridge` (the new `cas_solve.bridge` contract, `symbolic_vm` by default); tests pass a fake instead of writing into `sys.modules` (CI-S16, #22857).

