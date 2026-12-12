# storage-io-queue-state

`storage-io-queue-state` is a pure immutable model for a bounded storage
request queue. Submissions enter a FIFO pending list, dispatch can move either
the oldest request or a selected pending request into active order, and
completion can remove any active request.

The fixed-capacity state value keeps pending and active IDs private. Transitions
copy the value, refusals return the exact prior state, and snapshots own their
ordered slices. `Dispatch` remains the FIFO operation; `DispatchAt` activates
one pending index while preserving all other arrival order. The package models
queue state only; it performs no media I/O.
