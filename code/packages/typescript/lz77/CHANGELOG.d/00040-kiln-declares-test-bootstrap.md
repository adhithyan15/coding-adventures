## Unreleased

### Changed

- The Kiln pilot declarations now cover the `test-bootstrap` dependency: an `install:test-bootstrap` action, a `dep:test-bootstrap` action that compiles it, and `unit` using the result.
- Removed `tests/expected-tests.txt` and tombstoned it. The `unit` action's `tests` list is the one declared list of test names the Judge reads.
- This closes the temporary gap noted in the previous entry for pilot runs: `kiln pilot run typescript/lz77 --no-skip` applies the per-file gate and test-name matching.
