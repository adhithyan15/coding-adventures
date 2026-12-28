## Unreleased

### Changed

- Tests now import `describe`, `it` and `expect` from our own `@coding-adventures/test-bootstrap` (a new in-repo dev dependency) instead of `node:test` and `node:assert`. The same 39 tests run, with every assertion kept. `BUILD` builds test-bootstrap first.
- The coverage requirement is raised from 80% of lines to at least 95% of lines and 95% of branches, measured over `src/` by Node's built-in coverage. `npm test` runs it.
- `tsconfig.test.json` emits source maps, so coverage is reported against `src/lz77.ts`.
- New `tests/expected-tests.txt`, the declared list of test names, an input to the Kiln npm plugin's Judge.
- **Temporary gap:** the per-file gate, test-name matching and the source rules belong to the Kiln plugin's Judge (KILN22 slice 1d). Until the shadow job is required (slice 2), lz77 has only Node's total 95/95 thresholds.
