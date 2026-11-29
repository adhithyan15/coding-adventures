# DB13e4b3c3 — Clear a retired B+ page and publish reusable ownership

The allocator can reuse the page after its old bytes have been cleared
durably and its reusable ownership has been published. Keep the
generation fixed until the allocator reserves the page again.
[Read-only preflight](DB13e4b3c2-go-page-reuse-plan.md) · [Ownership lifecycle](DB13e4b3b1-go-storage-page-lifecycle.md)

Add the Go package `storage-bplus-page-reuse`.

```go
type Result struct {
    Checkpoint     storagewalcheckpointrecord.Record
    ClearAttempted bool
    WrittenBlocks  int64
    Cleared        bool
    Commit         storagewalcommit.Result
    Reusable       bool
    PageID         int64
    Ownership      storagepagelifecycle.State
}

func Reuse(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request storagebpluspagereuseplan.Request) (Result, error)
```

The caller holds one serialized device, allocator and tree interval
through preflight, clearing and ownership publication. No earlier
reader can still access this retired generation. A later package
will establish that reader lifetime with actual concurrent tasks.

Prepare the complete reuse plan internally before writing. Preserve the
first lower refusal and the zero result. Open the data pager, prepare a
zero-filled full page for the admitted managed page, and retain the
selected checkpoint. Attempt exactly one full-page clear using page I/O
and preserve its exact successfully written block prefix. Flush once
after a complete write. Set `Cleared` only after this barrier acknowledges.

After the clear acknowledges, append the three admitted ownership
records in order, retaining the same receipt semantics as the existing
WAL commit. A failed append ends the call before redo. After all
three append barriers acknowledge, replay the ownership image.
Set `Reusable`, `PageID` and `Ownership` only after the ownership
barrier acknowledges. Preserve the exact first lower error and every
available receipt. These success fields are zero on an error.

After a durable restart, old retired ownership keeps a fully or partially
cleared page unavailable to allocation. A complete ownership Commit
recovers reusable ownership only after the page-clearing barrier.
Legacy reopen preserves its typed damaged-tail refusal with no data
effects. If a clean unfinished transaction contains a reference to the
ownership cell, resolve its remaining WAL and checkpoint boundary
before attempting reuse again.

On actual timed HDD media, cut each write and barrier of the clear,
WAL and ownership page. Include short reads and a lost acknowledgement
after all bytes persisted. Check every exact raw field, old and new
ownership after reopen, the zero data page whenever reuse is durable,
and successful idempotent recovery. Hold adjacent sectors, catalog,
retained tree pages and unrelated WAL records fixed. Run both lists,
race, vet, tidy, emulated 386, guided inputs and controls for appending
before the zero barrier or reporting reuse before the ownership barrier.
