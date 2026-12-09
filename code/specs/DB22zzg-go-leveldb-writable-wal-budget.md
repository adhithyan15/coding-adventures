# DB22zzg Bound writable WAL catalog recovery

Add `RecoverWithBudget` and `RecoverRootWithBudget` to
`storage-leveldb-writable-wal-recovery`. Keep `Recover` and `RecoverRoot`
unchanged for existing callers.

```go
func RecoverWithBudget(directory fs.FS, logs []storageleveldbwalcatalog.Log,
    manifestSequence uint64, limits storageleveldbwalfilerecovery.Limits,
    open storageleveldbwritablewalopen.OpenFileFunc,
    budget storageleveldbwalcatalogrecovery.Budget) (Recovered, storageleveldbwaltailrestore.Receipt, error)
```

Preserve preflight order for the existing nil-directory, nil-opener and no-log
refusals. Then enforce selected count against the complete input before log
ordering or file effects. Validate all identities and ordering before replay.
Replay every earlier WAL read-only with
`RecoverWithBudgetAndUsage`, carrying the same five cap values. Use its exact
descriptor-byte and retained-entry totals from the original opened files.
Never restat or reopen earlier names to compute remaining capacity.

Open the newest exact selected spelling once with the existing writable
opener. Use its one captured regular-file Stat size. Check the per-file and
remaining aggregate byte budgets before any `ReadAt`, `Truncate` or `Sync` on
that active descriptor. On refusal close the descriptor exactly once, return
a typed `FileError` with the active log and `StageBudget`, and leave the
receipt at `StageNoEffects`. The cap error remains primary if close also
refuses.

On byte admission, pass the per-file operation cap and
`MaxRetainedEntries - prefixUsage.RetainedEntries` through
`held-wal-writer.OpenWithBudget` to tail restore. Lower physical, semantic,
and operation errors keep precedence. Exact active `Run.Len` is checked after
successful recovery but before truncate or sync. Every budget or recovery
refusal returns a zero `Recovered` value and no ready receipt/writer. On full
success, return the same prefix, exact active basename, writer and receipt as
the legacy path.

Tests cover preflight precedence/no open effects, prefix usage, one active
open/Stat, exact and exceeded active-file and cumulative-byte bounds, zero
active reads on byte refusal, aggregate remaining entries, per-file operation
refusal, unchanged caller bytes, close-on-refusal, and exact-cap successful
recovery. Named controls bypass the selected, active size, cumulative size,
and remaining-entry guards. The input slice and earlier directory-list
allocation exist before this package's checks and are outside these bounds.
