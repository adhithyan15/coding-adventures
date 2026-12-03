# Changelog

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and `node --test --experimental-test-coverage`.
- Add conditional `exports` (`development`, `module`, `types`, `import`) while preserving `"main": "src/index.ts"`.
- Run POSIX dependency lock commands explicitly through Bash on Windows.

- Add `trigReduce` parity for Python `cas_trig.trig_reduce` power/product
  reductions through degree 6, while keeping `powerReduce` as a compatibility
  wrapper.

## 0.1.0

- Port trigonometric special values, numeric evaluation, simplification,
  expansion, and power reduction to pure TypeScript.
