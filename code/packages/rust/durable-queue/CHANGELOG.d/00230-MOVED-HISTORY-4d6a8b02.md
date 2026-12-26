## [Unreleased] — a message's history travels with it

### Fixed

- `transfer` dropped a back-off hold and reset the failed attempts, a way
  round `max_attempts`.
- `cancel` reported a message withdrawn after it had been leased.
