- `ChannelStore.append` no longer leaves a channel stuck in `pending_append`
  after a failed commit. It now settles its own reservation as D18P "One-call
  append" specifies, and raises the new `ReservationNotReleasedError` when it
  cannot (issue 22547).
