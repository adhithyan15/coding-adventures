- Add `abandonPendingAt(sequence)`: clears the pending publish reservation
  only if it is at `sequence`, and returns whether it did. It is the recovery
  path after a failed `commitReserved`. The unconditional `abandonPending` is
  now documented as unsafe for recovery, since it can clear another writer's
  newer reservation.
