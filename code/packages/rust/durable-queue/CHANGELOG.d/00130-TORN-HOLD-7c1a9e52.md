## [Unreleased] — hold everything unsettled after lost records

### Fixed

- After a torn tail or a salvaged log, records are gone, and the queue offered
  the affected deliveries again as if nothing had happened (a lost `Ack` or
  `Cancel` brought a finished message back). `open` now appends one `TornHold`
  record before anything else: every unsettled delivery is held until a person
  or caller calls `unhold`. If the log is full the hold is written by a
  compaction, which is all or nothing.
- A torn-held delivery is not replayed, transferred or superseded.

### Changed

- `release` takes `Option<HoldReason>`; `DeliveryState::Waiting` has no field;
  `DeliveryView` and `DeadLetter` carry `hold: Option<HoldReason>`
  (`Backoff` or `Torn`).
