# DB13e4b3b3b3b — Admit a B+ retirement and its ownership image

Bind a reachable empty-leaf edit to the current Ready epoch, live
page generation and physical commit rank. Prepare the left sibling,
parent and ownership images as one legacy WAL transaction.
[Ready capture](DB13e4b3b3b3a-go-ready-wal-capture.md) · [Tree capture](DB13e4b1-go-bplus-empty-right-capture.md) · [Retirement image](DB13e4b3b3b2-go-storage-page-retirement-image.md) · [Protected references](DB13e4b3a-go-bplus-page-references.md)

Add the Go package `storage-bplus-owned-retirement-plan`.

```go
type Request struct {
    Epoch              uint64
    TxID               uint64
    CatalogID          int64
    Key                []byte
    Managed            storagepageownershipplacement.PageRange
    Cells              storagepageownershipplacement.PageRange
    ExpectedGeneration uint64
}

type Plan struct {
    Checkpoint  storagewalcheckpointrecord.Record
    RetiredPage int64
    Ownership   storagepagelifecycle.State
    Records     []storagewalrecord.Record
}

func Prepare(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request Request) (Plan, error)
```

Capture the selected Ready WAL first. Require five free WAL slots
and preserve `ErrInsufficientSlots`. Capture the complete tree and
its empty-right-leaf removal. Map the retired relative page to its
cell, and use existing reference inspection to confirm the cell is
outside the protected live tree and catalog. Refuse a protected cell
with `ErrProtectedCell`. Capture the checked ownership cell.

The ordinary prefix has consecutive physical ranks. Bind the new
retirement to the selected epoch and `len(prefix.Records) + 5`.
Prepare the encoded retirement image for the exact expected live
generation. Submit left sibling, parent and ownership in that order
to existing WAL preparation. Return the detached admitted records,
retired ID, new ownership state and selected checkpoint. Preserve
the first lower error and return the zero plan on every refusal.

The caller holds one stable serialized device view across these
reads and through later publication. This operation has no writes
or flushes. Its caller owns the atomic publication and its receipts.

Compare exact read order and all three independently encoded images.
Cross stale epochs and generations, insufficient slots, a damaged
or invalid WAL prefix, bad placement, a protected ownership cell,
and failures from each read phase. Check the exact original page ID
inside the ownership frame and the actual commit rank after Begin
and three images. Run both lists, race, vet, tidy, 386, guided inputs
and clean controls for bypassing a protected cell or storing an early
commit rank.
