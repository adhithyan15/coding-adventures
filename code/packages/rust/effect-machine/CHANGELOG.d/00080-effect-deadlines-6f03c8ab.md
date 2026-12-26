### Changed (breaking)

- `Machine::Effect` must implement the new `Timed` trait, and `Machine` and
  `TableData` must implement `lapsed`.

### Fixed

- Effect deadlines were not enforced: an effect could be performed long after
  it stopped being worth doing, or stay unanswered for ever. A queued effect
  past its deadline is now reported `NotStarted`; a late or lost result is
  reported `InDoubt`. Neither is retried. Adds `Lapsed` and
  `Outbox::take_expired`.
