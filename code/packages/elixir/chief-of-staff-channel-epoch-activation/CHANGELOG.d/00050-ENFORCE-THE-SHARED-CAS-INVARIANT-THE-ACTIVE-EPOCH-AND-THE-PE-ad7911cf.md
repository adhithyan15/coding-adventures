- Enforce the shared-CAS invariant: the active epoch and the pending publish
  reservation live in one versioned record, so publication and activation
  contend on a single revision and exactly one wins.
