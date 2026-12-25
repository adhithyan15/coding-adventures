# Changelog

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzBuildPreservesMergedVersionsAndBounds` 45000x. Under Go 1.26.1 a
  `-fuzztime` duration that expires can fail the run with `context deadline
  exceeded` and no failing input. A failing input still fails the build.
- Add pure composition from sealed WAL runs to bounded SST bytes and exact bounds.
