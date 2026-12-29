## Unreleased — a discarded background run is released first

- BVM22 migration step 1, "Run-time faults and release". A paused background
  run discarded by a new foreground `RUN` or by `STORE_PROGRAM` is released
  before the new run's entry check or the store; if that release fails the
  request is refused with `BoardFault`, "resource cleanup failed", and every
  `RUN` is refused until `STOP` or `RESET_VM` completes it.
- `RUN` passes its keep flag to the runtime for the foreground run and for
  every later background slice, so a fault, a foreground budget stop and a
  halt without keep release inside the runtime. `CleanupFailed` and
  `CleanupPending` map to `BoardFault` "resource cleanup failed".
- Tests: `tests/release_paths.rs` covers the discard by `RUN` and by
  `STORE_PROGRAM`, a failed discard and its retry, a foreground budget stop,
  a halt with and without keep (foreground and in a later background slice),
  a background pause, and a fault on the foreground path, the background
  `RUN`'s own slice and a later slice. Negative controls (store without the
  discard, discard ignoring a failed release, discard without release, keep
  forced on or off for background slices) each fail it.
