# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzApplyFailureThenResume` 180000x. Under Go 1.26.1 a `-fuzztime` duration
  that expires can fail the run with `context deadline exceeded` and no
  failing input. A failing input still fails the build.

## 0.1.0

- Apply canonical bootstrap retry actions through bounded caller callbacks.
- Preserve the first effect error and close acquired handles exactly once.
- Report confirmed and uncertain CURRENT visibility separately.
