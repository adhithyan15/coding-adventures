- Migrated off Vitest onto Node's built-in test runner plus
  `@coding-adventures/test-bootstrap` (spec B06 Phase 1). `vitest.config.ts`
  removed, `tests/resolve-ts.mjs` added; all 9 tests kept (real temp dirs, no
  mocks), line coverage 97% against an 80% gate. BUILD installs and builds
  test-bootstrap, then runs `npm test`; `BUILD_windows` added.

