# Changelog

All notable changes to the ge225-simulator TypeScript package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`), updated `BUILD`, added `BUILD_windows`, updated `README.md`, and added `.gitignore`.

## [0.1.0] - 2026-04-15

### Added
- Initial TypeScript GE-225 behavioral simulator package
- 20-bit word-addressed machine model with documented opcode families
- Encoding helpers, frozen state snapshots, and focused execution tests
