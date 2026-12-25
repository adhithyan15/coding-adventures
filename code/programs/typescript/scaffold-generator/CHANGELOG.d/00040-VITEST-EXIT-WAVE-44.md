## [Unreleased]

### Changed

- Migrated the program's own test suite off Vitest onto Node's built-in test
  runner plus `@coding-adventures/test-bootstrap` (spec B06 Phase 1).
  `vitest.config.ts` removed, `tests/resolve-ts.mjs` added, all 134 tests kept
  unchanged (they already use real temp directories, no mocks). Line coverage
  of `src/` is 93% against an 80% gate. BUILD runs `npm test`; `BUILD_windows`
  added. The generated-package templates still emit Vitest for the packages
  this tool scaffolds; that output is unchanged and is covered by its own tests.
