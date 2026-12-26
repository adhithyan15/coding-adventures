# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzExecuteFailureCuts` 210000x, `FuzzExecuteColdBoundedPartitionsAndCuts`
  35000x. Under Go 1.26.1 a `-fuzztime` duration that expires can fail the run
  with `context deadline exceeded` and no failing input. A failing input still
  fails the build.
- Add retryable callback execution for WAL retirement plans, preserving ordered attempts and directory-sync outcomes.
- Add distinct cold-cleanup execution that composes exact observed names internally, including obsolete aliases and zero-number WAL basenames.
