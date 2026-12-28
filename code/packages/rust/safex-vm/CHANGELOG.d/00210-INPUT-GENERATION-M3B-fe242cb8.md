### Input generation (M3b)

- New module `generate`: `Generator::examples`, `near_misses` and
  `worst_case`, and `compare` for the shortest texts two patterns disagree on.
  Every call has finite `GenerationLimits` and typed errors; randomness is the
  caller's `Rng`.
- `compare` is a product of the two programs' thread sets when neither has
  stops, windows or equality, and tries every text otherwise. It reports
  `Complete` or `UpToLength(n)`.
- Engine tests (`properties`, `metamorphic`, `regex_crosscheck`) now also use
  inputs derived from the tree by `tests/support/structured.rs`, which shares
  no code with the VM or the generator.
- New fuzz target `generate`, and an ignored PCRE2 differential.
- Fixed the `differential` fuzz target: for a pattern that only permits
  `find`, it compared the one match with every match the oracle found, and so
  failed under `each line`. The input is kept as a seed.
