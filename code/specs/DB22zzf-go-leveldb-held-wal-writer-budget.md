# DB22zzf Bound held WAL writer recovery

Add `OpenWithBudget` to `storage-leveldb-held-wal-writer`. Keep existing
`Open` available with its established unbounded-by-catalog-budget behavior.

```go
func OpenWithBudget(device Device, fileSize int64, manifestSequence uint64,
    limits storageleveldbwalfilerecovery.Limits,
    budget storageleveldbwaltailrestore.Budget) (*Writer, storageleveldbwaltailrestore.Receipt, error)
```

Admit and validate the manifest sequence before invoking recovery, as in
`Open`. The new call threads `MaxOperationsPerFile` and the exact remaining
`MaxRetainedEntries` through `storage-leveldb-wal-tail-restore.RestoreWithBudget`.
The lower call completes physical/semantic replay and checks exact retained
entries before truncation or sync. A refusal returns a nil writer, the exact
lower receipt and error, and leaves the caller-owned device open. In
particular, budget refusals expose a `StageNoEffects` receipt and cause no
truncate or sync. On success, initialize the writer with the same recovered
run, append offset, sequence high-water and state as legacy `Open`.

Tests cover operation and retained-entry refusal with unchanged working and
durable bytes, no writer publication, no truncate/sync, zero-budget empty
file/batch admission, manifest preflight precedence, and equivalent state and
receipt for a budget that admits an existing fixture. `FuzzOpenWithBudget`
checks bounded operation counts. Mutations bypass budget threading and return
a writer on refusal; their witnesses require exact refusal and nil ownership.
Outer descriptor-size and whole-catalog byte/count accounting belong to
writable catalog recovery, not this single-file owner.
