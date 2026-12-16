# wasm-types

## [Unreleased]

### Changed

- Migrated tests from kotlin.test/JUnit 5 to `kotlin/test-bootstrap` (L0 runner via `runTests`); wired `BUILD`/`BUILD_windows`/`settings.gradle.kts`.

## 0.1.0

- Add initial Kotlin `wasm-types` package
- Implement WebAssembly 1.0 structural types and module container
