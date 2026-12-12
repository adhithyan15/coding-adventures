# DB14d1 — Admit the real-time order of completed client operations

Derive the constraints that a sequential replay must respect from
the begin and end events recorded by concurrent clients.
[Parallel worker batches](DB14c2-go-parallel-worker-execution.md)

Add the Go package `storage-client-history-order`.

```go
const MaxOperations = 64

type Interval struct {
    Begin uint64
    End   uint64
}

type IntervalError struct {
    Index int
    Cause error
}

func Predecessors(intervals []Interval) ([]uint64, error)
```

Reject more than `MaxOperations` intervals with `ErrCapacity`.
Return a nil result for an empty history. Validate complete
intervals in input order. For each interval require a begin rank
from one through 9,007,199,254,740,991, then an end rank in that
range. Use `ErrBegin` and `ErrEnd`. Require begin before end
with `ErrInterval`. Then require both ranks to be unique across
all earlier intervals, with `ErrDuplicateEvent`. Return each
interval refusal in an `IntervalError` with its zero-based index
and exact cause. `Unwrap` exposes the cause. Return nil masks on
refusal.

For each operation in input order return a mask whose bit at
index j is set exactly when operation j ended before this
operation began. Each mask contains all observed predecessors.
Overlapping operations have no edge in either direction. The
input slice remains unchanged and masks belong to the caller.
Ranks need only preserve event order and can omit other events.

Compare independent short histories and permuted input orders.
Cover competing refusals, sparse ranks, equal endpoints, all
64 mask bits and ownership across repeated calls. Run both lists,
race, vet, tidy, 386, guided inputs and named controls for forcing
an order between overlapping operations or losing bit 63.
