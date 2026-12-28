## Unreleased: tests on test-bootstrap

- Tests run on `@coding-adventures/test-bootstrap` (`node --test`) instead of Vitest, which is no longer a dependency. 
- `RunPluginOptions.signals` injects the signal source (default `process`).
- New `tests/cwe.test.ts` and fault tests for the injected peer, input and
  signals (CWE-20, 190, 400, 674, 703, 1321).

