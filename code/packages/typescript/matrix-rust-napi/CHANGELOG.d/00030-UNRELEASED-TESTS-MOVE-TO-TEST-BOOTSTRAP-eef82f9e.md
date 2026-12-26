## [Unreleased] - Tests move to test-bootstrap

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest` and `@vitest/coverage-v8` are gone. The native build is unchanged.
- `BUILD` now fails below 95% line or branch coverage of `src/index.ts`, or if that file is missing from the coverage report. The old bar was 70% of lines.
- New exports `createAddonLoader(host, candidates)`, `AddonHost` and `MatrixRustNapi`: addon resolution now takes its file probe and loader as a narrow interface, so the "not built" path is tested without touching the filesystem. This is a hand-written bridge, recorded as a generation gap in `required_capabilities.json`, which also replaces the invalid `[]` it held (its invalid-manifest ledger entry is removed).
- Added tests for addon resolution and the `Graph`/`Runtime` facades.

