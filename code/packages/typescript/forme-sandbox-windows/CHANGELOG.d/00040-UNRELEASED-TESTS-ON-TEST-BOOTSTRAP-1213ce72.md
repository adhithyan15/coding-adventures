## Unreleased: tests on test-bootstrap

- Tests run on `@coding-adventures/test-bootstrap` (`node --test`) instead of Vitest, which is no longer a dependency. 
- New `tests/cwe.test.ts`: the ACL verifier fails closed and the policy cannot
  be loosened (CWE-471, 636).

