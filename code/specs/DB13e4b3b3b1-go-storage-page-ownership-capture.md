# DB13e4b3b3b1 — Read one persisted page ownership cell

Map a candidate page to its ownership cell and verify the
identity and lifecycle state stored there. The caller can later
use that state to admit one ownership transition.
[Placement](DB13e4b3b3a-go-storage-page-ownership-placement.md) · [Cell format](DB13e4b3b2-go-storage-page-ownership-cell.md) · [Page I/O](DB11b-go-page-io.md)

Add the Go package `storage-page-ownership-capture`.

```go
type Snapshot struct {
    CellID int64
    State  storagepagelifecycle.State
}
func Capture(device blockdevicecontract.Device, data storagepagelayout.Layout,
    managed, cells storagepageownershipplacement.PageRange, pageID int64) (Snapshot, error)
```

Resolve the cell ID through the placement contract first. Open
the same data pager and read exactly the corresponding relative
page. Decode it against the original managed page ID. Preserve
the first exact lower error and return the zero snapshot on
refusal.

Return the mapped cell ID and decoded lifecycle state. A vacant
cell returns its mapped ID and unallocated state. The operation
uses one stable serialized device view and only reads that cell.
Later ownership admission will pair this observation with the
tree and WAL boundary.

Compare exact physical read traces across offsets and block
widths. Check boundary IDs, mapped cell zero, a malformed or
aliased cell, invalid placement before device effects, every
lower read failure and short block, and durable restart after
a detached volatile replacement. Run both lists, race, vet, tidy,
386, guided inputs and clean controls for reading the managed
page rather than its cell or accepting another page's state.

The stable reader entry point requires a complete page at the data
layout's configured width before decoding ownership. It preserves the
reader error and the ownership codec's width refusal with an empty snapshot.
