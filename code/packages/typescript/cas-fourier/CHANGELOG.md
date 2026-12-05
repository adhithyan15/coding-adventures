# Changelog

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test` with `--experimental-test-coverage`.
- Add conditional `exports` (`development`/`module`/`types`/`import`) while preserving `main: "src/index.ts"`.
- Run POSIX dependency lock commands explicitly through Bash on Windows.

## 0.1.0

- Added a pure TypeScript table-driven Fourier and inverse Fourier transform package.
