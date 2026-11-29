# DB12d6c7a — Clear only the unprotected WAL suffix

Zero the log slots outside a previously admitted frontier. A partial
clear leaves the protected prefix available for the next restart.
[Ready frontier admission](DB12d6c6c-go-wal-frontier-admission.md)

Add the Go package `storage-wal-frontier-clear`.

```go
type Receipt struct {
    FirstPage     int64
    BlocksWritten int64
    Acknowledged bool
}

func ClearSuffix(device blockdevicecontract.Device, log, data storagepagelayout.Layout, lastCommitLSN uint64) (Receipt, error)
```

The caller has admitted a durable Ready frontier and its protected
redo plan for these layouts. The caller holds the same stable
interval across admission and clearing. Reconcile dissenting banks
before clearing and start with no unrelated pending device writes.

Validate the layouts with `storagewaldatalayout.Validate`. Allow
rank zero or a rank from two through the log page count. Return
`storagewalfrontierprefix.ErrFrontierRank` for other ranks. Open
the log pager to validate the device geometry. Preserve each
preflight error and return a zero receipt on refusal.

Begin at the zero-based page equal to the protected rank. Report
that page as `FirstPage`. Write one zero block to each block
from that page through the end of the log, in physical order.
Count each successful write and stop at the first lower refusal.
Flush once at the end and set `Acknowledged` after success. A rank
equal to the reservation size has an empty suffix and returns an
acknowledged zero-write receipt without issuing a barrier.

Perform no reads from the log or any other stored region. Preserve
all protected WAL, data, checkpoint and frontier bytes. After a
failed write or barrier, restart on the durable device and repeat
admission before retrying. An ordinary cut changes only the
unprotected suffix, and another complete clear is idempotent.

Check exact ranges, every scripted lower write refusal, the empty
suffix, invalid layouts and ranks, and actual HDD barrier cuts.
Verify whole-device images through two sequential restarts with
corrupt suffix bytes and both frontier orientations. Run both lists,
race, vet, tidy, 386, guided inputs, and named controls for clearing
the final protected page or acknowledging past a failed barrier.
