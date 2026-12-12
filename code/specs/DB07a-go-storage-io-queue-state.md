# DB07a — Track queued and active storage requests

Model the lifetime of each storage request before modeling controller
rings, interrupts or device timing. Dispatch requests in FIFO order.
Allow an active request to complete before older active requests.

Add the Go package `storage-io-queue-state`.

```go
const MaxDepth = 64

type State struct { /* private fields */ }

type View struct {
    Depth   int
    Pending []uint64
    Active  []uint64
}

func New(depth int) (State, error)
func Submit(state State, id uint64) (State, error)
func Dispatch(state State) (State, uint64, error)
func Complete(state State, id uint64) (State, error)
func Snapshot(state State) (View, error)
```

Require a depth from one through `MaxDepth` at construction,
with `ErrDepth` otherwise. The zero state is uninitialized.
Every other function checks for an initialized state first
and returns `ErrState` on refusal.

Submit requires a request ID from one through 9,007,199,254,740,991
with `ErrRequestID`. Refuse IDs present in either collection with
`ErrDuplicate` before checking capacity. Capacity counts pending
and active requests together. Report `ErrFull` when another
request would exceed that depth. A successful submit appends to
the pending queue.

Dispatch moves the oldest pending ID to the end of the active
list and returns that ID. An empty pending queue returns
`ErrNoPending` and zero ID. Complete validates the request ID
then removes it from anywhere in the active list. Return
`ErrNotActive` when that ID is absent from the active list.
A completed ID is available for a later submission.

Each refusal preserves the exact prior state. Successful transitions
leave earlier states unchanged. Snapshot returns detached lists in
pending FIFO order and active dispatch order. Empty lists are nil.
Take no media action in this package. Later device models assign
request timing, durability and completion notifications.

Compare all short histories against an independent queue model.
Exercise full depth, out-of-order completion, ID reuse, competing
refusals and detached observations. Run both lists, race, vet, tidy,
386, guided inputs and named controls for dispatching the newest
request or freeing capacity before an active request completes.
