# DB13c6b — Commit a root-leaf update as one WAL transaction

Build the first writable B+ path over the verified storage
layers. Seed an empty root, edit a single root leaf, or publish
its first split with one catalog change.
[Root write plan](DB13c6a-go-bplus-root-write-plan.md) · [Ready-epoch commit](DB12d4-go-wal-ready-commit.md) · [Catalog lookup](DB13c5b-go-bplus-catalog-lookup.md)

Add the Go package `storage-bplus-root-transaction`.

```go
type Result struct {
    PlannedRootID int64
    Commit        storagewalreadycommit.Result
}

func Seed(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID, rootID int64) (Result, error)
func Upsert(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, destinations storagebplusrootwriteplan.Destinations, key, value []byte) (Result, error)
```

Open the data pager and read the requested relative catalog
page. Preserve every pager and catalog decode error.

Seed requires a vacant catalog, using `ErrCatalogOccupied`
otherwise. Use the root plan's Seed with the physical catalog
width and both IDs. Preserve its error. Read the planned
root destination and require all its bytes to be zero.
Use `ErrAllocatedPageOccupied` for a nonzero byte.

Upsert requires a root, using the planner's `ErrRootMissing`
for vacancy. Reject a root equal to the catalog using the
planner's `ErrPageAlias`. Read the observed root, then build
the root update plan from the captured images. Preserve exact
pager and planner errors. On the four-image split path, read
the new right leaf and new internal root in that order and
require each to be all zero. Use `ErrAllocatedPageOccupied`.
Unused destination IDs are ignored on a fitting edit.

Every planning refusal returns zero Result and performs no
writes or flushes. Once the complete plan and allocated targets
are admitted, pass its ordered images and transaction ID
directly to the Ready-epoch WAL commit. Return the plan's root
ID and the exact lower receipt and error. The planned ID
identifies the proposed result. A caller that loses an
acknowledgement reopens and recovers before reading the
catalog. The caller supplies a sequential interval and keeps
its input bytes stable.

On the memory backend, initialize the checkpoint, seed the
catalog, fill and split the root. Verify normal and reopened
lookup through the catalog, full leaf order and exact WAL image
order. Inject each distinct failed write or barrier through
the same block interface. Check refused allocations and
malformed catalog/root bytes, and recover to the complete
original or new tree. Run both build lists, coverage, race,
vet, guided inputs and clean mutation controls for overwriting
an occupied allocation target and omitting the catalog update.

## Local verification

The implementation is in `62eba6298cb`. An independent model
matched 506 complete and interrupted split histories in two
physical layouts. It checked every write and barrier before
and after effect, exact WAL record order, all media before
and after recovery, catalog lookup and an ordered leaf scan.
The retained tests also check read refusal at both allocation
targets and leave the whole device unchanged on refusal.

Both command lists passed at 100% statement coverage with
race, vet, tidy and both clean mutation controls. The runtime
passed 100,000 guided inputs and emulated Linux/386.
