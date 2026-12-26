## [Unreleased] — the test switches are not in a real build

### Changed

- The deliberate-defect switches and the salvaging mutant exist under
  `cfg(test)` only; `tests/no_test_hooks.rs` checks it, also from the
  compiler's dependency file. The empty `default` feature is gone.
