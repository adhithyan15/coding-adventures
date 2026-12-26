- Ended messages and event keys are forgotten by age only, never by count; a
  full table answers `Full`. `LedgerConfig` replaces `retention` with
  `max_keys`, `retention_secs` and `max_message_age_secs`, and `open` refuses
  `retention_secs <= max_message_age_secs`.
- `Begin` carries `published`; a message the ledger does not hold is answered
  `Begun::TooOld` when too old, of unknown age, or published too far ahead.
- A message key completes no earlier than its publication, and forgetting it
  raises a persisted mark; a publication at or before the mark is `TooOld`
  whatever the clock says.
- `reset_forgotten_mark` (a person's decision) lowers the mark under a
  `MarkReset` hold; `held` answers `HoldReason`.
- An event key is not forgotten while the message it decided is live.
