## [Unreleased] - Tests move to test-bootstrap

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest` and `@vitest/coverage-v8` are gone. The native build is unchanged.
- `BUILD` now fails below 95% line or branch coverage of `src/index.ts`, or if that file is missing from the coverage report.
- `IrcServer` takes an optional second argument, `load`, that returns the native engine; it defaults to the compiled addon. It lets the constructor defaults be tested against a fake. This is a hand-written bridge, recorded as a generation gap in `required_capabilities.json`.
- Added tests for the constructor options and defaults.

