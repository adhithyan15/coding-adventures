# Changelog

## 0.1.1

- Migrate test suite from Vitest to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types` with `tests/resolve-ts.mjs` and `--experimental-test-coverage` (`--test-coverage-lines=80`)
- Add `BUILD_windows` matching `BUILD`

## 0.1.0

- add the initial `format-doc-to-paint` TypeScript bridge
- convert `DocLayoutTree` values into `PaintScene` glyph runs
- provide a convenience `docToPaintScene()` helper over `layoutDoc()`
