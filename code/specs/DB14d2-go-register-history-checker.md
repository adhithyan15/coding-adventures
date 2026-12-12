# DB14d2 — Check a bounded single-key history

Find a sequential replay that preserves the observed real-time
order and every completed read of one key. Keep an exact replay
witness for histories that pass.
[Client history order](DB14d1-go-client-history-order.md)

Add the Go package `storage-register-history`.

```go
const MaxOperations = 8

type Value struct {
    Present bool
    Bytes   string
}

type Kind uint8
const (
    Get Kind = iota + 1
    Put
    Delete
)

type Operation struct {
    Interval storageclienthistoryorder.Interval
    Kind     Kind
    Value    Value
}

type OperationError struct {
    Index int
    Cause error
}

type Result struct {
    Admitted bool
    Order    []int
}

func Check(initial Value, operations []Operation) (Result, error)
```

The model closes over one key. A Get carries its observed optional
value, a Put carries its new present value and a Delete carries a
zero `Value`. Bytes are compared exactly, including empty present
values and arbitrary octets. An absent value has empty bytes.

Refuse an oversized history with `ErrCapacity` before other
checks. Refuse an invalid initial value with `ErrInitial`. Admit
all intervals through the lower predecessor operation and preserve
its exact error. Then validate each operation's kind and value in
input order. Return `OperationError` with the zero-based input index
and `ErrKind` or `ErrValue`. `Unwrap` exposes the exact cause.
Each refusal returns a zero result.

Starting with the supplied value, consider each unused operation
whose predecessor mask is satisfied. A Get is a legal next step
when its observation equals the current value. A Put sets the
current value, and a Delete clears it. Use input index order at
each search step. A complete replay returns `Admitted` and the
lexicographically first order of input indexes. The empty history
is admitted with a nil order. An admitted order is detached. If
there is no compatible complete replay, return a zero result with
nil error.

Compare all short histories to an independent permutation oracle.
Exercise non-overlapping and overlapping reads and writes, deletion
and empty present values, no-witness histories and witness stability
across repeated calls. Run both lists, race, vet, tidy, 386, guided
inputs, and named controls for permitting a stale read or ignoring
a real-time predecessor.
