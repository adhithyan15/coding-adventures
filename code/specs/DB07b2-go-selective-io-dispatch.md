# DB07b2 — Dispatch a selected pending I/O request

Activate the scheduler's chosen request while preserving the other
requests' arrival order. Keep the same outstanding credits and the
existing ability to complete active requests independently.
[Bounded request queue](DB07a-go-storage-io-queue-state.md) · [HDD dispatch decision](DB07b1-go-hdd-dispatch-selection.md)

Extend Go `storage-io-queue-state`.

```go
func DispatchAt(state State, index int) (State, uint64, error)
```

Check state first using `ErrState`. An empty pending list returns
`ErrNoPending`. An index outside the pending list returns
`ErrPendingIndex`. Return the exact prior state and zero ID on a
refusal. On success remove the chosen entry, shift the remaining
pending requests left in their original order and append the chosen
ID to the active list. Release its outstanding credit on completion.
Earlier states remain valid and detached snapshots preserve both
orders.

Share this transition with the existing FIFO `Dispatch`, which still
chooses pending index zero and keeps its established errors and output.
Verify all request positions, invalid indexes including negative and
maximum integers, retained prior states, duplicate IDs across phases,
and independent completion after reordered dispatch. Run the original
queue model and the new bounded histories, both build lists, race, vet,
tidy, 386, guided inputs and focused controls for activating the wrong
index or changing the remaining arrival order.
