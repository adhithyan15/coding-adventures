## Unreleased - tests off vitest

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest`, `@vitest/coverage-v8` and
  `vitest.config.ts` are gone. All 513 cases are kept (one is skipped, as
  before) and two are added.
- Coverage stays gated at 80% of lines, branches and functions, without
  `src/index.ts`. Node has no statement metric, so that 80% gate is dropped.
- `printReport` takes an optional writer. Without one it prints to standard
  output, as before. Its test no longer replaces `process.stdout.write`.
- `tests/setup-cli.mjs` is now a `buildCli()` helper that two test files call
  from hooks. It no longer publishes the output directory through
  `process.env`.
- Children that run the sources through `tsx` get `NODE_V8_COVERAGE: ""`, so
  they stay out of the coverage report.
- `BUILD` installs and builds `test-bootstrap` first.

