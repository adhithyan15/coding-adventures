- Add `ChannelStore#abandon_pending_at(sequence)`, which abandons the pending
  append only if it is at that sequence and returns whether it did. Recovery
  from `ReservationNotReleasedError` should use it with the error's `sequence`,
  so another writer's newer reservation is never consumed (part of issue 22729).
