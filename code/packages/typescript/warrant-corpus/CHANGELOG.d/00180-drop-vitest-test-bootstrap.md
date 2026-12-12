## Unreleased - Migrate test suite off Vitest onto test-bootstrap

- Replaced `vitest` and `@vitest/coverage-v8` with `@coding-adventures/test-bootstrap` and Node's native test runner (`node --test --experimental-transform-types --experimental-test-coverage`).
- Updated `BUILD` and `BUILD_windows` to install and build `../test-bootstrap` before `npm ci`.
