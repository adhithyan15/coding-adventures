# Storage LevelDB WAL Catalog Recovery

This package opens and replays an already-selected ordered WAL catalog through
a borrowed `fs.FS`. Each exact file is opened, replayed, and closed before the
next is opened. It returns all per-file frozen runs only after the complete
catalog succeeds, so an error never publishes a recovered prefix.

```go
recovered, err := storageleveldbwalcatalogrecovery.Recover(directory, logs, limits)
```

`Recovered.HasSequence` distinguishes an actual sequence zero from files that
contain no write operations. The returned `LastSequence` is the maximum present
sequence across the files. A `FileError` identifies the exact log and stage and
unwraps the original error.

`RecoverWithBudget` is an opt-in bounded entry point. `MaxSelectedFiles` is
checked immediately after directory admission and before log-order validation,
run-slice allocation, or file I/O. It bounds the supplied selection count, but
the caller has already allocated that slice. Its `Budget` also applies
`MaxFileBytes` and `MaxTotalBytes` to each exact regular-file size observed
after Open and Stat, before reading WAL contents. It applies
`MaxOperationsPerFile` through the lower physical recovery's conservative
decoded-operation guard, then sums each successfully closed file's exact
`Run.Len()` against `MaxRetainedEntries`. Thus the returned catalog's aggregate
retained-entry bound is exact even when repeated internal keys collapse in a
file. A candidate file is replayed before its exact Run.Len is known, so peak
temporary entries can exceed the remaining aggregate by at most that one
per-file operation budget. Zero values are strict zero budgets; an empty
selected list succeeds without file effects.

The size limits count the descriptor extent observed by the one held file
open. Open, Stat, and file-shape refusals keep their current precedence over
budget checks. A file-size refusal closes its descriptor before returning.
Replay refusals keep their raw lower error ahead of any close refusal, and an
aggregate entry refusal is reported only after the current file has replayed
and closed. Every refusal returns a zero catalog result.

The selected-file cap bounds recovery's per-run metadata allocation. It does
not bound the earlier directory-listing and catalog-selection allocations.
In the public DB open path, live table decoding
happens before WAL catalog replay, so these WAL limits do not claim to bound
table memory or the full open operation.

`RecoverWithBudgetAndUsage` is the opt-in form for a caller that must continue
accounting across another held WAL. Its `Usage` reports exact sizes captured
during this successful open sequence and the sum of the returned frozen runs'
`Run.Len()` values. It performs no extra opens or Stat calls. Both `Usage` and
the recovered catalog are zero on any refusal, including one after earlier
files completed. The `Recover` and `RecoverWithBudget` signatures remain
available.

Run `sh BUILD` and `sh BUILD_windows` for package checks. The guided fuzz and
named mutation controls are:

```sh
go test -run=^$ -fuzz=FuzzCatalogLogOrder -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzCatalogRecoveryBudgets -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzCatalogFileCountBudget -fuzztime=100000x -parallel=1
go test -run=^$ -fuzz=FuzzCatalogBudgetUsage -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
