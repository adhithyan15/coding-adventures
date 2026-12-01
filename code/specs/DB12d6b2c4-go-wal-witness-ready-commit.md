# DB12d6b2c4 — Apply data after an acknowledged WAL witness

Gate the new publication path on the current Ready checkpoint.
Apply its detached ordinary record images after every log slot,
including the final witness, acknowledges.
[Witnessed publication](DB12d6b2c3-go-wal-witness-publication.md) · [Legacy Ready commit](DB12d4-go-wal-ready-commit.md) · [Redo apply](DB12c2a-go-wal-redo-apply.md)

Add the Go package `storage-wal-witness-ready-commit`.

```go
type Result struct {
    Checkpoint  storagewalcheckpointrecord.Record
    Publication storagewalwitnesspublication.Result
    Data        storagewalredoapply.Receipt
}
func Commit(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout,
    epoch, txID uint64, images []storagewalpreparecommit.PageImage) (Result, error)
```

Use the legacy Ready epoch range and error identities. Capture
the durable checkpoint, preserve its error and refuse Resetting
or an epoch mismatch in the legacy order. Those refusals return
the zero result.

Publish the transaction through the witness publication package.
Preserve the selected checkpoint, the exact publication receipt
and the first lower error. If it completes, replay the ordinary
records from its published plan through the data pager. Preserve
the exact data receipt and error. The caller holds the same
stable serialized interval across the checkpoint, log, witness
and data effects.

For every log page and final witness write or barrier refusal,
require zero data writes or flushes and check the precise
retained receipt. Exercise the fully durable witness with lost
acknowledgement. After data replay starts, cross every write
and barrier, checking the acknowledged witness and the durable
data prefix. Check stale and Resetting epochs and compare all
raw data, log and checkpoint bytes using an independent model.

Run both lists, race, vet, tidy, 386, coverage-guided inputs and
clean controls for writing before the witness acknowledgement
or dropping the acknowledged receipt after data refusal. The
separate recovery item qualifies reopening the witnessed format.
