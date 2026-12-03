# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

## [0.1.0] - 2026-04-04

### Added

- Initial TypeScript implementation of `wasm-validator`
- Structural validation for imports, exports, tables, memories, globals,
  start functions, element segments, data segments, and constant expressions
- Function-body decoding and abstract stack-machine type checking for W02 core
  control flow, variable access, memory operations, numeric instructions,
  conversions, calls, and unreachable code handling
- `ValidatedModule`, `ValidationError`, `ValidationErrorKind`, `validate`,
  `validateStructure`, `validateFunction`, and `validateConstExpr`
- Test coverage for representative valid modules and structural/type failures
