# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzWriteBoundedReceiptAcrossCallbackCuts` 280000x. Under Go 1.26.1 a
  `-fuzztime` duration that expires can fail the run with `context deadline
  exceeded` and no failing input. A failing input still fails the build.
- Add a bounded durable writer for opaque canonical `.ldb` table bytes with
  exclusive create, exact write, file sync, close, and directory sync stages.
- Preserve monotonic file-number reservation after every create attempt and
  withhold any filesystem cleanup on uncertain outcomes.
