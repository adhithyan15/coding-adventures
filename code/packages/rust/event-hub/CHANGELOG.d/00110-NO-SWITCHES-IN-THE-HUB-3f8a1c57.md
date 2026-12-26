### Changed

- The mutant switches are gone from the hub and `Retained`. Release builds no
  longer carry flags or branches that turn a bug back on.
- The properties moved to `tests/properties.rs`; each mutant is a test-local
  wrapper around the public API, and counts as caught only when the property
  reports a counterexample (a panic no longer passes for one).
- `tests/no_test_hooks.rs` fails if a test hook returns to the sources.
