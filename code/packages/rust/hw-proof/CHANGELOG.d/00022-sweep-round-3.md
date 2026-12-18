### Changed
- `induct::check_transition` tells its caller the conflicts of every solve right after it, before the
  verdict is judged, so the sweep's aggregate meter counts a transition obligation that ends in an `Err`
  (undecided, rejected certificate, a later obligation failing).
- The aggregate budget stops at `>=` (a budget of 0 decides nothing) and has a ceiling,
  `MAX_TOTAL_CONFLICTS_CEILING` (2^28), checked by the new `SweepConfig::validate` in `sweep`,
  `sweep_with` and `check_claims`.
- `Work` gains `mutants` and `mutants_run`; the enumeration line says "over r of m mutants run", and
  `fully_enumerated()` also requires every mutant to have run.
- `sweep()`'s documentation says it does not check transition claims for non-vacuity (callers rely on
  `prove`). Doc wording: "killed of total".
