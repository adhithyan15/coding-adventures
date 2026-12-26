- Ended messages and event keys are forgotten by age only, never by count; a
  full table answers `Full`. `LedgerConfig` replaces `retention` with
  `max_keys`, `retention_secs` and `max_message_age_secs`, and `open` refuses
  `retention_secs <= max_message_age_secs`.
- `Begin` carries `published`; a message the ledger does not hold is answered
  `Begun::TooOld` when too old, of unknown age, or published too far ahead.
- The greatest wall time written is persisted as a floor, so a clock stepped
  back or lost cannot make a message look young.
- An event key is not forgotten while the message it decided is live.
