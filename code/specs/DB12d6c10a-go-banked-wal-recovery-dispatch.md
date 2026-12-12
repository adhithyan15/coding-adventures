# DB12d6c10a — Recover the selected banked WAL checkpoint

Choose the restart path from the durable checkpoint phase. Recover
admitted foreground transactions in Ready and finish an interrupted
epoch change in Resetting. Report when the storage is ready to serve
foreground operations again.
[Banked Ready reopen](DB12d6c7c-go-reopen-ready-wal-frontier.md) · [Banked epoch advance](DB12d6c9b-go-banked-wal-epoch-advance.md)

Add Go `storage-wal-frontier-recovery`.

```go
type Report struct {
    Observed storagewalcheckpointselection.Selection
    Reopen   storagewalfrontierreopen.Result
    Advance  storagewalfrontierepochadvance.Report
    Ready    bool
}

func Recover(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Report, error)
```

Require an exclusive interval on a fresh durable device view. Validate
all reservations with `storagewalfrontiercapture.ValidateBank`. Then
capture the checkpoint and preserve the first exact error with a zero
report. An empty checkpoint returns the established no-published-record
error. Starting a device through bootstrap is a separate operation.

Store the observed checkpoint. For Ready call `ReopenReady`, retaining
its full report. For Resetting call `Advance` for the observed epoch,
retaining its full report. The other path's report stays zero. If the
selected path refuses, preserve the exact lower error and leave `Ready`
false. Set `Ready` after the path completes successfully.

Use actual timed HDD restart images from a banked transaction, an
epoch advance and first initialization. Cross both checkpoint slots
and phase choices, malformed authority, and a second interrupted
recovery. Compare the selected lower path's exact receipts and
whole final images against an independent oracle. Run both lists,
race, vet, tidy, 386, guided inputs and named controls for routing
Resetting through old-WAL replay or skipping Ready recovery.
