## [Unreleased] — branch tests

### Changed

- The state machine changes messages through two helpers instead of repeating
  the lookup.

### Added

- Tests for refused replay records, the torn hold's exact reach, a lapse on an
  expired message, and the space checks at their limits.
