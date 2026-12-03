# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- add the initial `format-doc` TypeScript package
- define a backend-neutral `Doc` algebra for pretty-printing
- realize `Doc` trees into a `DocLayoutTree` with width-aware groups
- preserve span annotations for future paint and editor backends
