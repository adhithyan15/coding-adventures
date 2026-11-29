# DB07c3 — Own command IDs across an NVMe queue pair

Compose the submission and completion rings for one controller
queue pair. Track a command ID from host staging through the host
consuming its completion. Allow the controller to complete fetched
commands in a different order from submission.
[Submission doorbell](DB07c2-go-nvme-submission-ring.md) · [Completion phases](DB07c1-go-nvme-completion-ring.md)

Add Go `nvme-queue-pair`.

```go
const MaxOutstanding = 64
type State struct { /* private fields */ }
type Stage uint8
const (
    Submitted Stage = iota + 1
    Fetched
    CompletionPosted
)
type Ownership struct {
    CommandID uint16
    Stage     Stage
}
type View struct {
    Submission nvmesubmissionring.View
    Completion nvmecompletionring.View
    Owned      []Ownership
}

func New(submissionDepth, completionDepth, maxOutstanding int) (State, error)
func HostWrite(state State, command nvmesubmissionring.Command) (State, error)
func RingTailDoorbell(state State) (State, error)
func DeviceFetch(state State) (State, nvmesubmissionring.Command, bool, error)
func DeviceComplete(state State, commandID, status uint16) (State, error)
func HostPoll(state State) (State, nvmecompletionring.Entry, bool, error)
func Snapshot(state State) (View, error)
```

Validate submission depth, completion depth and the outstanding
limit in that order. Preserve each ring's depth error and use
`ErrOutstandingLimit` for values outside one through `MaxOutstanding`.
Refuse an uninitialized state first in each other operation with
`ErrState`.

HostWrite refuses IDs already owned with `ErrDuplicateID` and an
exhausted outstanding limit with `ErrOutstandingFull`, in that order.
Then write to the submission ring and preserve its capacity error.
A successful write owns the ID in `Submitted` even before the
doorbell. RingTailDoorbell publishes all staged commands through
the submission ring and preserves their ownership. DeviceFetch uses
the submission ring's oldest visible entry. A successful fetch moves
its ID to `Fetched`. An empty fetch leaves state unchanged.

DeviceComplete requires an owned ID with `ErrUnknownID` and the
`Fetched` stage with `ErrCommandStage`. It attempts to post the
supplied status and ID to the completion ring, preserving a full-ring
error so the controller can retry. A successful post moves the ID
to `CompletionPosted`. HostPoll uses the completion ring's phase
check. It releases exactly the returned ID after a successful poll.
An empty poll leaves state unchanged.

All refusals preserve the prior state and return a zero result where
applicable. Snapshot owns both ring views and the ownership list in
ascending command-ID order. Every prior state remains independently
readable. Verify against an independent lifecycle model and exact
physical ring diff across bounded histories, including multiple
outstanding IDs, fetch ordering, out-of-order completion, wrap, full
completion credits, duplicate refusals in all stages, and reuse after
polling. Run both build lists, race, vet, tidy, 386, guided inputs and
named controls for releasing an ID at post or completing an unfetched
command.
