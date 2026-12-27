## 0.3.0 - regression tests for the wrong answers of issue #22603

- `tests/set-names.test.ts`, `pda-epsilon.test.ts`, `pda-rules.test.ts`,
  `names-nul.test.ts` and `minimize-partial.test.ts`.
- `tests/rendering-edges.test.ts` covers the renderer and empty-stack corners.
- `tests/input-types.test.ts` covers non-string input and class-instance rules.
- The coverage guard now requires 95 % lines and 95 % branches of **every**
  package source file, not only of the total. `tests/coverage-guard.test.ts`
  checks that it refuses a short report.
