## [Unreleased] — Cache immutable expert weights under a byte cap

Cache immutable expert payloads by expert and generation within a model.
Reuse exact-size hits and evict least-recently-used bytes before a miss
allocates its fill buffer. Accept a payload only after the caller's reader
confirms the exact byte count.
