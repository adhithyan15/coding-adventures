## [Unreleased] - panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude. This package
  never had a CI-S16 allowlist entry (a seed gap), so no entry or cap
  changes; all three BUILD fronts now run the monkey-patch policy scoped
  to this package to keep it finding-free (issue #21974). Verdicts and
  TAP output are unchanged.

