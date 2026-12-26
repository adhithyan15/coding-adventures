### Changed (breaking)

- A step commits when `handle` returns. `run_blocking` takes
  `first: &mut Option<Input>`, so a caller can tell an untouched command from a
  handled or torn one.
- `Lapsed` gains `Abandoned`: what a torn step queued is reported, not silently
  dropped. Removes `Outbox::dropped_effects` and `take_expired`; adds
  `accepted`, `torn_steps` and `owed_reports`. `next_effect` and
  `take_effects` give nothing while a step is running or torn.

### Added

- A sweep that faults the Nth and Mth collaborator call, and the test-only
  feature `mutants` for its negative controls (EM-P7 to EM-P15).
