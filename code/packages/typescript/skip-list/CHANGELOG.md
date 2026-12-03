# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `tsconfig.json` `include` to `["src/**/*.ts"]`, updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

### Added

- Add the TypeScript skip-list package.
