# Changelog

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test` with `--experimental-test-coverage`.
- Add conditional `exports` (`development`/`module`/`types`/`import`) while preserving `main: "src/index.ts"`.
- Run POSIX dependency lock commands explicitly through Bash on Windows.

## 0.1.0

- Add TypeScript Newton-Raphson root finder parity with Python and Rust
  `cas-mnewton`.
- Add VM-neutral `MNewton` handler API and handler table builder.
