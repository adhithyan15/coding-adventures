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

Run `sh BUILD` for native coverage, race, and vet checks. `sh BUILD_windows`
contains the corresponding Windows build-plan commands.
