# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage`; line threshold stays 80%). Test count unchanged (6).
- Split the command-line demo out of `src/index.ts` into `src/main.ts` (the application boundary that owns console output); `src/index.ts` is now a pure library with no `require.main` / `console` use, and imports the layer packages by name instead of `.../src/index` deep paths. `start` now runs `tsx src/main.ts`.
- BUILD builds `matrix`, `multi-directed-graph` and `neural-network` (dist exports) and the test script uses `--conditions=compiled`. BUILD still does not run `tsc`: `src/index.ts` has a pre-existing type error (`rounded: number` not assignable to `0 | 1`) that is not touched here. `npm start` was already failing before this change (the CommonJS `require` of `neural-network` hits its ESM-only `exports`) and is unchanged.

## 0.1.0

- Added a runnable XOR trainer using the two-layer network package.
- Added tests that verify the trained model separates XOR.
