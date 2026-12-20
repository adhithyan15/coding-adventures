## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Every BUILD front now runs the monkey-patch policy
  scoped to this package, and the harness CI-S16 allowlist entry
  is deleted. Two hand-written expected-panic probes
  (`tests/fuzz_targets.rs`, `tests/runtime_capability.rs`) keep
  their tracked entries for now. Verdicts and TAP output are
  unchanged.
