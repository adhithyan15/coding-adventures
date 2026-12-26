- `ChannelStore::append` recovers from two more failures (#22733). A
  reservation that lands but reports failure is used, after one read of the
  state. A pending mark left over its own stored message is cleared by the next
  `append`, after checking the message's signature and body; an empty or
  different slot, or another key epoch, still returns `PendingAppend`.
  `commit_encrypted` now succeeds, instead of `PendingHeaderMismatch`, when its
  exact bytes are stored and a later append holds the reservation.
