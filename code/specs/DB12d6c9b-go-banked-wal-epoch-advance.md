# DB12d6c9b — Advance a banked WAL epoch

Finish the old epoch's admitted redo before publishing Resetting.
Keep that checkpoint selected while clearing the WAL and installing
new frontier copies. Publish Ready only after all four copies have
acknowledged their barriers.
[Banked Ready reopen](DB12d6c7c-go-reopen-ready-wal-frontier.md) · [Bank preparation](DB12d6c9a-go-resetting-frontier-banks.md) · [Guarded publication](DB12d2e-go-wal-checkpoint-publication.md)

Add the Go package `storage-wal-frontier-epoch-advance`.

```go
type Report struct {
    Observed  storagewalcheckpointselection.Selection
    Reopen    storagewalfrontierreopen.Result
    Resetting storagewalcheckpointpublication.Receipt
    Clear     storagewalcheckpointclear.Receipt
    Prepared  storagewalfrontierresetting.Report
    Ready     storagewalcheckpointpublication.Receipt
}

func Advance(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, target uint64) (Report, error)
```

The caller holds one stable, exclusive device interval with no
unrelated pending writes. Validate the requested epoch first with
`storagewalcheckpointadvance.ErrTargetEpoch`. Validate the four
layouts through `storagewalfrontiercapture.ValidateBank`, then
capture the checkpoint. Return a zero report on preflight refusal.

Use the selected checkpoint to decide the transition:

- Ready at the target returns `Observed` and a confirmed,
  already-current Ready receipt with its physical slot. It reads
  the checkpoint only and makes no writes or barriers.
- Ready at the immediate predecessor of the target requires
  `ReopenReady` to finish. Preserve its full result. Publish
  Resetting at the target with `PreviousLSN` equal to the admitted
  frontier's `LastCommitLSN`. The rank is zero if the outgoing epoch
  was empty, even if that epoch inherited a nonzero previous rank.
- Resetting at the target resumes with the selected record. Its
  `PreviousLSN` already identifies the outgoing epoch's boundary.
  Resume without reading the old WAL records or frontier copies.
- Any other pairing returns `storagewalcheckpointadvance.ErrCheckpointOrder`
  and a zero report before recovery or writes.

With Resetting selected, run the established full-WAL clear and
retain its receipt. After acknowledgement, call `Prepare` to install
and acknowledge the target's four baseline frontiers. Then publish
Ready at the same target and previous rank. Capture each actual
lower receipt and preserve the first lower error. Later steps have
zero receipts and no effects on failure.

After an interrupted write or barrier, reopen the durable device
before retrying the same target. Old Ready permits repeating the
admitted redo. Resetting permits restarting the clear and replacing
all four bank copies. New Ready permits a write-free retry. A new
transaction appends from rank zero in that epoch.

Compare whole images and exact stage receipts for actual timed HDD
cuts in outgoing bank repair, suffix clear, redo, both guarded
checkpoint publications, full WAL clear and next-epoch bank writes.
Cross both selected checkpoint slots, empty and nonempty old epochs,
and lost final acknowledgement. Cover first refusal, invalid epoch
order, the portable ceiling, interrupted retry and a fresh append.
Run both build lists, race, vet, tidy, 386, guided inputs and named
controls for skipping old redo or publishing Ready before all banks
have acknowledged.
