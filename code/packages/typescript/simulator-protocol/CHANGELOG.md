# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## 0.1.0

- Added a generic `Simulator<StateT, TraceT>` interface for TypeScript simulators.
- Added immutable `StepTrace` and `ExecutionResult<StateT>` runtime types.
- Added protocol tests covering structural typing and end-to-end execution shape.
