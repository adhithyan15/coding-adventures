# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage`; coverage thresholds keep the previous 95% lines / branches / functions). Test count unchanged (30).
- The eight finite-binary64 campaign slices (`it.each`) are registered by a loop, keeping the 20 s per-test timeout via `it(name, { timeout }, fn)`.
- Removed `vitest.config.ts` and its references in `tsconfig.json` / `tsconfig.test.json`; `typecheck:test` still passes. VER07c now names the Node test runner instead of Vitest.

## 0.1.0

- Add pure TypeScript median and exact median-confidence-interval functions.
- Include deterministic exact-oracle tests and the canonical paired-results fixture.
- Run the full seeded finite-binary64 oracle campaign in eight sequential slices while preserving all 2,048 arrays and 99-confidence checks per array.
- Provide ESM, declarations, source maps, and an installed-package consumer smoke test.
