## Unreleased: tests on test-bootstrap

- Tests run on `@coding-adventures/test-bootstrap` (`node --test`) instead of Vitest, which is no longer a dependency. The `.test.mjs` file Vitest ran is still run.
- Fixed: a request string ending in a lone high surrogate is now refused. The
  check compared `NaN` at the end of the string and let it through.
- New `tests/cwe.test.ts` (CWE-20, 22, 116, 178, 209, 703, 770).

