## [Unreleased] - UI97 parity corpus case names

### Changed

- `tests/ui97_parity.rs` pins every corpus case by name and by outcome
  (accepted or refused), so a same-count rename or swap now fails.
