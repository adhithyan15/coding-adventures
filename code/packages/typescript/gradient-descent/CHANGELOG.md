# Changelog — coding-adventures-gradient-descent

## Unreleased

- Migrate test suite from `jest` / `ts-jest` / `@types/jest` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types --experimental-test-coverage` (80% line threshold). The package stays CommonJS for its `tsc` output; the test imports `../src/gradient_descent.ts` directly. Drops the jest config and the `js-yaml` override that only existed for jest's dependency tree. BUILD and BUILD_windows now install and build test-bootstrap first. Test count unchanged (3).
