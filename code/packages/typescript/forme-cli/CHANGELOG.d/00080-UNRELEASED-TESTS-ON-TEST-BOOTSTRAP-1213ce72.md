## Unreleased: tests on test-bootstrap

- Tests run on `@coding-adventures/test-bootstrap` (`node --test`) instead of Vitest, which is no longer a dependency. The `.test.mjs` file Vitest ran is still run.
- `executeDeploy` and `createProductCapabilityApis` take an optional `HostPorts`
  (environment lookup and `fetch`), so tests inject fakes and faults instead of
  changing `process.env` or global `fetch`. Defaults are unchanged.
- New `tests/cwe.test.ts`: hostile storage paths and links, deploy inputs,
  plugin packages and terminal text (CWE-20, 22, 59, 150, 269, 354, 400, 522,
  863).

