## Unreleased: test limits and coverage scope

- `--test-timeout` is 900 s. Node applies it to a whole test file, so the old
  120 s cancelled files whose own budgets were larger.
- New `tests/all-sources.test.ts` loads every source file, so one with no tests
  still counts against the coverage gate.
- `executeDeploy` and `createProductCapabilityApis` now require `HostPorts`;
  `cli.ts` and `runtime.ts` wire the real process.

