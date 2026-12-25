- Added `ChannelStore.AbandonPendingAt(sequence)`, which abandons the pending
  append only if it is at that sequence and reports whether it did (issue
  22729). Recovery from `*ReservationNotReleasedError` should pass its
  `Sequence` here: the unconditional `AbandonPending` can consume another
  writer's newer reservation.
