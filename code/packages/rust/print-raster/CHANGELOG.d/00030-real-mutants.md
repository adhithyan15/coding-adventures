## [0.1.0] - 2026-12-25

### Changed

- RA-P1 to RA-P4 mutants are now one-line bugs in a test-local copy of the
  drawing code, not wrappers around the real calls; the unmodified copy must
  pass, so each failure is due to its bug. RA-P5 and RA-P6 use stand-in
  models. RA-P2 now covers operation
  sequences, RA-P6 covers `from_rows` with raised limits, and RA-P1 pins the
  bit order.
