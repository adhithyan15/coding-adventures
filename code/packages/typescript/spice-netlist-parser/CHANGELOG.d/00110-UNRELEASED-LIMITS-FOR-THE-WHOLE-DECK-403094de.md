## Unreleased - limits for the whole deck

### Security

- A `.step` start, stop or increment that is not finite is refused; values are
  generated from a count fixed up front, so the loop ends (CWE-835). Before,
  `.step param x 0 1 1e999` never did.
- Frequency sweeps outside 1e-300 to 1e300 Hz are refused: the loop could not
  advance (CWE-835).
- Per-card limits multiplied. The whole deck is now budgeted before anything is
  solved: 100,000 analysis points, 5,000,000 points x elements, 10,000,000
  elements x runs (CWE-770).
- `.step` and `.noise` limits are applied while parsing, across cards, and at
  most 100 `.step` cards are accepted.
- Circuits are limited to 100,000 elements after subcircuit expansion, and the
  expanded text to 50,000,000 characters (CWE-776).
- `.ac oct` and `.noise oct` points are estimated per octave.
- `runNetlistJson` refuses analysis lines inside `.control` before solving them.

### Added

- `runNetlist`, `runNetlistJson` and `runAnalysisPlan` take an optional
  `{ totalAnalysisPoints }` (1 to 1,000,000, default 100,000); a bad value is a
  `NetlistLimitError`. The command line has `run --json --max-points <count>`.

### Changed

- A deck that asks for more than 100,000 analysis points in total no longer
  runs, even when each card is within its own limit.
