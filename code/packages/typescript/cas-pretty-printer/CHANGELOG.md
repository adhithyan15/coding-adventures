# Changelog

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and `node --test --experimental-test-coverage`.
- Add conditional `exports` (`development`, `module`, `types`, `import`) while preserving `"main": "src/index.ts"`.
- Run POSIX dependency lock commands explicitly through Bash on Windows.

- Add a TypeScript 2D box layout engine and `pretty2D`/`style: "2d"` pretty-printing for core CAS expressions.

## 0.1.0

- Add Lisp and infix CAS dialect pretty-printing for symbolic IR.
