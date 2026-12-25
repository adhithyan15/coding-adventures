# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzAppendBoundedVersionEdits` 220000x. Under Go 1.26.1 a `-fuzztime`
  duration that expires can fail the run with `context deadline exceeded` and
  no failing input. A failing input still fails the build.
- Add a borrowed, serialized manifest append owner over durable VersionEdit log records.
- Retain acknowledged end and poison state without retrying uncertain writes or Sync results.
