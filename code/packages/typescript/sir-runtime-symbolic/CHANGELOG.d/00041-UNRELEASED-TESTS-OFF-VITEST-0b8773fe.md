## Unreleased - tests off vitest, hostile input

### Security

- `replaceRepeated` stops after visiting `MAX_VISITED_NODES` (1,000,000)
  subterms. A rule that doubles its term on each firing kept it walking for
  ever despite `maxIterations` (CWE-776).

### Changed: test runner

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is gated at 95% of lines and of branches, and each test is
  bounded by `--test-timeout=120000`.
- `BUILD` is now a plain shell script (it was a Starlark `ts_library` rule), so
  that it can build `test-bootstrap` before using it, as `BUILD_windows` does.
- The test imports its type-only names with `type`, and runs with
  `--conditions=development` so sibling packages resolve to source as before.

