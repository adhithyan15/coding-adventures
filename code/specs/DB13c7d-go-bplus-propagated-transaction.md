# DB13c7d — Commit a deeper B+ update through the WAL

A deeper edit can change a leaf, several ancestors, and the
persisted root. Capture one path and commit all planned images
under one Ready checkpoint epoch.
[Write propagation](DB13c7c2-go-bplus-write-propagation.md) · [Ready commit](DB12d4-go-wal-ready-commit.md) · [WAL reopen](DB12d5-go-wal-reopen.md)

Add the Go package `storage-bplus-propagated-transaction`.

```go
type Result struct {
    PlannedRootID int64
    Allocations   int
    Commit        storagewalreadycommit.Result
}

func Upsert(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID int64, key, value []byte, available []int64) (Result, error)
```

Use catalog CapturePath to observe the existing root and visited
pages. Preserve every error. Pass those exact bytes, the update
and the caller's allocation list to the pure propagation planner.
Preserve every planner refusal.

In allocation list order, read only the first Plan.Allocations
targets through the data pager. Open that pager when there are
targets to check. Preserve the exact pager error. Every allocated
page must be all zero. Use the existing root transaction's
`ErrAllocatedPageOccupied` for a nonzero byte. Any capture,
planning or allocation refusal returns a zero Result and issues no
writes or flushes.

Pass the ordered images and transaction ID directly to Ready
commit once. Return the planned root ID, consumed allocation
count, and exact lower commit receipt and error. Those proposed
values describe the requested plan. A caller that loses an
acknowledgement restarts and reopens the WAL before reading the
catalog. Keep the device and input bytes stable over the whole
exclusive sequential interval.

Exercise a tree that absorbs leaf splits and then grows at least
one more level. Compare lookups and ordered leaf scans with a
sorted reference map after every admitted edit. Check that the
WAL image sequence matches the plan, and check all mutated data
pages and neighboring bytes after restart. Inject failures at
writes and flushes, including complete commit with lost response,
then reopen on both original and newer durable data. Cross invalid
paths, vacant catalogs, read errors and occupied allocations.
Run both lists, race, vet, guided inputs and clean controls for
bypassing a vacant-page check and omitting a changed parent image.

## Local validation

Commit `4691bb62ef1` matched 460 independent before-and-after cut
histories across all 230 block writes and barriers of a cascading
split. The model reopened the real sparse memory device through Ready
startup and compared every data and checkpoint byte, point lookups
and the entire ordered leaf scan. Allocation-read refusals and occupied
allocations were retained as exact tests.

Both build command lists reached 95.5% statement coverage on Linux.
The second pager-open error requires a geometry change between two
calls. The block-device contract fixes the geometry for this operation.
Race, vet, Linux/386, tidy, and 100,000 guided executions passed. The
clean controls passed and both mutations failed at their named witnesses.
Build discovery added exactly the 44 declared graph edges and preserved
all previous recipes.
