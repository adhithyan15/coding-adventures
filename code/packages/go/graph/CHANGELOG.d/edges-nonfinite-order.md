## Deterministic nonfinite edge ordering

- Order stored binary64 weights by exact bit patterns, then canonical endpoints, identically for adjacency lists and matrices. Preserve quiet and signaling NaN payload bits in returned edges.
- Add a separately modeled sign/raw-bit oracle, replayable fuzzing and external consumer evidence. Public mutation continues to normalize both signed zeros to weight one.
