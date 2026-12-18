# Changelog — @coding-adventures/bootloader

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types --experimental-test-coverage` (80% line threshold) with `tests/resolve-ts.mjs`; BUILD and BUILD_windows install and build test-bootstrap first and run `npm run build` then `npm test`. Test count unchanged (8).
