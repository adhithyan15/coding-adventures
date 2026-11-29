# DB07b1 — Compare FIFO and shortest-service HDD dispatch

Choose one pending logical block at the current head and clock.
Compare arrival order with the cost of seek, rotational wait
and transfer.
[HDD timing](DB06b2d2-go-hdd-seek-timing.md) · [Request queue](DB07a-go-storage-io-queue-state.md)

Add the Go package `hdd-dispatch-selection`.

```go
type Policy uint8
const (
    FIFO Policy = iota + 1
    ShortestService
)

type Decision struct {
    Index  int
    Block  int64
    Timing hddseektiming.Result
}

type CandidateError struct {
    Index int
    Cause error
}

func Choose(geometry hddgeometry.Geometry, current hddseektiming.State, policy Policy, blocks []int64) (Decision, error)
```

The blocks are in pending arrival order. Several requests may
target the same block. Refuse an unknown policy with `ErrPolicy`.
Then require one through `storageioqueuestate.MaxDepth` blocks
with `ErrPending`. Admit the geometry before checking each block
in input order through its locator. Return a `CandidateError`
with the first invalid input index and exact block cause.
`Unwrap` exposes that cause.

For FIFO, plan the first block using the existing HDD timing
operation and return its exact decision or lower error. For
ShortestService, plan each candidate separately from the same
starting head and clock. Among feasible transfers choose the
least total ticks. Preserve the lowest input index on a tie.
Ignore a candidate whose transfer would exhaust the modeled
clock. If none fits, return the existing `ErrClockOverflow`.
Preserve any other timing error directly.

Every refusal returns a zero decision. Return the selected
block and exact lower timing receipt. The call leaves the
pending slice and media untouched. A later adapter can apply
this decision to a queued request and advance the simulated head.

Compare independent timing and selection models over short
histories, repeated blocks, ties, mixed feasible candidates,
invalid addresses, and portable clock boundaries. Run both
lists, race, vet, tidy, 386, guided inputs, and named controls
for choosing the newest tie or omitting rotational cost.
