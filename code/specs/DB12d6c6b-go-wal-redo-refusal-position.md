# DB12d6c6b — Attach the refused record position to redo admission

Expose the position of a transaction or image error during redo
admission. It identifies the physical WAL slot when the input comes
from the contiguous frontier prefix.
[Frontier prefix](DB12d6c6a-go-wal-frontier-prefix.md) · [Redo planner](DB12c1-go-wal-redo-plan.md)

Extend the Go package `storage-wal-redo-plan`.

```go
type RecordError struct {
    Index int
    Cause error
}

func PlanWithPosition(layout storagepagelayout.Layout, records []storagewalrecord.Record) ([]RedoWrite, error)
```

Keep the existing layout-first admission, transaction membership,
data span checks, image widths and commit order. A layout refusal
retains its exact cause with a nil plan. A record refusal returns
a nil plan and a `RecordError` containing the zero-based input index
and the exact cause. Implement `Unwrap` to preserve that cause.
An admitted prefix produces the same ordered, detached plan as
`Plan`, including its nil result when there are no committed writes.

Drive both public entry points through one replay planner. Preserve
the existing `Plan` return values and exact unwrapped error identities.
The input contract stays the same: records are admitted, contiguous
and stable for the duration of the call.

Check first refusal and successful plan parity across duplicate
begins, inactive writes and commits, unknown kinds, out-of-range
pages, bad image widths and admission with unfinished transactions.
Exercise refusals after an earlier successful commit and compare
detachment. Run both lists, race, vet, tidy, 386, guided inputs and
named controls for returning the last record index or losing the
exact cause in the legacy API.
