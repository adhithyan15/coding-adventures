# DB12d6c8b — Publish one transaction through a banked frontier

Advance the banked commit rank only after the complete new
transaction is durable in WAL. Start data replay after every
frontier copy has acknowledged.
[Append admission](DB12d6c8a-go-wal-frontier-append-admission.md) · [Bank publication](DB12d6c5c-go-wal-frontier-bank-publication.md)

Add the Go package `storage-wal-frontier-commit`.

```go
type Result struct {
    Before   storagewalfrontieradmission.Snapshot
    Log      storagewalpublishcommit.Result
    Frontier storagewalfrontierbankpublication.Report
    Data     storagewalredoapply.Receipt
    Applied  bool
}

func Commit(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch, txID uint64, images []storagewalpreparecommit.PageImage) (Result, error)
```

The caller keeps the requested images stable and holds one
exclusive interval with no unrelated pending writes. Validate
the requested portable nonzero epoch with the existing Ready
error. Admit the Ready checkpoint, reconciled frontier and
empty suffix through the append admission operation. Require
the selected checkpoint epoch to match the request with
`storagewalreadycommit.ErrCheckpointEpoch` and room to advance
the frontier generation with `ErrGenerationExhausted` from the
bank publisher. These refusals return zero result before writes.

Publish the transaction using the existing WAL publisher.
Preserve the ready snapshot and the exact WAL receipt. Upon
successful WAL publication, use its actual final Commit LSN
and the previously admitted frontier record to publish all
four frontier copies. Preserve its exact receipt and error.

Apply the new committed records through the existing WAL redo
entry point after frontier publication succeeds. Keep the exact
data replay receipt. Set `Applied` only after that replay
completes. On any refusal stop before later stages and preserve
the first exact cause. The frontier receipt carries the
acknowledgement of the committed rank even when data replay
needs recovery.

Across physical cuts before a new complete bank is durable,
reopening preserves the prior rank. A surviving complete new
bank can authorize the new rank during recovery even when the
interrupted caller lacks acknowledgement. Verify the protected
prefix, old or new data after reopen, exact receipts, and no
data effects before frontier acknowledgement. Cover a valid
unprotected suffix, stale epoch, exhausted generation, invalid
images and capacity. Run both lists, race, vet, tidy, 386,
guided inputs, and named controls for publishing data early
or extending the wrong rank.
