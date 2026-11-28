# DB13e4b3b3b3a — Capture the Ready WAL reservation for planning

Bind a read-only view of the admitted WAL to its current Ready
checkpoint. The later B+ retirement planner can use this view to
prepare the transaction at its actual physical commit rank.
[Ready commit](DB12d4-go-wal-ready-commit.md) · [Reservation capture](DB12c2b1-go-wal-reservation.md) · [Retirement image](DB13e4b3b3b2-go-storage-page-retirement-image.md)

Add the Go package `storage-wal-ready-capture`.

```go
type Snapshot struct {
    Checkpoint storagewalcheckpointrecord.Record
    Scan       storagewalscan.Scan
}

func Capture(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch uint64) (Snapshot, error)
```

Use the existing Ready commit epoch range and typed refusals.
Validate the requested epoch first, then capture and select the
checkpoint. Refuse Resetting before epoch mismatch. For a matching
Ready generation, capture the entire legacy WAL reservation once
using the existing reservation capture. Preserve any lower error.
For a damaged tail return the existing `DamagedTailError` with
the exact page and decoder cause. Admit an empty, full or clean
vacant-suffix reservation. The snapshot retains the selected
checkpoint and the scan with its detached ordinary images.

All refusals return a zero snapshot. This operation only reads
the checkpoint and log. The caller owns one stable serialized
interval for capture and the subsequent planning and publication.
Use the same WAL grammar as the current B+ retirement transaction.

Check invalid epochs and malformed checkpoint selections, both
checkpoint slot orientations, exact physical checkpoint-then-log
reads, every read refusal and short block, damaged and full log
histories, detached ownership of images and no writes or flushes.
Run both lists, race, vet, tidy, 386, guided inputs and named
controls for early WAL reads and admitting a damaged tail.
