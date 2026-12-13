# LSM Run Batch Schedule

This package describes repeated, left-to-right grouping of an ordered run
count. It keeps only run count, fan-in, and pass count; it does not retain run
data or allocate per input run. `Pass.Batch` returns a half-open interval of
the previous pass's outputs. `Schedule.SourceSpanAt` maps a group back to its
contiguous original run interval, preserving the earliest run's precedence
inside every group.

```go
schedule, err := storagelsmrunbatchschedule.Compose(11, 3)
if err != nil {
    return err
}
pass, _ := schedule.PassAt(1) // four first-pass groups become two groups
sourceRuns, _ := schedule.SourceSpanAt(1, 0)
// sourceRuns is [0, 9); the next output covers [9, 11).
```

Fan-in must be at least two. Zero and one input runs require no passes. All
counts and positions use `uint64`; ceiling division and interval expansion are
checked without `count + fanIn - 1` overflow, including at `MaxUint64`.
Scheduling output bytes, applying batches, and source/sink effects belong to
the caller.
