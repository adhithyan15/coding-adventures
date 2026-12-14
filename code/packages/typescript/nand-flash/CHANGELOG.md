# Changelog

## Unreleased

- **Security:** Fixed CodeQL `js/prototype-polluting-assignment` alerts
  (`#324`–`#325`) in `src/index.ts` by flattening `this.#pages` and
  `this.#programmed` from 2D (`[b][p]`) arrays to 1D flat arrays indexed by
  `b * this.#pagesPerBlock + p`, and added prototype-pollution key tests in
  `tests/nand-flash.test.ts`.
- Migrate test suite from `vitest` to `@coding-adventures/test-bootstrap` and `node --test` with native `--experimental-test-coverage`.

## 0.1.0

- Added logical SLC NAND pages, one-program-per-erase behavior, block erase, and
  per-block erase budgets.
- Added safe geometry and input validation, detached snapshots, exact error behavior,
  shared vectors, exhaustive traces, seeded oracle traces, and malformed-input checks.
