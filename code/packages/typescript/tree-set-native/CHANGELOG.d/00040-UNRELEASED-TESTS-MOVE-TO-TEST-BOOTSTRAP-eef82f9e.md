## [Unreleased] - Tests move to test-bootstrap

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest` and `@vitest/coverage-v8` are gone. The native build is unchanged.
- `BUILD` now fails below 95% line or branch coverage of `index.js`, or if that file is missing from the coverage report.
- Added tests for `delete`/`discard`, `length`, `isEmpty`, `min`/`max` and `predecessor`/`successor`; line coverage was 84%.
- `semver` is no longer in the lockfile: it came in only through `@vitest/coverage-v8`. This supersedes the "resolves `semver` 7.8.6" wording of the GHSA-rfgr-cjwv-66j6 entry, which describes main before this migration.
