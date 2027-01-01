### Fix DeclareFn sort-env poisoning and expose certified UNSAT proofs (VER39)

- `DeclareFn` now records function signatures in a dedicated table instead of inserting `Sort::Uninterpreted` into `Engine::sort_env`, preventing unused function declarations from poisoning `CheckSat`.
- `VmOutput` now records `unsat_certificates` (`last_unsat_certificate()`), `Vm::reset()` clears `options`, `Vm::option()` exposes configured options, and `ProgramBuilder::try_build` validates program invariants.
