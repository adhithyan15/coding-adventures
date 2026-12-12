# DB12d6c9c — Bootstrap a Resetting checkpoint on empty media

Make epoch one resumable before writing its initial frontier banks.
Reuse the guarded checkpoint publisher and the existing checks for
empty log and data reservations.
[First Ready checkpoint](DB12d3a2-go-wal-first-checkpoint.md) · [Guarded publication](DB12d2e-go-wal-checkpoint-publication.md)

Extend Go `storage-wal-checkpoint-publication`.

```go
func InitializeResetting(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout) (Receipt, error)
```

Use the same physical reads, frame inspection, error precedence and
empty-reservation checks as `Initialize`. The selected bootstrap
record is `Resetting, Epoch 1, PreviousLSN 0`. Require slot one to be
vacant. Slot zero can be vacant, staged, or published with that exact
record. Reject a different published record with `ErrCheckpointOccupied`.
Return a zero receipt without writes or barriers on preflight refusal.

If slot zero already publishes the bootstrap record, return the
confirmed already-current receipt for slot zero. Otherwise use the
shared three-barrier publication path for that slot. Preserve the
first lower error and each partial receipt. The caller serializes the
operation and restarts from durable bytes before retry following an
unacknowledged write or flush. Keep slot one, log, data and all other
reservations untouched.

Share the existing `Initialize` preflight and effect code while
preserving its Ready bootstrap behavior. Verify both APIs on empty,
staged, already-published and occupied slots, combined input faults,
and each byte prefix of all three actual timed HDD barriers. Run both
build lists, race, vet, tidy, 386, guided inputs and controls for
publishing the wrong phase or accepting the wrong existing phase.
