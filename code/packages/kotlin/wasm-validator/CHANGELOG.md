# wasm-validator

## [Unreleased]

### Changed

- Migrated tests from kotlin.test/JUnit 5 to `kotlin/test-bootstrap` (L0 runner via `runTests`); wired `BUILD`/`BUILD_windows`/`settings.gradle.kts`.

## 0.1.0

- Add the initial Kotlin `wasm-validator` package
- Expose the JVM validated-module wrapper used by the runtime
