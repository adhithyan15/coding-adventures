# DB12d6c5b1 — Reconcile the durable frontier banks

Keep the selected bank intact while repairing the other bank.
Both banks must agree before replay or suffix clearing.
[Bank capture](DB12d6c5b-go-wal-frontier-bank-capture.md) · [Bank selector](DB12d6c5a-go-wal-frontier-bank-selection.md) · [Three-copy reconciliation](DB12d6c4-go-wal-frontier-reconcile.md)

Extend `storage-wal-frontier-reconcile` with bank reconciliation.

```go
type BankReport struct {
    Observed        storagewalfrontierbankselection.Selection
    Attempted       bool
    LastSlot        int64
    WrittenBlocks   int64
    ConfirmedRepairs int
    Confirmed       bool
}

func ReconcileBank(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record) (BankReport, error)
```

The caller supplies a durable view and holds one serialized interval
across checkpoint and WAL admission, reconciliation and later effects.
After interruption, restart the device and repeat admission against
the durable state before retrying.

Capture both banks at the expected epoch. Preserve the first capture
error and a zero report. Require the selected record to equal
`expected` with the existing `ErrFrontierChanged`. Include the selected
bank and observed mask after admission. Return `Confirmed` without
writes or flushes when all four copies match.

Write the exact selected frame padded with zeros to each nonmatching
slot in increasing physical slot order. Keep the selected bank and all
agreeing copies intact. Flush after each complete write before starting
the next slot. Preserve the first lower error and the last attempted
slot, its successfully written block prefix, and the number of repair
barriers that acknowledged. Set `Confirmed` only after every required
repair acknowledges. A retry writes only the copies that still disagree
after restart.

Cross all four possible missing-copy positions and both selected banks,
with zero, one or two required repairs. Include an earlier completed
bank and an interrupted second copy. Apply every lower write and
barrier cut to each required repair in the timed HDD. Verify exact
receipts, the retained selected bank, the reopened source rank and
eventual four-copy equality. Run both lists, race, vet, tidy, 386,
guided inputs and named controls for writing an agreeing slot or
confirming after a partial repair.
