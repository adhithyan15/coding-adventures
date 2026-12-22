- The runtime validates `output` and only `output`. `artifact_refs` and
  `memory_refs` are copied through unchecked, and `events` are assembled before
  validation and published even when validation rejects the call. Both handlers
  therefore return all three empty, with a test pinning it, and the spec and
  docs state the boundary explicitly rather than implying the runtime covers
  everything.
