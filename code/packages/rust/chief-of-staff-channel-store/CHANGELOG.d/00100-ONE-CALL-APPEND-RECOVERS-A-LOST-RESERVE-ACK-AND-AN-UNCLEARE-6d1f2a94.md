- `ChannelStore::append` recovers from two more failures (#22733). A
  reservation that lands but reports failure is used, after one read of the
  state. A pending mark left over its own stored message is cleared by the next
  `append`; an empty or different slot still returns `PendingAppend`.
