## [0.1.0] — first release

### Added

- `Queue`: idempotent submit, lanes ordered by an injected policy, one-record
  reprioritisation, claim, `begin_effect`, settle, resolve with event keys,
  hold, lease, checkpoint, cancel, transfer, history summaries and compaction
  (DQ02).
- Crash recovery by owner epochs: unstarted claims return to `Ready`, started
  work becomes `InDoubt` and is never retried by itself.
- Properties DQ-Q1 to DQ-Q12 with mutants, a fault matrix over every medium
  call, a model-based test with repeated crashes, the complete transition
  table, fuzz targets and hostile inputs.
