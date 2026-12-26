- `ChannelStore.Append` no longer leaves a channel stuck in `pending_append`
  when its commit fails (issue 22547). It abandons its own reservation if no
  message was stored, finishes it and succeeds if one was, and otherwise returns
  the new `*ReservationNotReleasedError`, whose portable code is the commit's.
