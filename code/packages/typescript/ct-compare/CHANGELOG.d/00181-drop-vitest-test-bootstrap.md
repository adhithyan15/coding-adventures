## Unreleased - tests moved off vitest

- The five test files run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. `test:property` and `test:fuzz` keep their names. `BUILD` gates
  `src/` at 95% of lines and of branches (it is at 100%) and keeps every
  warrant-evidence, manifest and lane check.
- `security-review.json` is unchanged and still lists the removed
  `vitest.config.ts`; the record was already behind `main` (`BUILD`, the
  evidence files and the lock file) and needs a fresh review before a release.
