# storage-leveldb-wal-rotation-plan

This package computes a value-only candidate for a LevelDB WAL rotation. It
uses the shared file-number cursor and canonical file-name formatter to reserve
a successor `.log` name. A successful plan moves the old active WAL into one
pending immutable run and makes the candidate WAL active, while preserving the
current sequence number as both `LastSequence` and the pending run's cutoff.

The first refusal order is: missing active WAL, a pending immutable run,
sequence above the internal-key 56-bit maximum, file-number reservation
failure, candidate number that does not advance beyond the active WAL, then
file-name formatting failure. A failed call returns an empty plan. A successful
call has no filesystem, writer, or memtable effects; the caller must apply the
plan in a later coordinated operation and record the ticket's real effect
outcome before considering any release.

```go
cursor, _ := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
plan, err := storageleveldbwalrotationplan.PlanRotation(
    storageleveldbwalrotationplan.State{ActiveWAL: 3, LastSequence: 1}, cursor,
)
if err != nil {
    return err
}
// plan.Candidate.ActiveWAL == 4
// plan.Candidate.Pending == {WAL: 3, SequenceCutoff: 1}
```
