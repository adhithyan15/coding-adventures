# DB13e4b3b3a — Map managed page IDs to ownership cells

Pair a contiguous managed page range with a separate range of
ownership cells inside one WAL data reservation. A later
transaction can address a tree image and its ownership cell
through the same relative page namespace.
[Ownership cell](DB13e4b3b2-go-storage-page-ownership-cell.md) · [Data layout](DB11a-go-page-addressing.md)

Add the Go package `storage-page-ownership-placement`.

```go
type PageRange struct {
    First int64
    Count int64
}
func CellID(data storagepagelayout.Layout, managed, cells PageRange, pageID int64) (int64, error)
```

Validate the underlying data layout first and preserve its exact
error. Admit the managed range and cell range in that order.
Require a nonnegative first page, a positive count and a range
contained in the data reservation. Use `ErrManagedRange` and
`ErrCellRange` for their respective failures. Calculate remaining
capacity by subtraction before adding end points.

Require equal counts with `ErrCount`, then disjoint intervals
with `ErrOverlap`. Two intervals may touch at an exclusive
end. Require the candidate in the managed interval with
`ErrManagedPage`. The corresponding cell ID is the first
cell ID plus the candidate's ordinal in its managed range.
Return zero and the first error on refusal. Relative page
zero is a valid result.

Placement performs no I/O. A later admission checks the current
tree references and ownership states before using this mapping
to commit an edit.

Compare all ranges and candidates across small valid reservations
with an independent set model. Cross malformed layouts, negative
and maximum integers, ranges that touch, reverse interval order,
equivalent sizes, out-of-range candidates and distinct physical
offsets. Run both lists, race, vet, tidy, 386, guided inputs and
clean controls for permitting overlap or shifting the cell ordinal.

## Local verification

Commit `66f57f39a5e` matched 441,098 independent small-range and
candidate decisions and checked the portable address extremes.
Both lists reached 100% statement coverage. Race, vet, tidy,
Linux/386, Windows/amd64 compilation, 100,000 guided inputs and both
named controls passed. Discovery preserved 6,073 package rows and
6,072 Linux recipes and added two expected edges.
