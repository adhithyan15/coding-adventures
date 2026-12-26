- Generated visualization apps now use Node's built-in test runner plus
  `@coding-adventures/test-bootstrap` instead of Vitest/jsdom (issue #21878,
  spec B06 Phase 1). The template emits the canonical `node --test` script,
  `tests/resolve-ts.mjs`, a `test-bootstrap` devDependency, `BUILD` and
  `BUILD_windows` that build test-bootstrap first, and a pure `src/content.ts`
  with `tests/content.test.ts` (the old template shipped no tests at all, so
  `vitest run` had nothing to run). `vitest.config.ts`, `jsdom`,
  `@testing-library/*`, `@vitest/coverage-v8` and `vitest` are no longer emitted.

