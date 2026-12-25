## Unreleased — the emitted code is executed on `aarch64-simulator`

### Added

- `tests/sim`: specialise an `IIRModule`, compile it with this crate, link it
  and run it on the simulator's native profile, on any host (#22980).
- `tests/simulator_conformance.rs`: integer, checked and bitwise arithmetic,
  comparisons, branches, calls, large frames, globals and heap accesses agree
  with `vm-core` on output, trap kind and result.
- `tests/simulator_forms.rs`: every instruction form the back end emits is
  executed or listed as unmodelled (the floating-point forms).
