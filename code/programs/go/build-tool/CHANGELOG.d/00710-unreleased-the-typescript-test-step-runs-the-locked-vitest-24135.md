## [Unreleased] - the TypeScript test step runs the locked Vitest (#24135)

### Fixed

- `ts_library` and `ts_binary` targets test with `node node_modules/vitest/vitest.mjs run --coverage`
  instead of `npm exec --offline -- vitest run --coverage`, which ran whatever
  `vitest` the npm cache held when the lockfile installed none. A package
  without the runner now fails.
- A change to `code/specs/fixtures/typescript-rule-commands-v1/commands.json`
  selects every build tool that reads it; a change to either TypeScript rule
  file selects this one.
