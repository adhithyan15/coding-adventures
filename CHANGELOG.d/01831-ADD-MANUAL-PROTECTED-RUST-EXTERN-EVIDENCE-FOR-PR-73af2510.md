### Add manual protected Rust extern evidence for PR 24349

- Add a manual, main-only, read-only workflow for collecting the requested
  extern contexts of a reviewed Rust CLI correction. Bind the exact GitHub
  merge snapshot and approved Cargo inputs and leave ordinary CI unchanged.
- Record the originating workflow revision and validate the cache seeder's
  receipt against the merge, lock plan and approved crates.io archive census.
