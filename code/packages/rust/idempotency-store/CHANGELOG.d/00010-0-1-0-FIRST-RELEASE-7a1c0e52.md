## [0.1.0] — first release

### Added

- `Table`: a pure, deterministic idempotency state machine over `Op`s, with a
  strict codec and retention expressed as `Expire` ops (IDM00).
- `Store`: a `Table` over `record-log`, which refuses a new entry unless the
  snapshot is sure to fit the log's reserve.
- Properties ID-P1 to ID-P7 with mutants, every-call crash enumeration, a fault
  matrix with a recovery check for each injected fault, two fuzz targets and
  hostile inputs.
