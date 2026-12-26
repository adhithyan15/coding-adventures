- Added `ChannelStore.abandonPendingAt(sequence)`, which abandons the pending
  reservation only if it is at that sequence and returns whether it did. It is
  now the documented recovery from `ReservationNotReleasedError`, because the
  unconditional `abandonPending()` can consume another writer's newer
  reservation (part of issue 22729).
