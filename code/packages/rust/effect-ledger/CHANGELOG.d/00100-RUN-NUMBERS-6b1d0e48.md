## Run sequence numbers and test-only defects

- A token carries the log sequence number of its run's opening record.
- The defect switches and the salvaging source exist under `cfg(test)` only;
  the crate has no features. `tests/no_test_hooks.rs` checks both.
