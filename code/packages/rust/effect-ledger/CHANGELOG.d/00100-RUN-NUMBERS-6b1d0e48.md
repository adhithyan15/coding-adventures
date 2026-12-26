## Run numbers and test-only defects

- A token's run number is the log sequence number of the run's opening record,
  which is never issued twice, so no token survives any salvage.
- The defect switches and the salvaging source exist under `cfg(test)` only;
  the crate has no features. `tests/no_test_hooks.rs` checks both.
