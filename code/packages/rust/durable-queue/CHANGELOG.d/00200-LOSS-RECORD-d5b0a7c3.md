## [Unreleased] — losses are recorded before anything else

### Changed

- **Breaking:** a salvage holds with the new `HoldReason::Salvaged`. The
  `TornHold` record is gone: a loss is written by compacting, and the snapshot
  carries it.

### Added

- `losses()`, `held()`, `acknowledge_losses()`.

### Fixed

- A loss could be forgotten if `open` failed after writing its holds, or when
  nothing was unsettled.
- Damage inside a compacted snapshot, once salvaged, was refused by every
  later `open`.
- After a salvage, lack of space now fails `open` (`NoRoom`).
