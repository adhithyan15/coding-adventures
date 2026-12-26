---
category: Testing & coverage
---

# A Go fuzz pass in a BUILD file must be bounded by executions, not by a clock

**What went wrong.** `go/graph`'s BUILD ran five native fuzz passes with
`-fuzztime=5s`. On the macOS full build, `FuzzCheckedEdgeMutationClasses`
ran 115,837 executions and then failed with no failing input:

```
--- FAIL: FuzzCheckedEdgeMutationClasses (5.05s)
    context deadline exceeded
```

The fuzz coordinator can report its own `-fuzztime` deadline as a failure
when the deadline expires mid-execution or mid-minimization. So a clock
bound makes the gate a race against the runner's speed. A timed run also
hides how much work it did. Two of the targets reported 1,001 and 6,554
executions and then `0/sec`, because the coordinator counts a worker's
executions only when a batch finishes. Run by count, one of them did
30,000 executions in the same 5 s.

**Fix.** `-fuzztime=Nx`, with N at least the work one timed pass really
did on CI: 120,000 for the fast targets, 10,000 and 30,000 for the two
slow-reporting ones. These were measured by running count-bounded passes
and timing them, not read off the timed run's last progress line.
`historical-web` already used this form, and so does one of `go/microbenchmark`'s three passes.

**Do differently.**
- Give every BUILD fuzz pass a count bound. The fuzz budget then stays the
  same on a slow runner and simply takes longer. There is no `go test`
  timeout behind it: with `-fuzz` set, cmd/go arms no kill timeout and the
  test binary stops its `-test.timeout` alarm before fuzzing starts. A hung
  input is still caught by the fuzz worker's hang detection; an overall
  wall-clock bound has to come from the build tool's per-package timeout or
  an external wrapper.
- Size N by timing a count-bounded run. A timed run's `execs:` line is a
  lower bound, and for slow targets it is far too low.
