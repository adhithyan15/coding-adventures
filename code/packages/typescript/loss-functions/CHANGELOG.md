# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Jest (`jest`, `ts-jest`, `@types/jest`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`), removing `cross-spawn` (`GHSA-ghv9-86vm-4v8m`) from the dependency graph (`npm audit` reports 0 vulnerabilities).
- Updated `BUILD` and `BUILD_windows` to build `@coding-adventures/test-bootstrap` first, added `"build"` script in `package.json`, added `.gitignore` and `README.md`, and deleted `jest.config.js`.
