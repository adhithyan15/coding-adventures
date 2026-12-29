### A class named many times is read once for the start skip

- Building the start skip read a class's ranges again for every instruction in
  the start closure that named it. Copies of a set share one class, which the
  compile budgets count once, so `(?:C?){n}z` with a large `C` did `n` times
  that work with no budget seeing it. Each class is now read once.
- The skip built is the same: set, charge per position and threads. So are
  `Usage` and errors.
- Tests: a count of ranges read, kept only in test builds; reading per
  instruction as the negative control; the two builds compared on generated
  patterns.
