### Security

- While any mutation record is unread, the nodes and bytes made are bounded
  (`maxNodesWhileRecordsWait`, `maxBytesWhileRecordsWait`), so records cannot
  keep an unbounded amount alive.
- One observer holds at most `maxObservedTargets` nodes.
- Observations left behind by a reset no longer count, and a reset from inside
  a callback no longer restarts the delivery chain.
