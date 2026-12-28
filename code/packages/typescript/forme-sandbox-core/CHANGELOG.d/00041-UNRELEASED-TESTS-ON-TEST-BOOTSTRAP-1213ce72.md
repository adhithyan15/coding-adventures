## Unreleased: tests on test-bootstrap

- Tests run on `@coding-adventures/test-bootstrap` (`node --test`) instead of Vitest, which is no longer a dependency. 
- Fixed: the sandbox supervisor no longer receives the host's
  `NODE_V8_COVERAGE`, which Node copies into children even when given an
  explicit environment.
- The environment test now checks the child's whole environment instead of
  planting a variable in `process.env`.
- New `tests/cwe.test.ts` (CWE-20, 22, 59, 78, 345).

