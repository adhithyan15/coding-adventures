# Changelog

## 0.1.1

- Migrate test suite from Vitest to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types` with `tests/resolve-ts.mjs` and `--experimental-test-coverage` (`--test-coverage-lines=80`)
- Add `BUILD_windows` matching `BUILD`

## 0.1.0

- add the initial `format-doc-std` TypeScript package
- provide reusable templates for delimited lists, call-like forms, block-like forms, and infix chains
- cover the template behaviors with flat and broken layout tests
