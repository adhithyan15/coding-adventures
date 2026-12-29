## Unreleased: connect smoke fails on a refusal

### Fixed

- `connect(..., smoke=True)` raises `BoardError` when the board answers a
  smoke step with an error, naming the step and the board's error. It used to
  return a connection (issue #24268). A reply of the wrong kind fails it too.

### Added

- `BoardError`, `ProtocolResult.refused` and
  `SessionResult.raise_for_errors()`. `smoke()` still returns the replies
  without judging them.
