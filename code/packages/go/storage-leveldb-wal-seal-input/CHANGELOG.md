# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzComposeBoundsRunCountAndRetainsEveryEmptyLog` 20000x. Under Go 1.26.1 a
  `-fuzztime` duration that expires can fail the run with `context deadline
  exceeded` and no failing input. A failing input still fails the build.
- Compose pending and recovered immutable WAL runs with explicit sequence
  cutoff and complete physical retirement identities, including empty logs.
- Preserve point-read tie order and reject inputs beyond the standalone
  64-run merge bound without filesystem effects.
