- Add `abandon_pending_at/2`: clears the pending publish reservation only if it
  is at the given sequence, and returns whether it did. It is the recovery path
  for a failed publish. The unconditional `abandon_pending/1` is now documented
  as unsafe for recovery, since it can clear another writer's newer
  reservation.
