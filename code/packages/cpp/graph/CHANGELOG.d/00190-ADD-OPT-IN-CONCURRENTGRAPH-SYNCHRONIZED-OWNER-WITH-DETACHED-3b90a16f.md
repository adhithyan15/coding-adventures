- Add opt-in ConcurrentGraph synchronized owner with detached snapshots and lazy traversal ranges.
  Copied handles share state; one-step reads/writes are lock-protected, and writes
  commit by transactional clone-and-swap for a strong exception guarantee.
