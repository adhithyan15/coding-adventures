# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Added conditional `exports` in `package.json`, `BUILD_windows`, `.gitignore`, and regenerated `package-lock.json` with zero Vitest/Vite dependencies.

## [0.1.0] - 2026-04-02

### Added
- `Affine2D` class with factory functions and full transform operations
