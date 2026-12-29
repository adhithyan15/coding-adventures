## Unreleased — the native extension builds against BVM22 again

BVM22 added release methods to `BoardHal` and three runtime error kinds.
This package's NIF is its own workspace, so no Rust build compiled it, and
it stopped building once the two lines of work met.

- The recording HAL implements the release contract. It drives GPIO only, so
  there is nothing else to release, and no bus takes a pin. `fault_stop`
  closes the open pins, lowest token first.
- Background-run errors can also be `:entry_depth_mismatch`,
  `:cleanup_failed` or `:cleanup_pending`.
- A run that ends releases what it left open, so `events` gains
  `{:gpio_close, pin}` for those pins.
- A background run's first slice runs to the first backward jump, and a
  foreground budget is checked there too. Tests that leave a fault for
  `Sim.poll/2` now put a one-lap loop in front of it.
