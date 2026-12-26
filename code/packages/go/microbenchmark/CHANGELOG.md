# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzAnalyzeSinglePair` 400000x, `FuzzAnalyzePairSetInvariants` 350000x.
  Under Go 1.26.1 a `-fuzztime` duration that expires can fail the run with
  `context deadline exceeded` and no failing input. A failing input still
  fails the build.
- Windows runs `go test -race` again, as the Unix `BUILD` does. MB09 removed
  `-race` from `BUILD_windows` after a TSan `VirtualAlloc` error 87 that
  appeared while CI's build PATH made Ruby's MSYS2 UCRT64 gcc the cgo
  compiler (#22497). CI now verifies the cgo compiler and a `-race` build
  before any package builds.

- Bound public `Analyze` input to 10,000 pairs before ratio allocation.
- Add an external Go module consumer check that records the local `replace`
  requirement honestly.
- Add an unsigned capability proposal for monotonic time, standard output, and
  the Windows-only kernel32 performance-counter load/call path.
- Use the Windows high-resolution performance counter for native measurements,
  with exact overflow-checked elapsed-tick conversion and explicit query failures.
- Validate counter arithmetic against an independent big-integer oracle and
  fuzz inputs, and cover the actual Windows API and native array driver.
- Added paired batch collection, ratio analysis, and indexed-array reference command.
