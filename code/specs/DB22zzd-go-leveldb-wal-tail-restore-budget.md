# DB22zzd Bound WAL repair before truncate and sync

Add `RestoreWithBudget` to `storage-leveldb-wal-tail-restore`. Preserve the
existing `Restore` API and behavior. The new API receives a per-file decoded
operation budget and the caller's remaining aggregate retained-entry budget.

```go
type Budget struct {
    MaxOperationsPerFile uint64
    MaxRetainedEntries uint64
}
func RestoreWithBudget(device Device, fileSize int64,
    limits storageleveldbwalfilerecovery.Limits,
    budget Budget) (storageleveldbwalfilerecovery.Recovered, Receipt, error)
```

Both bounds are strict and zero is valid. A zero budget admits an empty file
or empty batch, which still receives the existing durability Sync on success.
The per-file operation bound charges every decoded WriteBatch operation, even
when identical retained internal keys overwrite. `MaxRetainedEntries` is an
exact bound on the returned run, representing remaining aggregate capacity
after prior files have been accounted for by the caller.

Use the existing `RecoverForAppendWithEntryLimit` traversal on the same held
device. Preserve physical fragment, semantic WriteBatch and sequence validation
errors before the per-file operation refusal. On clean EOF, compare
`recovered.Run.Len()` to the remaining retained-entry bound before any
`Truncate` or `Sync`. A refusal returns the zero recovered value, a zero-offset
`StageNoEffects` receipt and `ErrRetainedEntryLimit`; per-file operation
refusal keeps the lower `ErrEntryLimit`. Reads may have occurred, but there is
no physical mutation and the package does not close the borrowed device.

If both bounds admit the file, retain the existing restoration order: truncate
only when the append boundary is below captured size, then Sync exactly once,
including a clean file. Preserve the current receipt and raw truncate/sync
error precedence. A retry recaptures size and replays the same stable held
device as for `Restore`.

Tests cover exact and over-budget clean/torn files, zero-bound empty files and
batches, repeated exact internal keys with distinct operation and retained
counts, malformed batch and read-error precedence, zero-result/zero-offset
refusals, and no truncate or sync on refusal. `FuzzRestoreWithBudget` checks
bounded valid batch/tail states. Named mutants remove each pre-effect guard.
Outer catalog byte and selected-file caps are enforced by their catalog and
writable-recovery callers before this function; this API itself necessarily
reads the admitted descriptor before applying these two budgets.
