- Add `abandon_pending_at(sequence)`: clears the pending publish reservation
  only if it is at `sequence`, and returns whether it did. It is the recovery
  path after a failed `commit_reserved`. The unconditional `abandon_pending` is
  now documented as unsafe for recovery, since it can clear another writer's
  newer reservation.
