# A single matching call for external profilers

Adds a bounded one-case diagnostic with exact full-output checks around a
non-inlined SafeX call. Corpus preparation, compilation, checks and returned
output destruction stay outside the collection boundary. External instruction
and heap profilers require no client-request code or allocator override.
