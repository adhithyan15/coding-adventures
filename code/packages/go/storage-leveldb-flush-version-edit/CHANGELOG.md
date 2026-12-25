# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzComposeAdmittedScalarHistories` 260000x. Under Go 1.26.1 a `-fuzztime`
  duration that expires can fail the run with `context deadline exceeded` and
  no failing input. A failing input still fails the build.
- Add pure flush VersionEdit composition for active WAL, sequence and file-number scalars with an optional level-zero table.
