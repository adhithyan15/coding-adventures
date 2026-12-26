## [Unreleased] — no entry can be wedged

### Fixed

- `NotStarted` never ended an entry: after 255 attempts `begin` answered `Full`
  for ever and `resolve` refused it. It now counts toward `max_attempts` and the
  last one ends `Dead`.
- A re-armed entry that nothing would redeliver could never be removed.
  `resolve` now takes `Confirm` and `Abandon` there too.
- `Retry` of attempt 255, which could never begin, is now `NotAllowed`.

### Added

- Its own spec, DQ05.
