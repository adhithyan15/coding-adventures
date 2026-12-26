## [Unreleased]

### Added

- Added the opt-in `DeterministicLink` virtual-time simulator with explicit
  delay, drop, duplication, and reordering scripts, bounded queues, immutable
  traces, and shared language-neutral conformance scenarios. Existing
  `NetworkWire` behavior is unchanged.
- Added seeded reference-oracle, malformed-input, and resource-cap campaigns
  for deterministic link event ordering and atomic state changes.
### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

