## Unreleased: panics at the serial NIFs, and no probes in a release (#24263)

- A panic in a serial NIF still answers `{:error, :native_panic}`, and now
  also closes the port it was working on.
- `panic_probe`, `sim_poison_probe` and `serial_panic_arm` are built only
  with the `panic-probe` feature. `BUILD` tests with it, rebuilds without,
  and checks the library.
