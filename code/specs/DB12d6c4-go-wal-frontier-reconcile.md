# DB12d6c4 — Restore matching WAL frontier copies before replay

Repair the one dissenting frontier copy after the caller has admitted a
Ready checkpoint and checked the selected frontier against the WAL.
Reconfirm that the same exact record still has quorum before touching
its mirror.
[Physical capture](DB12d6c3-go-wal-frontier-capture.md) · [Quorum](DB12d6c2-go-wal-frontier-quorum.md)

Add the Go package `storage-wal-frontier-reconcile`.

```go
type Report struct {
    Observed      storagewalfrontierquorum.Selection
    Attempted     bool
    Slot          int64
    WrittenBlocks int64
    Confirmed     bool
}

func Reconcile(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record) (Report, error)
```

The caller holds a stable serialized interval from WAL admission through
this operation. Reads must reflect durable bytes. After a failed write or
barrier, obtain a fresh view from the device's recovery boundary before
repeating admission and reconciliation. Volatile writes from a failed
attempt are outside that capture contract.

Use the existing capture at `expected.Epoch`. Preserve its exact error and
the zero report. If the selected record differs from `expected`, refuse
with `ErrFrontierChanged` and the zero report before writes. Return the
selected positional evidence in `Observed`. If all three copies match,
return `Confirmed` with no writes or flushes.

Otherwise encode the exact quorum record, pad a complete page with zeros
and write only the unmatched slot using page I/O. Preserve the first
write error and the exact successfully written block count. Attempt one
flush after a complete write. Set `Confirmed` only once that barrier
acknowledges, preserving the exact error on refusal. `Attempted` and
`Slot` describe the write request, including a first-block refusal.
A successful operation enables the caller's subsequent WAL replay or tail
clearing under the already admitted rank.

Cross the unmatched copy position, earlier and later adjacent minorities,
malformed pages, spare padding, all-matching media and an expected record
mismatch. In actual timed HDD media, cut every write or flush position,
including lost acknowledgement after all bytes persist. After restart the
same record retains quorum. Re-admit and resume to three precise copies.
Verify that neither agreeing copy nor surrounding reservations change.
Run both lists, race, vet, tidy, 386, guided inputs, and named controls
for altering an agreeing slot or confirming before a failed flush.
