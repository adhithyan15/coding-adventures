# DB12d6c7c — Reopen a Ready WAL from the admitted frontier

Recover a Ready epoch from durable media by validating its
protected records, repairing bank agreement, clearing the suffix
and applying its captured page images.
[Ready frontier admission](DB12d6c6c-go-wal-frontier-admission.md) · [Suffix clear](DB12d6c7a-go-wal-frontier-suffix-clear.md) · [Captured redo](DB12d6c7b-go-apply-admitted-wal-redo.md)

Add the Go package `storage-wal-frontier-reopen`.

```go
type Result struct {
    Snapshot   storagewalfrontieradmission.Snapshot
    Reconciled storagewalfrontierreconcile.BankReport
    Cleared    storagewalfrontierclear.Receipt
    Replayed   storagewalredoapply.Receipt
    Ready      bool
}

func ReopenReady(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Result, error)
```

The caller opens a durable device view and holds one stable
exclusive interval with no unrelated pending writes. First admit
the checkpoint, frontier and protected redo plan. Return zero
result on refusal before any repair, clear or replay.

Reconcile both banks using the exact admitted frontier record.
After reconciliation succeeds, clear the unprotected WAL suffix
using the same admitted commit rank. After clear succeeds, apply
the captured redo plan to the data reservation. Preserve each
lower receipt on return and stop at the first exact cause. Later
stages have zero receipts and no effects on refusal. Set `Ready`
only after all three stages complete.

Preserve the admitted checkpoint, frontier rank and captured
plan in the result. Recovery keeps the protected WAL prefix
until a later checkpoint protocol advances the epoch.

Verify whole durable images after physical cuts in bank repair,
suffix clear and multi-page data replay. Restart from each cut,
re-admit the same durable authority, and compare a completed
retry with the clean result. Cross both checkpoint orientations,
stale banks, a corrupt suffix, and damaged or malformed protected
records. Include zero-rank and full-reservation cases. Run both
lists, race, vet, tidy, 386, guided inputs, and named controls for
replaying before suffix acknowledgement or repairing a bank before
protected records are admitted.
