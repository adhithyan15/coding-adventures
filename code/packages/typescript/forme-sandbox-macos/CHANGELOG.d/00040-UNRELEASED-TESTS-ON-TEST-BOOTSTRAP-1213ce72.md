## Unreleased: tests on test-bootstrap

- Tests run on `@coding-adventures/test-bootstrap` (`node --test`) instead of Vitest, which is no longer a dependency. 
- New `tests/cwe.test.ts`: Seatbelt profile injection and read-path bounds
  (CWE-20, 93, 94, 400, 1333).

