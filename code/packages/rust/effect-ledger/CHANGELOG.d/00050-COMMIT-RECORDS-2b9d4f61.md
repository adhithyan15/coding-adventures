- `begin` appends `Began` and then `BeganCommit`, and returns the token only
  after both; a decision on a re-armed entry appends `Resolved` and then
  `ResolvedCommit`. Rot in the log's last record can no longer make an
  acknowledged attempt or decision run again.
