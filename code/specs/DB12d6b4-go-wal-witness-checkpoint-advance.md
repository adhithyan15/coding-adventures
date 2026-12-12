# DB12d6b4 — Advance a checkpoint after witnessed WAL recovery

Qualify the outgoing Ready epoch's full redo history before
publishing the durable authorization to clear its WAL. Carry the
last physical rank, including an adjacent witness, into the new
checkpoint. Use the existing reset continuation for clear and Ready.
[Witnessed reopen](DB12d6b3b-go-wal-witness-reopen.md) · [Checkpoint advance](DB12d3c-go-wal-checkpoint-advance.md) · [Checkpoint publication](DB12d2e-go-wal-checkpoint-publication.md)

Add the Go package `storage-wal-witness-checkpoint-advance`.

```go
type Report struct {
    Observed      storagewalcheckpointrecord.Record
    Replay        storagewalrecovery.Result
    Reconstructed storagewalrecord.Record
    Resetting     storagewalcheckpointpublication.Receipt
    Clear         storagewalcheckpointclear.Receipt
    Ready         storagewalcheckpointpublication.Receipt
}

func Advance(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, target uint64) (Report, error)
```

Use the legacy epoch range, `ErrTargetEpoch` and
`ErrCheckpointOrder`. Capture the durable checkpoint after target
validation and retain the observed record. When Ready is already
at the target, return the exact confirmed current-slot receipt.
A Ready epoch can advance only to its immediate successor. A
Resetting epoch can resume only at its own epoch.

On a Ready-to-successor transition, run witnessed reopen while
holding the same stable exclusive device interval. Preserve its
replay and reconstructed Commit and return its error if any.
Then publish Resetting at the target epoch with PreviousLSN equal
to the successful replay's last physical LSN. Preserve its exact
publication receipt. The caller may retry after any failure by
starting from the durable checkpoint again.

After acknowledged Resetting, use the existing Advance operation
to complete the authorized clear and Ready publication for the
same target. Use that continuation directly when the selected
checkpoint was already Resetting. Retain its clear and Ready
receipts and return the first lower error.

Cross complete mixed logs, a reconstructed Commit, a damaged
unwitnessed tail and vacant media. Check exact typed refusal
precedence, last physical rank and retained receipts. Exercise
all durable cuts through redo, the Resetting guard and body,
clearing the reservation and the final Ready publication. For
lost acknowledgements, resume from the actual disk image twice.
Check that the next commit starts at rank one in the new epoch.
Run native lists, race, vet, tidy, 386, guided inputs and clean
controls for clearing before durable Resetting and losing the
last physical rank in the new checkpoint.
