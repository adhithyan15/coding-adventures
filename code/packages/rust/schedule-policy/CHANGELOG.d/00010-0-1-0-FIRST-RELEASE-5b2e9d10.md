## [0.1.0] — first release

### Added

- `OrderingPolicy` with `Fifo`, `StrictPriority`, `Aging`, `EarliestDeadline`,
  `ValueDensity` and `Escalate`, and the `check_laws` conformance function
  (DQ03).
- `ReadyIndex`: cost buckets, a wake set for time-varying ranks, a bounded
  filtered `first`.
- Properties SP-P1 to SP-P10 with mutants, exhaustive small-domain tests, one
  fuzz target and hostile inputs.
