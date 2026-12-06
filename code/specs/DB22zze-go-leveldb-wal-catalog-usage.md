# DB22zze Return exact usage for bounded WAL catalog replay

Add `RecoverWithBudgetAndUsage` to `storage-leveldb-wal-catalog-recovery`,
leaving `Recover` and `RecoverWithBudget` available with their existing
signatures.

```go
type Usage struct {
    SelectedFiles uint64
    DescriptorBytes uint64
    RetainedEntries uint64
}

func RecoverWithBudgetAndUsage(directory fs.FS,
    logs []storageleveldbwalcatalog.Log,
    limits storageleveldbwalfilerecovery.Limits,
    budget Budget) (Recovered, Usage, error)
```

On a complete successful bounded replay, `SelectedFiles` reports the admitted
selection count, `DescriptorBytes` sums the descriptor sizes captured by the
single successful Open/Stat for each exact selected file, and `RetainedEntries`
sums each completed run's exact `Run.Len()`. Compute these values during the
existing ordered replay and close lifecycle. Do not reopen or restat file
names to produce usage. The current five budget checks and their precedence
remain unchanged.

On any refusal, including a later-file open, Stat, replay, close, or budget
failure after earlier files completed, return zero `Recovered`, zero `Usage`,
and the same first error and file-stage identity as bounded recovery. The
legacy `Recover` and `RecoverWithBudget` wrappers discard usage while retaining
their existing result and error behavior.

Tests cover exact byte/entry totals with an empty file in the selection,
empty selection, one-pass Open/Stat/read/close counts, a second-file failure
after successful earlier replay, aggregate-byte refusal and bounded fuzz
assertions that every refusal exposes no prefix or usage. Named controls reject
wrong success totals and partial usage on a later failure.
