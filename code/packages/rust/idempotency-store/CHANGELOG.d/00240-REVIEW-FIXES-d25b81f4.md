### Fixed

- A hold now records its cause (`HoldCause::{Torn, Salvaged}`): the append that
  took it used to erase the only trace of a salvage. `held()` returns
  `Option<HoldCause>`; `clear_torn_hold` and `clear_salvage_hold` are separate.
- `Store::table` returns `Err(Poisoned)` after a failed write instead of a
  table that may be behind the log.

### Added

- `Retention::min_age`: completions younger than it are never evicted by count.
