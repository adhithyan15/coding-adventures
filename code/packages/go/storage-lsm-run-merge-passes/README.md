# LSM run merge passes

This package composes a bounded contiguous schedule with the one-batch ordered
run merge. It receives a caller-owned `storage-lsm-run-store.Store`, source run
IDs in precedence order, per-batch head limits, and aggregate work and live
temporary budgets. Fan-in must be between 2 and platform `MaxInt`, matching the
one-batch API. It does not construct a namespace, use filesystem paths,
modify originals, or publish tables.

```go
result, err := storagelsmrunmergepasses.Execute(store, originalRunIDs,
    storagelsmrunmergepasses.Limits{
        FanIn: 8, MaxRetainedHeadBytes: 1 << 20,
        MaxBatches: 128, MaxEntries: 10_000_000,
        MaxOutputBytes: 1 << 30, MaxTemporaryRuns: 128,
        MaxLiveTemporaryRuns: 16, MaxLiveTemporaryBytes: 1 << 29,
    })
if err != nil {
    // Preserve the original run IDs for retry. Inspect result.RetryIDs and
    // result.Unresolved before any later cleanup attempt.
    return err
}
if result.FinalVerified {
    // Publish result.FinalID first. Only after durable publication may the
    // caller retire result.OriginalIDs.
}
```

Empty input returns no final run. A singleton returns the original ID and marks
it unverified because this call did not read it. For two or more IDs, every
scheduled batch verifies its inputs through EOF and seals its output. Exact
internal-key ties keep the earliest input precedence across every pass.

Entry and cumulative output-byte limits are checked after a batch seals, so an
over-budget output can have been written; the executor removes that exact
owned output and reports any refusal. Live temporary limits reserve the full
`Store.MaxRunBytes` before each batch. The Store separately enforces its own
attempt, handle, per-run and retained-byte constraints. Failed cleanup IDs and
uncertain creates remain visible in the returned receipt. Every supplied ID must already be below the Store's attempt high-water mark, so a later output cannot alias a future input. The executor never calls remove for an original ID.
