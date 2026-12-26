# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzValidBasename` 300000x. Under Go 1.26.1 a `-fuzztime` duration that
  expires can fail the run with `context deadline exceeded` and no failing
  input. A failing input still fails the build.
- Add a reusable retained Linux directory owner for exclusive basename creation, regular-file unlink and directory sync.
- Reject path components and preserve first-error, idempotent close behavior.
- Add no-follow, nonblocking read-only and read-write opens of existing regular basenames.
