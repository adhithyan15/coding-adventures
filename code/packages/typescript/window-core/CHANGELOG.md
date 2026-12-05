# Changelog

All notable changes to `@coding-adventures/window-core` will be documented in
this file.

## Unreleased

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`), and removed Vitest references from
  `tsconfig.json` and `README.md`.
- Changed: updated `BUILD`, added `BUILD_windows`, updated `package-lock.json`
  to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.
- Isolated TypeScript compiler output under `dist` so clean builds no longer
  create JavaScript and declaration siblings in tracked source, test, or config
  trees. Vitest now excludes compiled copies under `dist` while retaining its
  default exclusions.

## 0.1.0

- Added the TypeScript mirror of the shared window-core contract.
- Added builder validation for logical sizes, mount targets, and min/max bounds.
- Added normalized event, render-target, and backend interfaces for browser and
  native adapters.
- Added unit tests covering validation, size conversion, and backend handoff.
- Expanded unit coverage for shared modifier defaults, pointer-button helpers,
  scale-factor validation, dimension overflow guards, and builder flag toggles
  so the package clears the repository coverage threshold in CI.
