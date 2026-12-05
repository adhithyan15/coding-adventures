# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD` and `BUILD_windows` to install and build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- Initial TypeScript CSS lexer with token priority matching, skipped whitespace
  and comments, string/error tokens, EOF emission, and line/column tracking.
