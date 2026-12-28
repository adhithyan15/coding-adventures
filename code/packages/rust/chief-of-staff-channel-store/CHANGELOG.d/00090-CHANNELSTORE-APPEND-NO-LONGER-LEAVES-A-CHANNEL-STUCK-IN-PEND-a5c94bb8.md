- `ChannelStore::append` no longer leaves a channel stuck in `PendingAppend`
  when its commit fails (#22542). It abandons its own reservation if no message
  was stored, finishes it and succeeds if one was, and otherwise returns the new
  `ChannelStoreError::ReservationNotReleased`.
