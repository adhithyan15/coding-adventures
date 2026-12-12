# DB12d6c6a — Read WAL slots through a durable frontier

Capture the ordinary WAL records through the durable commit rank.
The frontier is a read bound even when data exists beyond it.
[Frontier bank selection](DB12d6c5a-go-wal-frontier-bank-selection.md)

Add the Go package `storage-wal-frontier-prefix`.

```go
type SlotError struct {
    Page  int64
    Cause error
}

func Read(device blockdevicecontract.Device, log, data storagepagelayout.Layout, lastCommitLSN uint64) ([]storagewalrecord.Record, error)
```

The caller supplies the rank from an admitted frontier and keeps the
device view stable for the read. Validate the log and data through
`storagewaldatalayout.Validate`. Permit rank zero or ranks from two
through the log reservation size. Refuse other ranks with
`ErrFrontierRank` before opening the pager. Open the pager on the
log layout, preserving its error. Rank zero returns a nil record slice
after successful open with no block reads.

Read pages zero through rank minus one in order. Read each page once
through the pager and decode it with `storagewalpageslot.DecodePage`.
For each page preserve a read or decode refusal first, then refuse a
vacant slot with `ErrMissingRecord`, then require the record's LSN to
equal the one-based page rank with the existing
`storagewalscan.ErrSequence`. Require the last record to be a Commit,
with `ErrCommitAnchor` for another kind. Return each slot failure as
a `SlotError` carrying the zero-based page and exact cause. Implement
`Unwrap` to preserve cause identity. Every refusal returns a nil record
slice and stops below the next page.

Success returns the detached records through and including the Commit.
Never read later WAL slots, read any data blocks, write, or flush.
Transaction membership and image shape are validated by the redo
planner before recovery gains authority to change the device.

Verify zero rank, both rank boundaries, misranked records, missing and
damaged slots, and final Begin and page-image records. Check exact block
traces through read errors and wrong-width blocks. Qualify records through
restart with valid bytes and corruption beyond the bound. Run both lists,
race, vet, tidy, 386, guided inputs, and named controls for reading past
the frontier or admitting a non-Commit anchor.
