## [Unreleased] — a lapsed lease is over at once; bad settings destroy nothing

### Fixed

- `ack`, `renew` and `release` accepted a lease past its deadline until
  `maintain` had run. They now answer `StaleClaim` from the deadline on.
- `claim_next` never ended a lapsed lease, so a dead consumer kept its message
  (and its `max_in_flight` place) until somebody called `maintain`. It now
  records the lapses of the topic first.
- Reopening with `max_attempts = 0` durably dead-lettered every waiting
  message. `open` now refuses unusable topic settings (including an index too
  small for the messages held) with `BadConfig`, before writing anything.
- The crate description claimed "never done twice". The queue is at least once.
