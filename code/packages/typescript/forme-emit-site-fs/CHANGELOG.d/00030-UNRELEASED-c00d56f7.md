## Unreleased

### Changed

- Migrate test suite from Vitest to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types` with `tests/resolve-ts.mjs` and `--experimental-test-coverage` (`--test-coverage-lines=80`).
- Add `BUILD_windows` matching `BUILD`.
- Raise the whole-site in-memory safety bounds so large static sites (the
  ~2,150-page products site) fit: aggregate UTF-8 page content 32 MiB to
  256 MiB, aggregate usage entries 65,536 to 1,048,576. The 16 MiB per-page
  and 65,536-page caps are unchanged, the limits stay finite, and the
  overflow-safe subtraction budget check and error message shapes are
  unchanged.

