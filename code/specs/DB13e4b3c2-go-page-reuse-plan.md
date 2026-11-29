# DB13e4b3c2 — Preflight clearing one retired B+ page

A reusable page must be outside the reachable tree and every current
WAL image. Prove the same fences for its ownership cell. Prepare the
new ownership record while the device still holds the retired state.
[Reuse boundary](DB13e4b3c1-go-page-reuse-boundary.md) · [Tree references](DB13e4b3a-go-bplus-page-references.md) · [Ready WAL snapshot](DB13e4b3b3b3a-go-ready-wal-capture.md)

Add the Go package `storage-bplus-page-reuse-plan`.

```go
type Request struct {
    Epoch              uint64
    TxID               uint64
    CatalogID          int64
    PageID             int64
    Managed            storagepageownershipplacement.PageRange
    Cells              storagepageownershipplacement.PageRange
    ExpectedGeneration uint64
}

type Plan struct {
    Checkpoint storagewalcheckpointrecord.Record
    PageID     int64
    CellID     int64
    Ownership  storagepagelifecycle.State
    Records    []storagewalrecord.Record
}

func Prepare(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request Request) (Plan, error)
```

Capture the legacy Ready WAL with the caller epoch first. Require three
free slots using the existing WAL capacity error. Map the candidate
managed page to its ownership cell with the admitted layout and mapping.
Reject any captured WAL page-image record targeting the page or its cell,
including an image from an unfinished transaction. Use `ErrWALReference`.

Inspect live-tree references to the page and then to its ownership cell
using the admitted tree reference check. Return `ErrProtectedPage` or
`ErrProtectedCell` for a protected target. Capture the ownership state
only after both tree checks. Preserve the lower device and format errors.

Use the reuse boundary to obtain the exact next state for the requested
generation. Encode a full ownership page with the original managed page ID
and that state. Submit the single cell replacement to the existing WAL
preparer against the complete captured prefix. Return the detached three
records, selected checkpoint, page IDs, and reusable ownership state only
after admission succeeds.

The caller holds one stable serialized device view through later clearing
and ownership publication. This phase makes no writes or flushes. It returns
the first refusal and a zero plan. Reader lifetime and physical clearing
belong to the caller's subsequent phases. A caller retries after resolving
any outstanding recovery and captures a new view.

Compare the exact admitted record and ownership bytes to an independent
encoder. Check unreachable and protected pages, wrong generation and epoch,
an ownership cell that is a live tree page, incomplete and closed WAL
references, insufficient slots, damaged tails and the first physical fault
in each read phase. Verify both lists, race, vet, tidy, emulated 386, guided
inputs and controls for ignoring an unfinished WAL reference or skipping
the protected-cell check.
