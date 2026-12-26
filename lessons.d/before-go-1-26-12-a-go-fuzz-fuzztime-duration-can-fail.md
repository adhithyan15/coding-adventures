---
category: Testing & coverage
---

# Before Go 1.26.12, a Go fuzz -fuzztime duration can fail a clean run with context deadline exceeded

**What went wrong.** `go/source-control-git` failed CI with
`--- FAIL: FuzzParseNameStatus (10.13s) context deadline exceeded` and no
failing input (#22702). An earlier lesson had already seen this in `go/graph`
and moved that one package to count bounds. 43 other BUILD and BUILD_windows
lines in 21 packages kept a clock bound.

**Root cause (Go toolchain).** In Go 1.26.1, the version CI uses,
`context.(*cancelCtx).cancel` closes the parent's done channel before it
cancels the children, and `Err()` no longer takes the lock. When `-fuzztime`
expires, `internal/fuzz.CoordinateFuzzing` can wake on `ctx.Done()`, read
`ctx.Err() == DeadlineExceeded` while `fuzzCtx.Err()` is still nil, and keep
the deadline as the run's error. Go 1.26.12 and 1.27.0 also compare with
`ctx.Err()` in `stop`; 1.26.11 does not. To show the window, overlay
`context/context.go` with a 50 ms sleep after `close(d)`: a duration run then
fails and a count run passes.

**Fix.** `-fuzztime=Nx`. A count run sets no deadline on the coordinator. A
crasher still fails it, and the fuzz worker still panics on an input that runs
for 10 seconds.

**Do differently.**
- When a lesson says a command form is unsafe, search the whole repository for
  it and fix every use. Fixing only the package that failed leaves the trap for
  the next one.
- A count run can be slower than its execution count suggests, because
  minimizing a new input takes time. Size N by timing the count run.
