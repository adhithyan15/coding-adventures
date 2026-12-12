# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD` and `BUILD_windows` to build `@coding-adventures/test-bootstrap` and `@coding-adventures/analog-waveform` before running `npm run build` and `npm test`, and added `.gitignore`.

## 0.1.0

- Added ideal DC and ideal sinusoidal source abstractions.
