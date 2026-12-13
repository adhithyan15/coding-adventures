# storage-leveldb-wal-tail-restore

This package restores one already-open, exclusively owned WAL view to the
append position admitted by `storage-leveldb-wal-file-recovery`. It uses the
same `ReaderAt` object for recovery and later `Truncate`, then calls `Sync`
before returning a writable-ready result. It never closes, reopens, creates, or
replaces a file.

`Restore` truncates only when the admitted append offset is below the captured
file size, but it always syncs after successful recovery. This makes a retry
safe after an earlier truncate or sync lost its acknowledgement. The caller
must recapture the current size and keep the same stable device identity and
exclusive access across the entire operation.

`Receipt.Stage` distinguishes a recovery refusal before truncate/sync effects,
an attempted truncate whose result is uncertain, an uncertain sync, and a
fully ready result. Recovery may have read bytes at `StageNoEffects`.
`AppendOffset` is meaningful in every receipt after successful recovery.
`Truncated` is true only when this call's shrink returned success; it does not
imply durability. On any error the recovered data is withheld and the exact
underlying error is returned unchanged. No appends are performed by this
package.

`RestoreWithBudget` adds a conservative per-file decoded-operation cap and an
exact retained-entry cap. The latter is a remaining allowance supplied by a
caller that has already accounted for earlier runs. Both caps are checked
after clean recovery and before the first truncate or sync. Physical, semantic,
and operation-limit errors keep their lower precedence. A retained-entry
refusal returns `ErrRetainedEntryLimit`, a zero recovered result, and
`StageNoEffects`; reads may already have occurred, but the file is never
truncated or synced. Zero admits empty files and empty batches.

The maintained `FuzzRestoreWithBudget` target checks the operation refusal,
successful clean and torn-tail effects, and the receipt against bounded input.
The named mutation runner checks that both budget guards precede mutation.

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.

The bounded repair target and maintained controls are:

```sh
go test -run=^$ -fuzz=FuzzRestoreWithBudget -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
