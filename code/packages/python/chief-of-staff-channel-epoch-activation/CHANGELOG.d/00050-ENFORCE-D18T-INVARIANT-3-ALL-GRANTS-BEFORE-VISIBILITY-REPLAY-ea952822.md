- Enforce D18T invariant 3, "all grants before visibility". Replay reloaded and
  byte-compared only the activation plan from public storage and trusted the
  record the backend echoed from each grant write -- the same trust boundary as
  the write itself. Against a write-behind or eventually-consistent backend,
  activation could advance E to E+1 while a receiver's E+1 grant was not
  retrievable, locking an authorized receiver out of the epoch. Replay now
  re-reads every grant, checks its envelope, and byte-compares, matching the
  Rust reference. A body mismatch here reports `corrupt_record`, not
  `conflicting_grant`: `_put_immutable` already covers a genuine slot conflict,
  so reaching this point means the backend contradicted its own acknowledged
  write.
